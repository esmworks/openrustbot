//! Trying a routine before it runs for real, and the advice on its steps that a trial brings.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a trial of a routine is: a rehearsal of its instructions, or a bot's advice on them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TrialKind {
    /// The instructions run once without doing anything: each step that would change something is only written down.
    #[default]
    Rehearsal,
    /// The bot reads the last runs and proposes better instructions.
    Advice,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TrialStatus {
    #[default]
    Running,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A step the bot took in a trial.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrialStep {
    pub tool: String,
    pub summary: String,
    /// It only read, so it was done; otherwise it was only written down as one the bot would take.
    #[serde(default)]
    pub done: bool,
}

/// Better instructions a bot proposed, and why.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAdvice {
    pub why: String,
    pub prompt: String,
    /// Corrected instructions of the routine's bot steps it changes, by step id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepAdvice>,
}

/// A bot step's corrected instructions, in a [`RoutineAdvice`].
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepAdvice {
    pub id: String,
    pub prompt: String,
}

/// A trial of a routine. Nothing of the routine is touched by one: no run is recorded.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineTrial {
    pub id: String,
    pub routine: String,
    pub kind: TrialKind,
    pub status: TrialStatus,
    /// The chat the trial's bot works in.
    pub chat: String,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub steps: Vec<TrialStep>,
    /// What the bot answered, cut short.
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub advice: Option<RoutineAdvice>,
    #[serde(default)]
    pub error: Option<String>,
    /// The model it ran on, when it was asked to try another than the routine's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The past run whose given words it was tried with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<String>,
    /// The step whose instructions it tried alone, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}

/// `GET /api/routines/{routine}/trials`, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineTrials {
    pub trials: Vec<RoutineTrial>,
}

/// `POST /api/routines/{routine}/trials`: starts a trial. A rehearsal may try `prompt` instead of the saved
/// instructions.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartTrial {
    pub kind: TrialKind,
    #[serde(default)]
    pub prompt: Option<String>,
    /// A rehearsal with the words a past run of the routine was given (from a call, a mail, a message), to see
    /// what the instructions make of them now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<String>,
    /// Rehearsals with each of these past runs' words, one after another (at most five), each a trial of its own,
    /// so what the instructions make of several real inputs can be compared; in place of `replay`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replays: Vec<String>,
    /// A rehearsal on this model instead of the routine's, to compare it with one on the routine's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// A rehearsal of one agent step's instructions alone, by its id, in place of the routine's prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}
