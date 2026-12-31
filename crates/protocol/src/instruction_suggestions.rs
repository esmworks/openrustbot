//! Changes to a bot's instructions suggested after its person corrected it or refused it something.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One of `GET /api/instruction-suggestions`: a small change to a bot's instructions that waits for the person it came
/// from. Nothing changes until they accept it with `POST /api/instruction-suggestions/{id}/accept`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstructionSuggestion {
    pub id: String,
    pub bot: String,
    /// The chat it came from, while that chat is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// The person's message, the approval card, or the task or routine run it came from, as `trigger` says.
    pub source: String,
    pub trigger: SuggestionTrigger,
    /// What the change is, in a few words; empty when it was given none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Why, written for the person.
    pub reason: String,
    /// The person's own words, the step they refused, or words of the work it came from.
    pub quote: String,
    /// The text of the instructions that would go, and the one that would take its place.
    pub old: String,
    pub new: String,
    /// The version of the bot it was suggested for ([`crate::BotVersion`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version: Option<String>,
    /// The instructions changed since, so it can no longer be accepted.
    #[serde(default)]
    pub stale: bool,
    /// Milliseconds since the epoch.
    pub created_at: i64,
    /// How the instructions with this change did in the bot's cases, when they ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<crate::CaseEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<crate::WorkSource>,
}

/// What made the server look for a change.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionTrigger {
    Correction,
    RefusedApproval,
    /// The bot's finished work was gone over; `work` says which piece.
    Work,
    /// One a newer server knows.
    #[serde(other)]
    Unknown,
}

/// `POST /api/instruction-suggestions/{id}/accept`: with `new`, the person's own words go in place of the suggested ones.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInstructionSuggestion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
}
