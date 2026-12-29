//! Whom a bot may give work to, and who gets its work when it cannot go on. A bot with no rule writes to any of its
//! person's bots, as before.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/delegation`, for the bot's owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DelegationPage {
    pub rule: Delegation,
    /// Every label the person's other bots have, to pick from.
    #[serde(default)]
    pub known_labels: Vec<String>,
    /// Which of those bots has which.
    #[serde(default)]
    pub labelled: Vec<LabelledBot>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LabelledBot {
    pub bot: String,
    pub labels: Vec<String>,
}

/// `PUT /api/bots/{bot}/delegation`: the whole rule, in place of the one before. An empty one takes it away.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Delegation {
    /// What the bot is for in the person's words ("review", "accounting"); a rule may name bots by it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Whether the bot gives work only to those in `to`; otherwise to any of the person's bots.
    #[serde(default)]
    pub limited: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<DelegateTo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalate: Option<Escalation>,
}

/// One bot, or every bot with a label.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DelegateTo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How it may; empty for every way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<DelegateWay>,
    /// The person is asked on a card each time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_first: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DelegateWay {
    /// Asks and waits for the answer.
    #[default]
    Ask,
    /// Gives work and goes on.
    Send,
    /// Gives it a task on the board.
    Task,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// The bot that gets the work of one that cannot go on. The bot knows of it, and hands over itself what it cannot do.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Escalation {
    pub bot: String,
    /// When the server hands it over by itself, as the bot's turn has ended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<EscalateOn>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EscalateOn {
    /// None of its AI accounts or models could answer.
    #[default]
    Limit,
    /// The turn failed for another reason.
    Failed,
    /// Nobody answered a card it waited on.
    Timeout,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}
