//! A routine's runs: how each went, step by step, its health and the runs to come.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::HealthFinding;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    /// It waits at a wait or approval step.
    Waiting,
    Done,
    Failed,
    Stopped,
    /// It did not run at its time (the previous run was still going, the server was off).
    Skipped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One run of a routine, `GET /api/routines/{routine}/runs`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub id: String,
    pub routine: String,
    /// The time it was due, Unix milliseconds; none for a run started by hand.
    #[serde(default)]
    pub slot: Option<i64>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    pub status: RunStatus,
    /// Why it failed or was skipped.
    #[serde(default)]
    pub reason: Option<String>,
    /// The bot's message the run wrote.
    #[serde(default)]
    pub message: Option<String>,
    /// How an ended run went; none while it runs and for one skipped.
    #[serde(default)]
    pub outcome: Option<RunOutcome>,
    /// Its steps that started, its own prompt first.
    #[serde(default)]
    pub steps: Vec<StepRun>,
    /// While it waits: when a wait ends, or when an approval stops waiting for an answer.
    #[serde(default)]
    pub resume_at: Option<i64>,
    /// The chat it writes in: the bot's main chat or the routine's own.
    #[serde(default)]
    pub chat: Option<String>,
    /// For a skipped one: how many of its times in a row were skipped for the same reason, this line standing for
    /// them all; none for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<u32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunOutcome {
    /// It ended with something to say.
    Ok,
    /// The bot had nothing worth reporting; the steps after it did not run.
    Quiet,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Running,
    /// A wait or approval step that has not ended.
    Waiting,
    Done,
    Failed,
    Stopped,
    /// Its condition did not hold, or the run's route went past it.
    Skipped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// How one step of a run went.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepRun {
    /// 0 is the routine's own prompt; 1 its first step.
    pub position: u32,
    /// The step's id; none for the routine's own prompt.
    #[serde(default)]
    pub step: Option<String>,
    pub status: StepStatus,
    /// What it gave, cut short; its chat has all of it.
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
}

/// `GET /api/routines/{routine}/health`: how its runs of the last 30 days went.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineHealth {
    /// Runs that ran (not skipped).
    pub total: u32,
    pub ok: u32,
    pub quiet: u32,
    pub failed: u32,
    /// Runs skipped at their time.
    pub skipped: u32,
    /// The mean time an ended run took, in milliseconds.
    #[serde(default)]
    pub avg_ms: Option<i64>,
    /// When the oldest ended run started.
    #[serde(default)]
    pub since: Option<i64>,
    /// What the runs' turns cost, in US dollars, as far as it is known.
    #[serde(default)]
    pub cost_usd: f64,
    /// A turn's cost was not known (its model is not on the price list), so the runs cost more than `cost_usd`.
    #[serde(default)]
    pub cost_unknown: bool,
    /// What keeps a trigger of the routine from working now, by code: `email-needs-gmail`, `email-needs-outlook`,
    /// `calendar-needs-google`.
    #[serde(default)]
    pub trigger_problems: Vec<String>,
    /// What its runs show that could be mended or done better, the most pressing first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<HealthFinding>,
}

/// `GET /api/routines/upcoming?days=…`: when the person's routines will run in the days ahead, the soonest first, as
/// their schedules say now (a routine that waits for a page or a mail may skip a time).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingRuns {
    #[serde(default)]
    pub runs: Vec<UpcomingRun>,
    /// The routines that run more often than the list shows; only their first times are in it.
    #[serde(default)]
    pub more: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingRun {
    pub routine: String,
    pub name: String,
    pub bot: String,
    /// Unix milliseconds.
    pub at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRuns {
    pub runs: Vec<RoutineRun>,
}

/// A channel of a chat app a routine's answers go to.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResultPlace {
    /// `slack`, `discord` or `teams`.
    pub app: String,
    /// The channel's id there (Slack `C0123…`, a Discord channel's number, a Teams conversation id).
    pub channel: String,
}

/// The address a calendar app subscribes to, to show the person's coming routine runs: the path on the server, its
/// secret in it standing for the person. None until made.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineFeed {
    pub path: Option<String>,
}
