//! Steps that need a second yes: the rules that name them and the answer to one.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::Person;

/// A step of a bot that its owner allowed and that waits for another manager's yes (`GET /api/second-yes`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecondYes {
    pub id: String,
    pub bot: String,
    pub bot_name: String,
    /// The rule of the bot's list that holds it.
    pub rule: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Who gave the first yes.
    pub first_name: String,
    pub asked_at: i64,
}

/// `POST /api/second-yes/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct SecondAnswer {
    pub allow: bool,
}

/// A bot's steps that need two people's yes (`GET /api/bots/{bot}/second-rules`): rules written like the
/// always-ask ones, and the managers who could give the second yes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct SecondRules {
    pub rules: Vec<String>,
    #[serde(default)]
    pub approvers: Vec<Person>,
}

/// `PUT /api/bots/{bot}/second-rules`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct PutSecondRules {
    pub rules: Vec<String>,
}
