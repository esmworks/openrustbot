//! `image_create`: a picture made from a description, or from pictures the bot has and what to do with them, by OpenAI,
//! xAI or Google Gemini, with the key the bot's owner saved, shown in the chat as the bot's file in one step. OpenAI
//! and xAI take nearly the same request at `/images/generations` and `/images/edits`; Gemini makes it as the answer to
//! `generateContent`. Each is asked for a shape in sizes it takes, or, given pictures, left to keep theirs. The provider and model are the owner's choice under AI services, or the first with a key; offered only while
//! one has a key.

use crate::App;
use crate::mcp::{Caller, Tool};
use crate::made_files;
use crate::media_settings::Media;
use crate::paid_media;
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::time::Duration;

pub const NAME: &str = "image_create";

/// Pictures one turn may make.
const PER_TURN: u32 = 4;
const TIMEOUT: Duration = Duration::from_secs(180);
/// A picture larger than this is not what was asked for.
const MAX_BYTES: usize = 30 << 20;
/// Pictures one picture may be made from: the fewest any of the providers takes.
const MAX_SOURCES: usize = 5;
/// The largest picture sent to be worked on, and all of one call together: the providers take a request of about
/// 20 MB, and base64 adds a third.
const MAX_SOURCE: u64 = 10 << 20;
const MAX_SOURCES_BYTES: usize = 14 << 20;

/// A picture to work on, as the providers take it.
pub struct Source {
    mime: &'static str,
    b64: String,
}

impl Source {
    fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.b64)
    }
}

pub async fn offered(app: &App, caller: &Caller) -> bool {
    paid_media::offered(app, caller, Media::Image).await
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Make a picture from a description and show it to the person in the chat; a copy is kept in your \
                      folder under made/. Write the description in detail: subject, style, colours, any text to appear. \
                      To change a picture there already is (one the person sent, one you made) or to put several \
                      together, give their files in from and say what to change and what to keep as it is. \
                      Each picture is paid for with the person's provider key, so make one when asked, at most four in \
                      a turn.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "prompt": { "type": "string", "description": "What the picture shows, in detail." },
                "from": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_SOURCES, "description": "Paths of the pictures to work on (PNG, JPEG or WebP), in the order the description speaks of them: the first picture, the second picture." },
                "shape": { "type": "string", "enum": ["square", "landscape", "portrait"], "description": "Square by default; with from, the shape of the picture given." }
            },
            "required": ["prompt"]
        }),
    }
}

/// The request body for `provider`. Without a shape a new picture is square, and one made from others is left the
/// shape the provider takes from them.
fn body(provider: &str, model: &str, prompt: &str, shape: Option<&str>, from: &[Source]) -> Value {
    let shape = shape.or(if from.is_empty() { Some("square") } else { None });
    let ratio = shape.map(|s| match s {
        "landscape" => "3:2",
        "portrait" => "2:3",
        _ => "1:1",
    });
    if provider == "gemini" {
        let pictures = from.iter().map(|p| json!({ "inline_data": { "mime_type": p.mime, "data": p.b64 } }));
        let parts: Vec<Value> = std::iter::once(json!({ "text": prompt })).chain(pictures).collect();
        let mut config = json!({ "responseModalities": ["TEXT", "IMAGE"] });
        if let (Some(ratio), Some(config)) = (ratio, config.as_object_mut()) {
            config.insert("imageConfig".into(), json!({ "aspectRatio": ratio }));
        }
        return json!({ "contents": [{ "parts": parts }], "generationConfig": config });
    }
    let mut fields = serde_json::Map::from_iter([("model".to_owned(), json!(model)), ("prompt".to_owned(), json!(prompt)), ("n".to_owned(), json!(1))]);
    if provider == "xai" {
        fields.insert("response_format".into(), json!("b64_json"));
        if let Some(ratio) = ratio {
            fields.insert("aspect_ratio".into(), json!(ratio));
        }
        let picture = |p: &Source| json!({ "type": "image_url", "url": p.data_url() });
        match from {
            [] => {}
            [one] => drop(fields.insert("image".into(), picture(one))),
            several => drop(fields.insert("images".into(), several.iter().map(picture).collect())),
        }
    } else {
        if let Some(shape) = shape {
            let size = match shape {
                "landscape" => "1536x1024",
                "portrait" => "1024x1536",
                _ => "1024x1024",
            };
            fields.insert("size".into(), json!(size));
        }
        if !from.is_empty() {
            fields.insert("images".into(), from.iter().map(|p| json!({ "image_url": p.data_url() })).collect());
        }
    }
    Value::Object(fields)
}

/// The pictures the bot named, read from the folders it reaches.
async fn sources(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<Vec<Source>> {
    use base64::Engine;
    let named = match args.get("from") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(list)) => list.iter().map(|p| p.as_str().context("from holds the paths of pictures")).collect::<anyhow::Result<_>>()?,
        Some(_) => bail!("from holds the paths of pictures."),
    };
    if named.len() > MAX_SOURCES {
        bail!("At most {MAX_SOURCES} pictures can be worked on at once.");
    }
    let mut all = 0;
    let mut read = Vec::with_capacity(named.len());
    for path in named {
        let (_, file) = crate::project_dir::agent_open(app, caller, path).await?;
        let (data, more) = crate::project_dir::read_up_to(file, MAX_SOURCE).await?;
        if more {
            bail!("The picture {path} is larger than {} MB; make it smaller first.", MAX_SOURCE >> 20);
        }
        let (_, mime) = picture_type(&data).with_context(|| format!("{path} is not a PNG, JPEG or WebP picture"))?;
        all += data.len();
        if all > MAX_SOURCES_BYTES {
            bail!("The pictures together are larger than {} MB; make them smaller first.", MAX_SOURCES_BYTES >> 20);
        }
        read.push(Source { mime, b64: base64::engine::general_purpose::STANDARD.encode(&data) });
    }
    Ok(read)
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let prompt = args.get("prompt").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("prompt is needed")?;
    if prompt.chars().count() > 4000 {
        bail!("The description is longer than 4000 characters.");
    }
    let shape = args.get("shape").and_then(Value::as_str);
    let from = sources(app, caller, args).await?;
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let (key, model) = paid_media::chosen(app, &chat, Media::Image)
        .await?
        .context("No key for a provider that makes pictures (OpenAI, xAI or Google Gemini) is saved, so no picture can be made; the person adds one under Settings.")?;
    paid_media::count(app, caller, NAME, PER_TURN).await?;
    let data = draw(app, &key, &model, prompt, shape, &from).await?;
    let (ext, mime) = picture_type(&data).context("What the provider sent is not a picture.")?;
    let (shown, path) = made_files::hand_over(app, caller, &format!("picture-{}.{ext}", made_files::stamp()), mime, data.into()).await?;
    Ok(made_files::handed(&format!("the picture with {}/{model}", key.provider), shown, &path))
}

/// A picture of `prompt` in `shape`, drawn by the provider of `key` with `model`, worked from the pictures in `from`
/// if there are any: its bytes, checked to be a PNG, JPEG or WebP picture. The bot page draws a bot's face with it too.
pub async fn draw(app: &App, key: &paid_media::Key, model: &str, prompt: &str, shape: Option<&str>, from: &[Source]) -> anyhow::Result<Vec<u8>> {
    let url = if key.provider == "gemini" {
        // Google documents pictures from `generateContent` on its stable `v1`; videos stay on `v1beta`.
        let stable = key.base.strip_suffix("/v1beta").map_or_else(|| key.base.clone(), |b| format!("{b}/v1"));
        format!("{stable}/models/{model}:generateContent")
    } else {
        format!("{}/images/{}", key.base, if from.is_empty() { "generations" } else { "edits" })
    };
    let response = key
        .request(&app.http, reqwest::Method::POST, &url)
        .timeout(TIMEOUT)
        .json(&body(key.provider, model, prompt, shape, from))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("{} could not be reached: {}", key.provider, key.hide(&e.without_url().to_string())))?;
    let status = response.status();
    let v: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        bail!("{} refused the picture: {}", key.provider, key.hide(&paid_media::provider_error(&v, status)));
    }
    let data = if key.provider == "gemini" { gemini_picture(&v).map_err(|e| anyhow::anyhow!("{}", key.hide(&e.to_string())))? } else { openai_picture(app, key, &v).await? };
    if data.len() > MAX_BYTES {
        bail!("The picture {} sent is too large.", key.provider);
    }
    picture_type(&data).context("What the provider sent is not a picture.")?;
    Ok(data)
}

/// The picture in an OpenAI-shaped answer: in the answer itself, or behind a temporary address.
async fn openai_picture(app: &App, key: &paid_media::Key, v: &Value) -> anyhow::Result<Vec<u8>> {
    let first = v.pointer("/data/0").context("the provider sent no picture")?;
    match (first.get("b64_json").and_then(Value::as_str), first.get("url").and_then(Value::as_str)) {
        (Some(b64), _) if !b64.is_empty() => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(b64).context("the provider's picture could not be read")
        }
        (_, Some(url)) if url.starts_with("https://") => paid_media::download(app, key, url, TIMEOUT, MAX_BYTES, "picture").await,
        _ => bail!("{} sent no picture.", key.provider),
    }
}

/// The picture in Gemini's answer, a part with inline data; an answer of words only says why there is none.
fn gemini_picture(v: &Value) -> anyhow::Result<Vec<u8>> {
    let parts = v.pointer("/candidates/0/content/parts").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let inline = parts.iter().find_map(|p| p.get("inlineData").or_else(|| p.get("inline_data"))?.get("data")?.as_str().filter(|d| !d.is_empty()));
    if let Some(b64) = inline {
        use base64::Engine;
        return base64::engine::general_purpose::STANDARD.decode(b64).context("Gemini's picture could not be read");
    }
    let words: Vec<&str> = parts.iter().filter_map(|p| p.get("text")?.as_str()).map(str::trim).filter(|t| !t.is_empty()).collect();
    let why = v
        .pointer("/promptFeedback/blockReason")
        .or_else(|| v.pointer("/candidates/0/finishReason"))
        .and_then(Value::as_str)
        .filter(|r| *r != "STOP")
        .map(|r| format!("Gemini held the picture back ({r}); describe it differently."));
    match (why, words.is_empty()) {
        (Some(why), _) => bail!("{why}"),
        (None, false) => bail!("Gemini made no picture and said: {}", words.join(" ")),
        (None, true) => bail!("Gemini sent no picture."),
    }
}

/// The extension and type of a picture, read from its first bytes.
fn picture_type(data: &[u8]) -> Option<(&'static str, &'static str)> {
    if data.starts_with(b"\x89PNG") {
        Some(("png", "image/png"))
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if data.len() > 12 && data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_provider_is_asked_for_the_shape_in_its_own_terms() {
        let new = |provider, model, shape| body(provider, model, "a cat", shape, &[]);
        assert_eq!(new("openai", "gpt-image-2", Some("portrait"))["size"], "1024x1536");
        assert_eq!(new("openai", "gpt-image-2", None)["size"], "1024x1024");
        assert_eq!(new("openai", "gpt-image-2", None)["model"], "gpt-image-2");
        assert_eq!(new("xai", "grok-imagine-image-2.0", Some("landscape"))["aspect_ratio"], "3:2");
        assert_eq!(new("xai", "grok-imagine-image-2.0", None)["response_format"], "b64_json");
        let g = new("gemini", "gemini-3.1-flash-image", Some("portrait"));
        assert_eq!(g.pointer("/generationConfig/imageConfig/aspectRatio"), Some(&json!("2:3")));
        assert_eq!(g.pointer("/contents/0/parts/0/text"), Some(&json!("a cat")));
    }

    #[test]
    fn pictures_to_work_on_go_as_each_provider_takes_them_and_keep_their_shape_unless_one_is_asked() {
        let pictures = || [Source { mime: "image/png", b64: "AA==".into() }, Source { mime: "image/webp", b64: "BB==".into() }];
        let of = |provider, n: usize, shape| body(provider, "m", "make it blue", shape, pictures().get(..n).unwrap_or_default());
        let o = of("openai", 2, None);
        assert_eq!((o.pointer("/images/1/image_url"), o.get("size")), (Some(&json!("data:image/webp;base64,BB==")), None));
        let x = of("xai", 1, None);
        assert_eq!((x.pointer("/image/url"), x.get("images"), x.get("aspect_ratio")), (Some(&json!("data:image/png;base64,AA==")), None, None));
        let x = of("xai", 2, Some("landscape"));
        assert_eq!((x.pointer("/images/0/url"), x.get("image"), x["aspect_ratio"].as_str()), (Some(&json!("data:image/png;base64,AA==")), None, Some("3:2")));
        let g = of("gemini", 2, None);
        assert_eq!(g.pointer("/contents/0/parts/2/inline_data"), Some(&json!({ "mime_type": "image/webp", "data": "BB==" })));
        assert_eq!(g.pointer("/generationConfig/imageConfig"), None);
    }

    #[test]
    fn geminis_picture_is_its_inline_part_and_words_alone_are_a_refusal() {
        let made = json!({ "candidates": [{ "content": { "parts": [{ "text": "Here it is" }, { "inlineData": { "mimeType": "image/png", "data": "iVBORw==" } }] } }] });
        assert_eq!(gemini_picture(&made).ok().as_deref(), Some(&b"\x89PNG"[..]));
        let words = json!({ "candidates": [{ "content": { "parts": [{ "text": "I cannot draw that." }] }, "finishReason": "STOP" }] });
        assert!(gemini_picture(&words).err().is_some_and(|e| e.to_string().contains("I cannot draw that.")));
        let blocked = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
        assert!(gemini_picture(&blocked).err().is_some_and(|e| e.to_string().contains("SAFETY")));
    }

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(picture_type(b"\x89PNG\r\n").map(|t| t.0), Some("png"));
        assert_eq!(picture_type(&[0xff, 0xd8, 0xff, 0xe0]).map(|t| t.0), Some("jpg"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 ").map(|t| t.0), Some("webp"));
        assert_eq!(picture_type(b"<html>"), None);
    }
}
