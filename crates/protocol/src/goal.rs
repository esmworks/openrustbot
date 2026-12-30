//! A goal the person sets for a chat: the bot goes on by itself, turn after turn, until a command ends well.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The goal a chat's bot works toward. It is reached once `command`, run by the bot, ends with exit code 0.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatGoal {
    pub text: String,
    pub command: String,
    /// How many turns the bot has gone on with for it, of `turns` at most. The person's own messages count for none.
    pub turn: u32,
    pub turns: u32,
    /// What its chat may spend from when the goal was set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
    /// Whether the command ended well when the bot ran it last; none while it has not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_well: Option<bool>,
    /// The last turn failed, so the bot goes on only after the next turn the person starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// When it was set, in milliseconds since the epoch.
    pub set_at: i64,
}

/// `POST /api/chats/{chat}/goal`: sets the chat's goal, in place of the one it had; answers with the [`ChatGoal`].
/// `DELETE` ends it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetChatGoal {
    pub text: String,
    pub command: String,
    /// The most turns the bot goes on for by itself, 1 to 50; 10 when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
}
