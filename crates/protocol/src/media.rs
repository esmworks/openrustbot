//! Pictures, videos and speech the person's bots make or hear: the provider and model used, reading aloud and
//! transcribing.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/media` and `PATCH /api/media`: which provider and model make the pictures and videos the person's bots
/// make, paid with the person's key for that provider.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaSettings {
    /// `provider/model` that makes pictures; empty is the first of OpenAI, xAI and Google Gemini with a key, each
    /// with its usual model.
    pub image: String,
    /// `provider/model` that makes videos; empty is the first of xAI and Google Gemini with a key.
    #[serde(default)]
    pub video: String,
}

/// `PATCH /api/media`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditMediaSettings {
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub video: Option<String>,
}

/// `POST /api/speech`: words to read aloud with the person's text-to-speech model. The answer is the audio itself.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Speak {
    pub text: String,
}

/// `GET /api/transcribe`: whether the person has chosen a speech-to-text model, so an app can show dictation.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeAvailable {
    pub available: bool,
}

/// `POST /api/transcribe`: what was said in the recording.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
}
