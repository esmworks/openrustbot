//! What a bot said and might do at each change: its versions, and taking one back.

use crate::Delegation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/versions`, newest first: the first one is the bot as it is now.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotVersions {
    pub versions: Vec<BotVersion>,
}

/// One change to what a bot does or may do. Its whole text comes one at a time, from
/// `GET /api/bots/{bot}/versions/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotVersion {
    pub id: String,
    /// When it was made, in milliseconds since the epoch.
    pub at: i64,
    /// Who made it: `person`, `bot` (allowed by its person on a card), `document` (its instructions' document),
    /// `team` (a team file or the same bot on another server), `restored`, or `server`.
    pub by: String,
    /// The person's name, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    /// Where it came from: the document's address, the team's name, or when the version brought back was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The fields of [`BotVersionContent`] that differ from the version before; empty for the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    /// How the instructions begin.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preview: String,
}

/// What a version holds: what the bot is told, what it asks before it does, and whom it gives work to.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BotVersionContent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// The document the instructions were taken from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions_url: Option<String>,
    /// As in [`crate::Bot`]: none for full access.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allow_rules: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ask_rules: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub block_rules: Vec<String>,
    /// The steps that need a second person's yes. Given only to the bot's owner, as is `delegation`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub second_yes: Vec<String>,
    pub delegation: Delegation,
}

/// `GET /api/bots/{bot}/versions/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotVersionWhole {
    pub version: BotVersion,
    pub content: BotVersionContent,
    /// The version before it, to show what it changed; none for the first one kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<BotVersionContent>,
}

/// `POST /api/bots/{bot}/versions/{id}/restore`: the bot does and may do again what it did then. `current` is the
/// newest version the person saw; a bot changed since is left as it is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBotVersion {
    pub current: String,
}
