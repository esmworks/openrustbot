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
}

/// `POST /api/ask-keys`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewAskKey {
    pub name: String,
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
