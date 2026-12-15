//! A bot's notes as the person reads and changes them: each note, where a bot learned it, and their history.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A note a bot keeps. With `bot` it is about that bot's work; without, about the person, for all their bots.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub bot: Option<String>,
    pub text: String,
    /// Always given to the agent, within a byte budget; otherwise the agent finds it by searching.
    pub essential: bool,
    /// Who wrote it last: `person` or `bot`.
    pub origin: String,
    /// Unix milliseconds.
    pub updated_at: i64,
    /// From this time (Unix milliseconds) the note is no longer given to the agent or found by search, but it stays
    /// here until the person forgets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// The message the bot learned it from, when a bot wrote it in a chat that is still there. The person can open
    /// the chat there to see what was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NoteSource>,
}

/// Where a note was learned: a message in one of the person's chats.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteSource {
    pub chat: String,
    pub message: String,
    /// When the message was written (Unix ms).
    pub at: i64,
}

/// `GET /api/notes` (the person's own) and `GET /api/bots/{bot}/notes`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    pub notes: Vec<Note>,
    /// Bytes the notes that are always given take, and how many they may take.
    pub essential_bytes: u64,
    pub essential_budget: u64,
}

/// `POST /api/notes` (about the person) and `POST /api/bots/{bot}/notes`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct NewNote {
    pub text: String,
    #[serde(default)]
    pub essential: bool,
}

/// `PATCH /api/notes/{note}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct EditNote {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub essential: Option<bool>,
}

/// `GET /api/notes/history`: a change to one of the person's notes, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteChange {
    pub id: String,
    pub note: String,
    /// The bot whose notes it is in; none for the person's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    /// `write`, `update` or `forget`.
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// `person`, `bot`, `review` (a bot going over a chat) or `tidy` (the weekly tidy-up).
    pub by: String,
    pub at: i64,
    /// Whether `POST /api/notes/history/{id}/restore` can take it back now: nothing changed the note since.
    pub restorable: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteHistory {
    pub changes: Vec<NoteChange>,
}
