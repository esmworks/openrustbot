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

/// `GET /api/memory` and `PATCH /api/memory`: how the person's bots keep notes, for the person alone.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemorySettings {
    /// `provider/model` of the embeddings model that lets search find notes by meaning; empty is off. The text of the
    /// notes is sent to that provider, with the person's key for it.
    pub embeddings: String,
    /// A bot goes over a chat and updates its notes after this many of the person's turns: 0 (never), 10, 20 or 40.
    pub review_every: u32,
    /// A minute after one of the person's chats goes quiet, a small model notes what they still have to see to (a
    /// deadline, a reply they owe, a next step, an idea) for Today, within a few looks a day for each person.
    #[serde(default = "yes")]
    pub loose_ends: bool,
    /// The person's assistant goes over their chats and connected apps three times a working day, prepares what it can
    /// and keeps what waits for them on Today. Kept as a routine of theirs, which this switches on and off.
    #[serde(default)]
    pub work_finder: bool,
    /// The hours the person is reminded in on their own clock, 0 to 23: from the first, until the last begins. None from
    /// a server that keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind_from: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind_until: Option<u8>,
    /// How much the person's bots start by themselves. None from a server that keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactivity: Option<crate::Proactivity>,
    /// The turns they may start by themselves in a day, and what these may cost; none is no limit of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive_turns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive_usd: Option<f64>,
    /// Paused until then, Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive_paused_until: Option<i64>,
}

fn yes() -> bool {
    true
}

/// `PATCH /api/memory`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditMemorySettings {
    #[serde(default)]
    pub embeddings: Option<String>,
    #[serde(default)]
    pub review_every: Option<u32>,
    #[serde(default)]
    pub loose_ends: Option<bool>,
    #[serde(default)]
    pub work_finder: Option<bool>,
    /// The first hour the person is reminded in, before `remind_until`.
    #[serde(default)]
    pub remind_from: Option<u8>,
    #[serde(default)]
    pub remind_until: Option<u8>,
    /// The time zone the person is in, for the times of the routine `work_finder` makes and for their reminders; the
    /// server's without one.
    #[serde(default)]
    pub timezone: Option<String>,
    /// `Assist` switches the looks over the person's work on and the others switch them off, as `work_finder` does.
    #[serde(default)]
    pub proactivity: Option<crate::Proactivity>,
    /// One of `PROACTIVE_TURNS`.
    #[serde(default)]
    pub proactive_turns: Option<u32>,
    /// 0 for no limit.
    #[serde(default)]
    pub proactive_usd: Option<f64>,
    /// Paused until the person's next morning, or no longer.
    #[serde(default)]
    pub proactive_paused: Option<bool>,
}
