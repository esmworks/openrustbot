//! What a bot keeps of its chats beside its notes: the promises it made, and what it flagged for the person to look at.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A promise the person made to someone else, kept by a bot (`GET /api/promises`, and on Today).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Promise {
    pub id: String,
    pub bot: String,
    /// The chat it was kept from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub what: String,
    pub to: String,
    /// The day it is due, YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Promises {
    pub promises: Vec<Promise>,
}

/// A gap a bot left in its notes (`GET /api/memory-flags`): something it needed during a task and could not find, or
/// a note it saw contradicted.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFlag {
    pub id: String,
    pub bot: String,
    pub bot_name: String,
    /// The chat it came up in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// `missing` or `wrong`.
    pub kind: String,
    pub about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// The note that may be wrong, and its words now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_text: Option<String>,
    /// A page where the answer may be found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// How many times it came up.
    pub times: u32,
    pub last_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFlags {
    pub flags: Vec<MemoryFlag>,
}

/// `POST /api/memory-flags/{id}/answer`: the right information, which becomes a note.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AnswerMemoryFlag {
    pub text: String,
}
