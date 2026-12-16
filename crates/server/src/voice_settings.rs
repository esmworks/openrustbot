//! How a person's voice is turned into words and words into a voice, for that person alone: the speech-to-text
//! model, and the text-to-speech model with its voice. Kept on the person, not on the server or a bot, because the
//! audio and the words go to a provider only when the person chose one, with their key.

use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use i18n::Key;
use protocol::{EditVoiceSettings, Person, VoiceSettings};
use std::sync::Arc;

/// The routes of the person's voice: its settings, dictation and voice notes into words, words into a voice, and calls.
pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/voice", get(get_settings).patch(edit))
        .route("/api/transcribe", get(crate::transcribe::available).post(crate::transcribe::post))
        .route("/api/speech", post(crate::speech::post))
        .route(&protocol::call_path("{chat}"), get(crate::call::call))
}

/// The person's settings.
pub async fn read(app: &App, person: &str) -> anyhow::Result<VoiceSettings> {
    let row: Option<(String, String, String, String, String, String)> =
        sqlx::query_as("SELECT transcription, speech, speech_voice, dictation_language, live_model, live_voice FROM people WHERE id = ?")
            .bind(person)
            .fetch_optional(&app.hub.read)
            .await?;
    let (transcription, speech, speech_voice, dictation_language, live, live_voice) = row.unwrap_or_default();
    Ok(VoiceSettings { transcription, speech, speech_voice, dictation_language, live, live_voice })
}

/// The longest voice name kept.
const VOICE_MAX: usize = 100;

/// The provider and the model id of a speech-to-text model, or why it is not one.
pub fn transcription_model(model: &str) -> Option<(&str, &str)> {
    audio_model(model)
}

/// The provider and the model id of a text-to-speech model, or why it is not one.
pub fn speech_model(model: &str) -> Option<(&str, &str)> {
    audio_model(model)
}

/// The provider and the model id of a live voice model: only the providers whose live API a call speaks.
pub fn live_model(model: &str) -> Option<(&str, &str)> {
    let (provider, id) = engine::codezal::split_model(model)?;
    (protocol::LIVE_PROVIDERS.contains(&provider) && !id.contains(char::is_whitespace)).then_some((provider, id))
}

/// A `provider/model` whose provider can take audio work: Anthropic has no audio endpoint, and every other provider
/// here speaks the OpenAI shape (or, for an own endpoint, whatever it is).
fn audio_model(model: &str) -> Option<(&str, &str)> {
    let (provider, id) = engine::codezal::split_model(model)?;
    let probe = engine::codezal::Provider { id: provider.into(), api_key: String::new(), base_url: None };
    (engine::codezal::endpoint(&probe).0 != "anthropic").then_some((provider, id))
}

/// Two letters, as providers name a language (`tr`, `en`).
pub(crate) fn is_language(l: &str) -> bool {
    l.len() == 2 && l.chars().all(|c| c.is_ascii_lowercase())
}

pub async fn get_settings(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<VoiceSettings>, Failure> {
    Ok(Json(read(&app, &me.id).await?))
}

pub async fn edit(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, b: Body<EditVoiceSettings>) -> Result<Json<VoiceSettings>, Failure> {
    let edit = body(b)?;
    if let Some(m) = edit.transcription.as_deref().map(str::trim) {
        if !m.is_empty() && transcription_model(m).is_none() {
            return Err(bad(Key::VoiceTranscriptionModel));
        }
        sqlx::query("UPDATE people SET transcription = ? WHERE id = ?").bind(m).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    if let Some(m) = edit.speech.as_deref().map(str::trim) {
        if !m.is_empty() && speech_model(m).is_none() {
            return Err(bad(Key::VoiceSpeechModel));
        }
        sqlx::query("UPDATE people SET speech = ? WHERE id = ?").bind(m).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    if let Some(v) = edit.speech_voice.as_deref().map(str::trim) {
        if v.chars().count() > VOICE_MAX || v.chars().any(char::is_control) {
            return Err(bad(Key::VoiceSpeechVoice));
        }
        sqlx::query("UPDATE people SET speech_voice = ? WHERE id = ?").bind(v).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    if let Some(l) = edit.dictation_language.as_deref().map(str::trim) {
        let l = l.to_ascii_lowercase();
        if !l.is_empty() && !is_language(&l) {
            return Err(bad(Key::VoiceDictationLanguage));
        }
        sqlx::query("UPDATE people SET dictation_language = ? WHERE id = ?").bind(&l).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    if let Some(m) = edit.live.as_deref().map(str::trim) {
        if !m.is_empty() && live_model(m).is_none() {
            return Err(bad(Key::VoiceLiveModel));
        }
        sqlx::query("UPDATE people SET live_model = ? WHERE id = ?").bind(m).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    if let Some(v) = edit.live_voice.as_deref().map(str::trim) {
        if v.chars().count() > VOICE_MAX || v.chars().any(char::is_control) {
            return Err(bad(Key::VoiceSpeechVoice));
        }
        sqlx::query("UPDATE people SET live_voice = ? WHERE id = ?").bind(v).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    }
    Ok(Json(read(&app, &me.id).await?))
}
