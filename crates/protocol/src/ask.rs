//! Asking a bot from a script: the keys a person makes for it, the request and what it came to.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::MessageStatus;

/// A key a person made to ask their bots from a script (`POST /api/ask/{bot}`), as `GET /api/ask-keys` lists it. The
/// key itself is shown once, when it is made.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AskKey {
    pub id: String,
    /// What the person called it: the script or machine it is for.
    pub name: String,
    /// Unix milliseconds.
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
    /// What it opens; from a server that knows no scopes empty, which is asking alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<KeyScope>,
}

/// What a key opens at the server's MCP address for other programs (`/api/ask-mcp`). Each opens only what it says; the
/// list of bots comes with any of them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyScope {
    /// Asking a bot, there and at `POST /api/ask/{bot}`.
    Ask,
    /// Reading the person's tasks, routines and own chats.
    Read,
    /// Making tasks and commenting on them, and following those it made.
    Tasks,
    /// Starting routines, and following those runs.
    Routines,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl KeyScope {
    pub const ALL: [KeyScope; 4] = [KeyScope::Ask, KeyScope::Read, KeyScope::Tasks, KeyScope::Routines];

    pub fn as_str(self) -> &'static str {
        match self {
            KeyScope::Ask => "ask",
            KeyScope::Read => "read",
            KeyScope::Tasks => "tasks",
            KeyScope::Routines => "routines",
            KeyScope::Unknown => "unknown",
        }
    }
}

/// `GET /api/ask-keys/{id}/calls`: the latest calls made with a key, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AskKeyCalls {
    pub calls: Vec<AskKeyCall>,
}

/// One call made with a key: never the words sent or given back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AskKeyCall {
    pub tool: String,
    /// The id of the bot, task, routine, run or chat it was about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// `ok`, `error` when it could not be done, `refused` when the key does not open it.
    pub outcome: String,
    /// Unix milliseconds.
    pub at: i64,
}

/// `POST /api/ask-keys`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewAskKey {
    pub name: String,
    /// What it opens; asking alone when none is given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<KeyScope>,
}

/// A key just made: the only time its secret is given.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MadeAskKey {
    pub key: AskKey,
    /// What a script sends as `Authorization: Bearer`.
    pub secret: String,
}

debug_without_secrets!(MadeAskKey { key; secret });

/// `POST /api/ask/{bot}`: words for the bot, from a script.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub text: String,
    /// How long to wait for the answer, in seconds; 120 when left out, 600 at most. A longer answer is still given in
    /// the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<u32>,
    /// Sending the same one again (a retry) starts no second turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
}

/// What an ask came to: the bot's answer once it gave it, or only where to find it when the wait ended first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    /// The chat the words went to: the person's main chat with the bot.
    pub chat: String,
    /// The person's message there.
    pub message: String,
    /// Whether the bot's turn ended within the wait.
    pub done: bool,
    /// How the turn ended, once it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<MessageStatus>,
    /// The bot's words, once its turn ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}
