//! Looking back at what bots did: changes to what they may reach, the actions they took, and the person's review of a
//! conversation.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One change to who may do what on the server (`GET /api/access-log`, for its managers): who made it, when, on
/// what, and the names of the fields it changed, never their values.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessChange {
    pub id: i64,
    /// Milliseconds since the epoch.
    pub at: i64,
    /// The person who made it; none for the server itself.
    pub actor: Option<String>,
    pub actor_name: Option<String>,
    /// What changed, as `bot.access`, `bot.sharing`, `person.role`, `person.removed`, `person.invited`,
    /// `invite.revoked`, `person.limits`, `settings.changed`, `connection.added`, `connection.deleted`, and a routine
    /// `routine.created`, `routine.changed`, `routine.paused`, `routine.resumed` or `routine.deleted`; a bot's change
    /// to a routine names the bot and the person it works for.
    pub action: String,
    /// The id of what it changed.
    pub target: String,
    /// What it is called, when it has a name.
    pub name: Option<String>,
    #[serde(default)]
    pub fields: Vec<String>,
}

/// A page of [`AccessChange`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AccessChanges {
    pub changes: Vec<AccessChange>,
    pub more: bool,
}

/// A step a bot took that changes something, and what let it through or held it. Kept ninety days.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotAction {
    pub id: i64,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub chat: Option<String>,
    /// The tool's name, as the engine gives it (`Bash`, `Edit`, `mcp__github__create_issue`).
    pub tool: String,
    /// What the step was, in a line; none when the engine never said.
    pub what: Option<String>,
    /// `free` (full access, or one of the server's own tools), `rule` (an allow rule), `judged` (the approval model of a
    /// bot that decides by itself), `answer` (a person's yes), `refused` (a person's no, or nobody answered) or
    /// `blocked` (a block rule).
    pub how: String,
    /// The rule that decided it, for `rule` and `blocked`.
    pub rule: Option<String>,
    /// Who said yes or no, for `answer` and `refused`.
    pub by_name: Option<String>,
}

/// A page of [`BotAction`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotActions {
    pub actions: Vec<BotAction>,
    pub more: bool,
}

/// A yes/no question a bot's owner asks of each conversation a guest has with the bot. With `notify`, a yes tells
/// the owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCheck {
    /// Given by the server when empty; kept across edits, so earlier answers still line up.
    #[serde(default)]
    pub id: String,
    pub question: String,
    #[serde(default)]
    pub notify: bool,
}

/// A piece of information to take out of each such conversation (an order number, a phone number).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewField {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// What it looks like, for the model; may be empty.
    #[serde(default)]
    pub hint: String,
}

/// `GET`/`PUT /api/bots/{bot}/review`: what the owner asks of the bot's conversations with guests. Empty lists turn
/// the looks off.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotReview {
    #[serde(default)]
    pub checks: Vec<ReviewCheck>,
    #[serde(default)]
    pub fields: Vec<ReviewField>,
}

/// A question's answer in one look: `yes`, `no` or `unclear`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAnswer {
    pub id: String,
    pub question: String,
    pub notify: bool,
    pub answer: String,
}

/// A field's value in one look; empty when the conversation did not state it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewValue {
    pub id: String,
    pub name: String,
    pub value: String,
}

/// One look at a quiet stretch of a guest's conversation with the bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationReview {
    pub id: String,
    pub chat: String,
    /// The guest's name.
    pub guest: Option<String>,
    /// The stretch looked at, in milliseconds since the epoch.
    pub from_at: i64,
    pub through_at: i64,
    pub checks: Vec<ReviewAnswer>,
    pub fields: Vec<ReviewValue>,
    /// A question with `notify` was answered yes.
    pub flagged: bool,
    pub created_at: i64,
}

/// `GET /api/bots/{bot}/reviews`: the latest looks, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConversationReviews {
    pub reviews: Vec<ConversationReview>,
}
