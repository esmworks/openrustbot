//! `video_create`: a short video made from a description by xAI or Google Gemini, with the key the bot's owner saved,
//! shown in the chat as the bot's file. With xAI it works as a job: the request gives an id, the job is asked about
//! until it is done, and the finished video is fetched from a temporary address. Gemini answers the one request with
//! the video in it. The provider and model are the owner's choice under AI services, or the first with a key; offered
//! only while one has a key.

use crate::App;
use crate::mcp::{Caller, Tool};
use crate::made_files;
use crate::media_settings::Media;
use crate::paid_media::{self, Key};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const NAME: &str = "video_create";

/// One video a turn: each is slow and costs far more than a picture.
const PER_TURN: u32 = 1;
const SECONDS: (u64, u64, u64) = (1, 15, 6);
/// How long the job may take in all; under the engine's limit on one tool call (`engine::MCP_TOOL_TIMEOUT`), so the
/// bot hears our words and not the engine's.
const WAIT: Duration = Duration::from_secs(10 * 60);
/// The longest pause between asking about the job; the first ones are shorter, as a short clip is quick.
const POLL_MAX: Duration = Duration::from_secs(5);
/// A 15-second 720p clip is a few tens of megabytes; anything far bigger is not what was asked for.
const MAX_BYTES: usize = 200 << 20;

pub async fn offered(app: &App, caller: &Caller) -> bool {
    paid_media::offered(app, caller, Media::Video).await
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Make a short video from a description and show it to the person in the chat; a copy is kept in \
                      your folder. Describe the scene, the motion and the camera. Making it takes a minute or more. \
                      It is paid for with the person's provider key, so make one only when asked, at most one in a \
                      turn.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "prompt": { "type": "string", "description": "What happens in the video, in detail." },
                "seconds": { "type": "integer", "minimum": 1, "maximum": 15, "description": "How long; 6 by default. Some providers choose the length themselves." },
                "shape": { "type": "string", "enum": ["landscape", "portrait", "square"], "description": "Landscape by default." }
            },
            "required": ["prompt"]
        }),
    }
}

fn body(model: &str, prompt: &str, seconds: u64, shape: &str) -> Value {
    let ratio = match shape {
        "portrait" => "9:16",
        "square" => "1:1",
        _ => "16:9",
    };
    json!({ "model": model, "prompt": prompt, "duration": seconds, "aspect_ratio": ratio, "resolution": "720p" })
}

/// The request Gemini takes: it makes landscape or portrait only, so a square is asked as landscape, and it chooses the
/// length itself.
fn gemini_body(model: &str, prompt: &str, shape: &str) -> Value {
    let ratio = if shape == "portrait" { "9:16" } else { "16:9" };
    json!({ "model": model, "input": prompt, "response_format": { "type": "video", "aspect_ratio": ratio } })
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let prompt = args.get("prompt").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("prompt is needed")?;
    if prompt.chars().count() > 4000 {
        bail!("The description is longer than 4000 characters.");
    }
    let (min, max, default) = SECONDS;
    let seconds = args.get("seconds").and_then(Value::as_u64).unwrap_or(default).clamp(min, max);
    let shape = args.get("shape").and_then(Value::as_str).unwrap_or("landscape");
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let (key, model) = paid_media::chosen(app, &chat, Media::Video)
        .await?
        .context("No key for a provider that makes videos (xAI or Google Gemini) is saved, so no video can be made; the person adds one under Settings.")?;
    paid_media::count(app, caller, NAME, PER_TURN).await?;
    let work = Work { caller: caller.clone(), key, model, prompt: prompt.to_owned(), seconds, shape: shape.to_owned() };
    let app = app.runners.app().context("the server is not running yet")?;
    let (tell, told) = tokio::sync::oneshot::channel();
    // On a task of its own: the video is paid for once it is asked for, so a turn stopped meanwhile ends this wait and
    // not the work, and the video still comes to the chat.
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let done = tokio::select! {
            done = work.make(&app) => done,
            () = crate::stopped(&mut stopping) => Err(anyhow::anyhow!("The server is stopping, so the video is not waited for.")),
        };
        if let Err(Err(e)) = tell.send(done) {
            tracing::warn!(chat = work.caller.chat, "a video whose turn was over could not be handed over: {e:#}");
        }
    });
    told.await.context("The video's work ended before it was done.")?
}

/// A video asked for, with all its making needs.
struct Work {
    caller: Caller,
    key: Key,
    model: String,
    prompt: String,
    seconds: u64,
    shape: String,
}

impl Work {
    /// Has the video made and shows it in the chat; what the bot is told of it.
    async fn make(&self, app: &App) -> anyhow::Result<String> {
        let (data, made) = self.video(app).await?;
        if !is_mp4(&data) {
            bail!("What {} sent is not a video.", self.key.provider);
        }
        // The chat may be gone by now, and its bot with it, whose folder would be made again.
        app.hub.chat(&self.caller.chat).await?.context("this chat is gone")?;
        let (shown, path) = made_files::hand_over(app, &self.caller, &format!("video-{}.mp4", made_files::stamp()), "video/mp4", data).await?;
        Ok(made_files::handed(&format!("{made} with {}/{}", self.key.provider, self.model), shown, &path))
    }

    /// The video's bytes, and what it is in words.
    async fn video(&self, app: &App) -> anyhow::Result<(axum::body::Bytes, String)> {
        let Work { key, model, prompt, seconds, shape, .. } = self;
        if key.provider != "gemini" {
            return Ok((xai_video(app, key, model, prompt, *seconds, shape, Instant::now()).await?, format!("the {seconds}-second video")));
        }
        let data = gemini_video(app, key, model, prompt, shape).await?;
        let made = if shape == "square" { "the video (Gemini makes no square ones, so it is landscape)".to_owned() } else { "the video".to_owned() };
        Ok((data, made))
    }
}

/// xAI's video: a job started, waited on and fetched.
async fn xai_video(app: &App, key: &Key, model: &str, prompt: &str, seconds: u64, shape: &str, started: Instant) -> anyhow::Result<axum::body::Bytes> {
    let (status, v) = ask(app, key, reqwest::Method::POST, &format!("{}/videos/generations", key.base), Some(body(model, prompt, seconds, shape))).await?;
    if !status.is_success() {
        bail!("xAI refused the video: {}", key.hide(&paid_media::provider_error(&v, status)));
    }
    // The id goes into the address it is asked about by, so only the characters an id is made of.
    let id = v
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .context("xAI started no video")?
        .to_owned();
    let url = wait(app, key, &id, started).await?;
    fetch(app, key, &url, started).await
}

/// Gemini's video: one request, answered when the video is made, with the video in the answer. The answer is read
/// as it arrives and only up to what a video this long can be, in base64.
async fn gemini_video(app: &App, key: &Key, model: &str, prompt: &str, shape: &str) -> anyhow::Result<axum::body::Bytes> {
    let mut r = key
        .request(&app.http, reqwest::Method::POST, &format!("{}/interactions", key.base))
        .timeout(WAIT)
        .json(&gemini_body(model, prompt, shape))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Gemini could not be reached: {}", key.hide(&e.without_url().to_string())))?;
    let status = r.status();
    let mut answer = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| anyhow::anyhow!("Gemini's video could not be fetched: {}", e.without_url()))? {
        if answer.len() + chunk.len() > MAX_BYTES / 3 * 4 + (1 << 20) {
            bail!("The video is too large.");
        }
        answer.extend_from_slice(&chunk);
    }
    let v: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if !status.is_success() {
        bail!("Gemini refused the video: {}", key.hide(&paid_media::provider_error(&v, status)));
    }
    gemini_video_in(&v).map_err(|e| anyhow::anyhow!("{}", key.hide(&e.to_string())))
}

/// The video in Gemini's answer: the video content of its output step, or `output_video`; an answer without one says
/// why in its words when it has any.
fn gemini_video_in(v: &Value) -> anyhow::Result<axum::body::Bytes> {
    let steps = v.get("steps").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let contents = || steps.iter().filter_map(|s| s.get("content")?.as_array()).flatten();
    let data = contents()
        .find(|c| c.get("type").and_then(Value::as_str) == Some("video"))
        .or_else(|| v.get("output_video"))
        .and_then(|c| c.get("data")?.as_str())
        .filter(|d| !d.is_empty());
    if let Some(b64) = data {
        use base64::Engine;
        return Ok(base64::engine::general_purpose::STANDARD.decode(b64).context("Gemini's video could not be read")?.into());
    }
    let said: Vec<&str> = steps
        .iter()
        .filter(|s| s.get("type").and_then(Value::as_str) == Some("model_output"))
        .filter_map(|s| s.get("content")?.as_array())
        .flatten()
        .filter_map(|c| c.get("text")?.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if said.is_empty() {
        let state = v.get("status").and_then(Value::as_str).unwrap_or("no video");
        bail!("Gemini sent no video ({state}).")
    }
    bail!("Gemini made no video and said: {}", said.join(" "))
}

/// Asks about the job until it is done, and gives the address of the finished video. The job is paid for once it
/// started, so a question that goes unanswered or meets a passing failure is asked again rather than losing it; what
/// cannot be fetched names the job, for the person to find it with xAI.
async fn wait(app: &App, key: &Key, id: &str, started: Instant) -> anyhow::Result<String> {
    let mut pause = Duration::from_secs(1);
    let mut trouble: Option<String> = None;
    loop {
        if started.elapsed() + pause > WAIT {
            let last = trouble.map(|t| format!(" The last answer was: {t}")).unwrap_or_default();
            bail!(
                "The video was not ready after {} minutes; xAI may still be making it, but it cannot be fetched now. Its job at xAI is {id}.{last}",
                WAIT.as_secs() / 60
            );
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(POLL_MAX);
        let (status, v) = match ask(app, key, reqwest::Method::GET, &format!("{}/videos/{id}", key.base), None).await {
            Ok(answer) => answer,
            Err(e) => {
                trouble = Some(format!("{e:#}"));
                continue;
            }
        };
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            trouble = Some(key.hide(&paid_media::provider_error(&v, status)));
            continue;
        }
        if !status.is_success() {
            bail!("xAI could not say how the video is going: {} Its job at xAI is {id}.", key.hide(&paid_media::provider_error(&v, status)));
        }
        match v.get("status").and_then(Value::as_str) {
            Some("pending") => continue,
            Some("done") => {}
            _ => bail!("xAI could not make the video: {}", key.hide(&paid_media::provider_error(&v, status))),
        }
        // The provider's own filter held the video back.
        if v.pointer("/video/respect_moderation") == Some(&Value::Bool(false)) {
            bail!("xAI's filter held the video back; describe it differently.");
        }
        return v
            .pointer("/video/url")
            .and_then(Value::as_str)
            // A provider at a plain http address (one on the person's own network) may hand out one too.
            .filter(|u| u.starts_with("https://") || (key.base.starts_with("http://") && u.starts_with("http://")))
            .map(str::to_owned)
            .context("xAI said the video is done but gave no address for it");
    }
}

async fn ask(app: &App, key: &Key, method: reqwest::Method, url: &str, body: Option<Value>) -> anyhow::Result<(reqwest::StatusCode, Value)> {
    let mut r = key.request(&app.http, method, url).timeout(Duration::from_secs(60));
    if let Some(b) = body {
        r = r.json(&b);
    }
    let response = r.send().await.map_err(|e| anyhow::anyhow!("xAI could not be reached: {}", key.hide(&e.without_url().to_string())))?;
    let status = response.status();
    Ok((status, response.json().await.unwrap_or(Value::Null)))
}

/// The finished video, from the provider's temporary address and without the key, counted as it arrives.
async fn fetch(app: &App, key: &Key, url: &str, started: Instant) -> anyhow::Result<axum::body::Bytes> {
    let left = WAIT.saturating_sub(started.elapsed()).max(Duration::from_secs(30));
    Ok(paid_media::download(app, key, url, left, MAX_BYTES, "video").await?.into())
}

/// An MP4 file: its first box is `ftyp`.
fn is_mp4(data: &[u8]) -> bool {
    data.len() > 12 && data.get(4..8) == Some(b"ftyp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_and_length_are_asked_in_xais_terms() {
        let b = body("grok-imagine-video-1.5", "waves", 8, "portrait");
        assert_eq!((b["aspect_ratio"].as_str(), b["duration"].as_u64(), b["model"].as_str()), (Some("9:16"), Some(8), Some("grok-imagine-video-1.5")));
        assert_eq!(body("m", "waves", 6, "anything")["aspect_ratio"], "16:9");
    }

    #[test]
    fn gemini_is_asked_for_landscape_or_portrait_only() {
        let b = gemini_body("gemini-omni-1.1-flash", "waves", "square");
        assert_eq!((b["input"].as_str(), b.pointer("/response_format/aspect_ratio")), (Some("waves"), Some(&json!("16:9"))));
        assert_eq!(gemini_body("m", "waves", "portrait").pointer("/response_format/aspect_ratio"), Some(&json!("9:16")));
    }

    #[test]
    fn geminis_video_is_read_from_its_output_step_or_output_video() {
        let in_steps = json!({ "steps": [{ "type": "thought", "content": [{ "type": "thought", "text": "hm" }] },
            { "type": "model_output", "content": [{ "type": "video", "mime_type": "video/mp4", "data": "AAAA" }] }], "status": "completed" });
        assert_eq!(gemini_video_in(&in_steps).ok().as_deref(), Some(&[0u8, 0, 0][..]));
        assert_eq!(gemini_video_in(&json!({ "output_video": { "data": "AAAA" } })).ok().as_deref(), Some(&[0u8, 0, 0][..]));
        let words = json!({ "steps": [{ "type": "model_output", "content": [{ "type": "text", "text": "I can't make that." }] }] });
        assert!(gemini_video_in(&words).err().is_some_and(|e| e.to_string().contains("I can't make that.")));
    }

    #[test]
    fn an_mp4_is_known_by_its_first_box() {
        assert!(is_mp4(b"\0\0\0\x18ftypisom\0\0\0\0"));
        assert!(!is_mp4(b"<html><body>no</body>"));
    }
}
