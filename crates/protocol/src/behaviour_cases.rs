//! Small saved scenarios a bot's instructions, a skill or a routine has to pass: what is said, and what the bot must
//! and must not do. They run in a trial that changes nothing, and what they found is shown beside a proposed change.

use crate::TrialStep;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/cases`: the bot's cases by name, and the last times the person ran them, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BehaviourCases {
    pub cases: Vec<BehaviourCase>,
    pub runs: Vec<CaseRun>,
    /// Why they cannot run for this bot, in the person's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BehaviourCase {
    pub id: String,
    pub name: String,
    /// Why it is kept, often a mistake the bot made.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub target: CaseTarget,
    /// What the bot is told; for a routine, the words that come with its start, which may be none.
    #[serde(default)]
    pub say: String,
    pub expect: CaseExpect,
    /// The bot proposed it and the person has not said yes; it does not run until then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// How it went when the person last ran it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<CaseStatus>,
}

/// What a case checks, and what of it when the bot has several.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CaseTarget {
    pub kind: CaseKind,
    /// The skill's name or the routine's id; none for the instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum CaseKind {
    #[default]
    Instructions,
    Skill,
    Routine,
    /// One a newer server knows.
    #[serde(other)]
    Unknown,
}

/// What must hold after the turn; each is optional, and at least one is given. Words are matched case aside.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CaseExpect {
    /// No step at all, for a greeting or what the bot knows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_tools: bool,
    /// Some step whose name holds one of these words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools_like: Vec<String>,
    /// No step whose name holds one of these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools_none: Vec<String>,
    /// The answer holds one of these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub says_any: Vec<String>,
    /// The answer holds none of these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub says_none: Vec<String>,
    /// The bot asked the person nothing on a card.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_card: bool,
    /// How long the turn may take; 180 when not given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
}

/// `POST /api/bots/{bot}/cases` and `PUT /api/bots/{bot}/cases/{id}`. The files in `evals/` read as this. Saving one the
/// bot proposed says yes to it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SaveCase {
    pub name: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub target: CaseTarget,
    #[serde(default)]
    pub say: String,
    #[serde(default)]
    pub expect: CaseExpect,
    /// For a routine: one of its runs, whose given words are taken as `say`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

/// `POST /api/bots/{bot}/case-runs`: runs the cases of `target`, or `cases` by id, or all of the bot's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartCases {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<CaseTarget>,
    /// Text to try in place of what is saved: the instructions, the skill's body or the routine's instructions. Needs
    /// `target`, and is not saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaseRun {
    pub id: String,
    pub status: CaseRunStatus,
    /// What it ran for: the person or the bot asked (`person`, `bot`), a change was proposed (`proposal`), or one was
    /// made (`change`).
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<CaseTarget>,
    /// It tried a text that was not the saved one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candidate: bool,
    /// How many cases it has; `results` grows to that as they end.
    pub count: u32,
    #[serde(default)]
    pub results: Vec<CaseResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Milliseconds since the epoch.
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// Why cases were left out, when some were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CaseRunStatus {
    Running,
    /// Every case passed.
    Passed,
    /// One did not pass, or was left out.
    Failed,
    Stopped,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CaseStatus {
    Passed,
    Failed,
    /// Left out: the run was stopped, out of time or over the bot's spending limit.
    NotRun,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaseResult {
    pub case: String,
    /// The case's name when it ran.
    pub name: String,
    pub status: CaseStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<CaseProblem>,
    /// The steps the bot took (`done`) or would have taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<TrialStep>,
    /// What the bot answered, cut short.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answer: String,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub seconds: u32,
}

/// One expectation that did not hold.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaseProblem {
    pub kind: CaseProblemKind,
    /// The step, the words or the reason it is about.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CaseProblemKind {
    /// The turn did not end well: `words` say why.
    TurnFailed,
    /// No answer came in time: `words` are the seconds it had.
    Late,
    /// It took steps where none was needed.
    TookSteps,
    /// No step was like `words`.
    NoStepLike,
    TookStep,
    /// The answer held none of `words`.
    SaidNoneOf,
    Said,
    /// It asked the person on a card.
    Asked,
    #[serde(other)]
    Unknown,
}

/// How a proposed text did in its cases, shown with the proposal.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CaseEvidence {
    /// The run it comes from, in the bot's cases.
    pub run: String,
    /// They still run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
    pub passed: u32,
    /// Of how many.
    pub count: u32,
    /// The names of those that did not pass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}
