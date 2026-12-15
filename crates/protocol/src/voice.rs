//! The person's voice: how it is turned into words and words into a voice, and the live voice calls with a bot.
//!
//! In a call the person talks with a live voice model (Gemini Live, GPT-Live) through the server, which holds the
//! person's key for it. The voice is only the bot's ears and mouth: what the person asks goes to the bot's chat as
//! their message, the bot works on it there as on any message, and the voice says its answer. Hanging up stops no work.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/voice` and `PATCH /api/voice`: how the person's voice is turned into words, for the person alone.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSettings {
    /// `provider/model` of the speech-to-text model; empty is off. The recording is sent to that provider, with the
    /// person's key for it.
    pub transcription: String,
    /// `provider/model` of the text-to-speech model that reads replies aloud; empty leaves that to the device's own
    /// voice. The words read are sent to that provider, with the person's key for it.
    #[serde(default)]
    pub speech: String,
    /// The voice that model speaks in (`alloy`, `tr-TR-Chirp3-HD-Kore`); empty is the provider's own.
    #[serde(default)]
    pub speech_voice: String,
    /// The language recordings are written out in, two letters (`tr`); empty is the language the app shows.
    #[serde(default)]
    pub dictation_language: String,
    /// `provider/model` of the live voice that calls speak with (`gemini/gemini-4-live`, `openai/gpt-live-1.1`);
    /// empty turns calls off. A call's audio and the bot's answers go to that provider, with the person's key for it.
    #[serde(default)]
    pub live: String,
    /// The voice the live model speaks in (`Kore`, `marin`); empty is the provider's own.
    #[serde(default)]
    pub live_voice: String,
}

/// `PATCH /api/voice`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditVoiceSettings {
    #[serde(default)]
    pub transcription: Option<String>,
    #[serde(default)]
    pub speech: Option<String>,
    #[serde(default)]
    pub speech_voice: Option<String>,
    #[serde(default)]
    pub dictation_language: Option<String>,
    #[serde(default)]
    pub live: Option<String>,
    #[serde(default)]
    pub live_voice: Option<String>,
}

/// The live voice providers a call can speak with.
pub const LIVE_PROVIDERS: [&str; 2] = ["gemini", "openai"];

/// The sample rate of a call's audio both ways: binary WebSocket frames of 16-bit little-endian PCM, one channel.
pub const CALL_RATE: u32 = 24_000;

/// `GET` (WebSocket) of a call in `chat`, the person's chat with a bot. Binary frames are the call's audio
/// ([`CALL_RATE`]); JSON text frames are [`CallSays`] from the server, [`CallSays::Ready`] first, and [`CallAsk`] from
/// the app. The app sends no audio before `Ready`.
pub fn call_path(chat: &str) -> String {
    format!("/api/chats/{chat}/call")
}

/// What the server tells the app in a call.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallSays {
    /// The voice listens: the app sends the microphone from now on.
    Ready,
    /// A piece of what the person said, as the voice heard it; the pieces follow each other.
    Heard { text: String },
    /// A piece of what the voice says.
    Spoken { text: String },
    /// The person spoke over the voice, which stopped: the app drops the audio it has not played yet.
    Interrupted,
    /// What the person asked went to the bot's chat as their message `message`.
    Asked { request: String, message: String },
    /// The bot's turn answering the message `message` ended; the voice says the answer.
    Answered { message: String },
    /// The call ended. `detail` says more when it failed, in the provider's own words.
    Ended {
        reason: CallEnd,
        #[serde(default)]
        detail: Option<String>,
    },
    /// A kind this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Why a call ended.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CallEnd {
    /// The person hung up.
    HungUp,
    /// The call reached its longest time.
    TimeUp,
    /// Nothing came from the app for a while.
    Quiet,
    /// The voice's provider closed the call.
    VoiceClosed,
    /// The call could not go on; `detail` says why.
    Failed,
    /// The server is stopping.
    Stopping,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// What the app tells the server in a call.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallAsk {
    /// The person hangs up.
    HangUp,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_messages_read_as_the_apps_write_them() {
        let said: CallSays = serde_json::from_str(r#"{"kind":"ended","reason":"time_up"}"#).unwrap_or(CallSays::Unknown);
        assert_eq!(said, CallSays::Ended { reason: CallEnd::TimeUp, detail: None });
        let later: CallSays = serde_json::from_str(r#"{"kind":"something_new"}"#).unwrap_or(CallSays::Ready);
        assert_eq!(later, CallSays::Unknown);
        let reason: CallEnd = serde_json::from_str(r#""a_new_reason""#).unwrap_or(CallEnd::HungUp);
        assert_eq!(reason, CallEnd::Unknown);
        assert_eq!(serde_json::to_string(&CallAsk::HangUp).unwrap_or_default(), r#"{"kind":"hang_up"}"#);
    }
}
