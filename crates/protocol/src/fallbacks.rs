//! Where a bot's turn goes when its own accounts cannot answer it: other models, accounts and engines, in order. The
//! server's own fallback model comes after them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET` and `PUT /api/bots/{bot}/fallbacks`, for the bot's owner; an empty list leaves the server's fallback alone.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Fallbacks {
    pub targets: Vec<FallbackTarget>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FallbackTarget {
    pub engine: String,
    /// The engine's own choice when none; Codezal needs one, written `provider/model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// An added account, or `default` for the server's own sign-in; none for the first of the engine's that is free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// The most targets a bot has.
pub const FALLBACKS_MAX: usize = 6;
