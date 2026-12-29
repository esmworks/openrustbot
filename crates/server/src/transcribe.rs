//! Speech to text through the person's own provider (the OpenAI-shaped `POST /audio/transcriptions`, which the other
//! providers copy), for dictation in an app and for voice notes, which reach the bot as the words said.
//!
//! The audio goes to the provider the person chose in the voice settings, with their key, so nothing is sent until
//! they chose one. It is the person's own call, so it is not counted in a bot's usage, and neither the audio nor
//! the words are logged. Nothing here may stop a message from being delivered: a voice note whose words cannot be
//! had is delivered as the file it is.

mod loops;

use crate::App;
use crate::api::{Failure, bad};
use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use futures_util::StreamExt;
pub use engine::voice_notes::is_voice_note;
use i18n::{Key, Text};
use protocol::{ErrorCode, FileInfo, Person, TranscribeAvailable, Transcript};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The largest recording sent to a provider (most take 25 MB).
pub const MAX_BYTES: u64 = 24 << 20;
/// How long a provider has to answer.
const TIMEOUT: Duration = Duration::from_secs(120);

/// The name a chat app's voice note is kept under, `voice-<id>.<ext>`, so it is told from other audio files. The
/// extension follows the type, then the name the app gave it, and is `m4a` when neither says.
pub fn voice_name(id: &str, mime: Option<&str>, given: &str) -> String {
    let by_mime = match mime.map(|m| m.split(';').next().unwrap_or("").trim().to_ascii_lowercase()).as_deref() {
        Some("audio/mp4" | "audio/x-m4a" | "audio/m4a" | "audio/aac") => Some("m4a"),
        Some("audio/mpeg" | "audio/mp3") => Some("mp3"),
        Some("audio/wav" | "audio/x-wav" | "audio/wave") => Some("wav"),
        Some("audio/webm") => Some("webm"),
        Some("audio/ogg" | "audio/opus") => Some("ogg"),
        _ => None,
    };
    let by_name = given.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).and_then(|e| ["ogg", "oga", "opus", "m4a", "mp3", "wav", "webm"].into_iter().find(|k| *k == e));
    let id: String = id.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
    format!("voice-{id}.{}", by_mime.or(by_name).unwrap_or("m4a"))
}

/// The words of `audio`, said in `lang` (two letters) when known, by the person's chosen model; an error says why not.
pub async fn transcribe(app: &App, person: &str, name: &str, mime: &str, audio: Vec<u8>, lang: Option<&str>) -> anyhow::Result<String> {
    let model = crate::voice_settings::read(app, person).await?.transcription;
    let (provider_id, id) = crate::voice_settings::transcription_model(&model).ok_or_else(|| anyhow::anyhow!("no speech-to-text model is chosen"))?;
    let (sealed, base_url) = app.hub.provider_key(person, provider_id).await?.ok_or_else(|| anyhow::anyhow!("no key for {provider_id}"))?;
    let api_key = app.secrets.open(&sealed, &crate::secrets::provider_bound(person, provider_id)).ok_or_else(|| anyhow::anyhow!("the key for {provider_id} cannot be read"))?;
    let given = engine::codezal::Provider { id: provider_id.into(), api_key, base_url };
    let (_, base, headers) = engine::codezal::endpoint(&given);
    let part = reqwest::multipart::Part::bytes(audio).file_name(name.to_owned()).mime_str(mime)?;
    let mut form = reqwest::multipart::Form::new().part("file", part).text("model", id.to_owned());
    if let Some(lang) = lang {
        form = form.text(language_field(id), lang.to_owned());
    }
    let prompt = prompt_for(provider_id, lang);
    if let Some(prompt) = prompt {
        form = form.text("prompt", prompt);
    }
    let mut request = app.http.post(format!("{base}/audio/transcriptions")).timeout(TIMEOUT).multipart(form);
    for (k, v) in &headers {
        request = request.header(k, v);
    }
    let response = request.send().await.map_err(|e| anyhow::anyhow!("cannot reach {provider_id}: {}", e.without_url()))?;
    let status = response.status();
    let v: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given");
        anyhow::bail!("{provider_id} answered {status}: {why}");
    }
    let text = v.get("text").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("the answer has no text"))?;
    Ok(loops::cut(&unechoed(text, prompt)))
}

/// The form field `model` reads the language from. OpenAI's `gpt-transcribe` takes a list of them and refuses or ignores
/// the single one the models before it take.
fn language_field(model: &str) -> &'static str {
    let name = model.rsplit('/').next().unwrap_or(model);
    let dated = name.strip_prefix("gpt-transcribe").is_some_and(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(|d| d.starts_with(|c: char| c.is_ascii_digit())));
    if dated { "languages[]" } else { "language" }
}

/// The punctuated words to show the model, for a provider whose transcription endpoint is known to take them; another
/// that speaks the OpenAI shape may refuse a field it does not know, which would stop every recording.
fn prompt_for(provider: &str, lang: Option<&str>) -> Option<&'static str> {
    if provider != "openai" {
        return None;
    }
    lang.and_then(punctuated)
}

/// A few punctuated words in `lang`, given to the model as what came before: a model shown punctuation writes it,
/// where one shown nothing may give a run of words without a comma or a full stop.
fn punctuated(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "en" => "Hi, how are you? Fine, thanks. Let's go on.",
        "tr" => "Merhaba, nasılsın? İyiyim, teşekkürler. Devam edelim.",
        "de" => "Hallo, wie geht's? Gut, danke. Machen wir weiter.",
        "es" => "Hola, ¿qué tal? Bien, gracias. Sigamos.",
        "fr" => "Bonjour, ça va ? Oui, merci. Continuons.",
        "it" => "Ciao, come stai? Bene, grazie. Andiamo avanti.",
        "pt" => "Olá, tudo bem? Sim, obrigado. Vamos continuar.",
        "pl" => "Cześć, jak się masz? Dobrze, dziękuję. Kontynuujmy.",
        "ru" => "Привет, как дела? Хорошо, спасибо. Продолжим.",
        "uk" => "Привіт, як справи? Добре, дякую. Продовжимо.",
        "ar" => "مرحبًا، كيف حالك؟ بخير، شكرًا. لنكمل.",
        "hi" => "नमस्ते, आप कैसे हैं? ठीक हूँ, धन्यवाद। आगे बढ़ते हैं।",
        "id" => "Halo, apa kabar? Baik, terima kasih. Mari lanjut.",
        "vi" => "Xin chào, bạn khỏe không? Khỏe, cảm ơn. Tiếp tục nhé.",
        "zh" => "你好，最近怎么样？很好，谢谢。我们继续吧。",
        _ => return None,
    })
}

/// The words heard, without the given words when the model wrote them back: on a recording with little or no speech a
/// model can return what it was shown as what came before.
fn unechoed(text: &str, prompt: Option<&str>) -> String {
    let text = text.trim();
    match prompt {
        Some(p) if text.contains(p) => text.replace(p, " ").split_whitespace().collect::<Vec<_>>().join(" "),
        _ => text.to_owned(),
    }
}

/// Two letters of a language, the way providers ask for one: the one the person chose for their recordings, else
/// the one the app asked in, else the person's locale.
async fn language_of(app: &App, person: &str, asked: Option<&str>) -> Option<String> {
    let chosen = crate::voice_settings::read(app, person).await.ok().map(|v| v.dictation_language).filter(|l| crate::voice_settings::is_language(l));
    let asked = asked.map(str::trim).filter(|l| l.len() == 2 && l.chars().all(|c| c.is_ascii_alphabetic())).map(str::to_ascii_lowercase);
    chosen.or(asked).or_else(|| app.known_locale_of(person).map(|l| l.tag().to_owned()))
}

/// The lines `🎤 <words>` to add to a message that carries voice notes of `person`, one per note that could be
/// transcribed. Without a chosen model, or when a note cannot be read or understood, that note adds nothing.
pub async fn voice_note_lines(app: &App, person: &str, files: &[(FileInfo, PathBuf)]) -> Vec<String> {
    let notes: Vec<_> = files.iter().filter(|(info, _)| is_voice_note(&info.name) && info.size <= MAX_BYTES).collect();
    if notes.is_empty() {
        return vec![];
    }
    match crate::voice_settings::read(app, person).await {
        Ok(s) if !s.transcription.is_empty() => {}
        _ => return vec![],
    }
    let lang = language_of(app, person, None).await;
    let mut lines = vec![];
    for (info, path) in notes {
        let audio = match tokio::fs::read(path).await {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!("cannot read a voice note to transcribe it: {e}");
                continue;
            }
        };
        match transcribe(app, person, &info.name, &info.mime, audio, lang.as_deref()).await {
            Ok(text) if !text.is_empty() => lines.push(format!("🎤 {}", text.split_whitespace().collect::<Vec<_>>().join(" "))),
            Ok(_) => {}
            Err(e) => tracing::warn!("cannot transcribe a voice note: {e:#}"),
        }
    }
    lines
}

/// `text` with the transcript lines of `lines` after it, each on a line of its own.
pub fn with_lines(text: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return text.to_owned();
    }
    let head = text.trim_end();
    if head.is_empty() { lines.join("\n") } else { format!("{head}\n{}", lines.join("\n")) }
}

/// `text` with the words said in the voice notes among `files`, which `person` sends to `chat`: saved with the message,
/// so the person sees them too. A message seen before (a retry) is not transcribed again, and a note that cannot be
/// transcribed changes nothing.
pub async fn with_voice_notes(app: &App, person: &str, chat: &str, nonce: &str, text: &str, files: &[(FileInfo, PathBuf)]) -> anyhow::Result<String> {
    if !files.iter().any(|(info, _)| is_voice_note(&info.name)) || crate::chatapp_in::seen(app, chat, nonce).await? {
        return Ok(text.to_owned());
    }
    Ok(with_lines(text, &voice_note_lines(app, person, files).await))
}

/// `GET /api/transcribe`.
pub async fn available(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<TranscribeAvailable>, Failure> {
    Ok(Json(TranscribeAvailable { available: !crate::voice_settings::read(&app, &me.id).await?.transcription.is_empty() }))
}

#[derive(serde::Deserialize)]
pub struct Lang {
    #[serde(default)]
    lang: Option<String>,
}

/// `POST /api/transcribe?lang=`: the body is the recording, its type in `Content-Type`.
pub async fn post(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Query(query): Query<Lang>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Json<Transcript>, Failure> {
    if crate::voice_settings::read(&app, &me.id).await?.transcription.is_empty() {
        return Err(bad(Key::TranscribeOff));
    }
    let mime = crate::files::clean_mime(headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()));
    if !mime.starts_with("audio/") {
        return Err(bad(Key::TranscribeAudioOnly));
    }
    let too_large = || Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::TranscribeTooLarge, [("mb", (MAX_BYTES >> 20).to_string())]));
    let mut audio = Vec::new();
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| anyhow::anyhow!("reading the recording: {e}"))?;
        if (audio.len() + chunk.len()) as u64 > MAX_BYTES {
            return Err(too_large());
        }
        audio.extend_from_slice(&chunk);
    }
    let lang = language_of(&app, &me.id, query.lang.as_deref()).await;
    let name = format!("recording.{}", extension_of(&mime));
    match transcribe(&app, &me.id, &name, &mime, audio, lang.as_deref()).await {
        Ok(text) => Ok(Json(Transcript { text })),
        Err(e) => {
            tracing::warn!("cannot transcribe a recording: {e:#}");
            Err(Failure(StatusCode::BAD_GATEWAY, ErrorCode::Internal, Text::with(Key::TranscribeFailed, [("why", format!("{e:#}"))])))
        }
    }
}

/// A file extension providers accept for a recording of this type.
pub fn extension_of(mime: &str) -> &'static str {
    match mime {
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" | "audio/aac" => "m4a",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/webm" => "webm",
        _ => "ogg",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_the_model_was_shown_and_wrote_back_are_not_taken_for_speech() {
        let p = punctuated("tr");
        assert_eq!(unechoed("  Merhaba, nasılsın? İyiyim, teşekkürler. Devam edelim. ", p), "");
        assert_eq!(unechoed("Merhaba, nasılsın? İyiyim, teşekkürler. Devam edelim. Süt al.", p), "Süt al.");
        assert_eq!(unechoed(" teşekkürler. ", p), "teşekkürler.");
        assert_eq!(unechoed(" süt al ", None), "süt al");
        assert!(punctuated("xx").is_none());
        assert_eq!(prompt_for("openai", Some("de")), punctuated("de"));
        assert_eq!(prompt_for("custom", Some("tr")), None, "an endpoint not known to take it is not sent it");
        assert_eq!(prompt_for("openai", None), None);
    }

    #[test]
    fn a_chat_apps_voice_note_is_named_so_it_is_told_from_other_audio() {
        assert_eq!(voice_name("F1", Some("audio/mp4"), "audio_message.m4a"), "voice-F1.m4a");
        assert_eq!(voice_name("F1", Some("audio/webm; codecs=opus"), "x"), "voice-F1.webm");
        assert_eq!(voice_name("F1", None, "clip.MP3"), "voice-F1.mp3");
        assert_eq!(voice_name("F1", Some("application/octet-stream"), "clip"), "voice-F1.m4a");
        assert!(is_voice_note(&voice_name("a/../b", None, "")));
    }

    #[test]
    fn transcript_lines_follow_the_words_the_person_wrote() {
        let lines = vec!["🎤 hello".to_owned(), "🎤 again".to_owned()];
        assert_eq!(with_lines("see this", &lines), "see this\n🎤 hello\n🎤 again");
        assert_eq!(with_lines("", &lines), "🎤 hello\n🎤 again");
        assert_eq!(with_lines("plain", &[]), "plain");
    }
}
