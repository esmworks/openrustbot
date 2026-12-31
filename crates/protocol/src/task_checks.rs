//! The commands that check a bot's work on a task, and what they gave.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One command run in the bot's project folder; the work passes it when it ends with code 0.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskCheck {
    pub command: String,
    /// The seconds it may take.
    pub seconds: u32,
}

/// `PUT /api/bots/{bot}/checks`: what a bot's work on a task has to pass before the task goes to review, in the order
/// it is run. None, and tasks go to review as they are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskChecks {
    pub checks: Vec<TaskCheck>,
    /// The seconds all of them may take together.
    pub total_seconds: u32,
    /// How many times the bot is sent back by itself to mend what failed.
    pub fixes: u32,
}

impl Default for TaskChecks {
    fn default() -> TaskChecks {
        TaskChecks { checks: vec![], total_seconds: 1800, fixes: 2 }
    }
}

/// `GET /api/bots/{bot}/checks`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskChecksPage {
    pub rule: TaskChecks,
    /// Why no check can run for this bot as things are: it has no project folder, or this computer cannot keep a
    /// command from the server's data.
    #[serde(default)]
    pub why_not: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Running,
    /// Every command ended with code 0.
    Passed,
    /// A command ended with another code or took too long; those after it were not run.
    Failed,
    /// The person stopped it, or the work went on before it ended.
    Stopped,
    /// The commands could not be run; `note` says why. It says nothing of the work.
    CouldNotRun,
    #[default]
    #[serde(other)]
    Unknown,
}

impl CheckState {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckState::Running => "running",
            CheckState::Passed => "passed",
            CheckState::Failed => "failed",
            CheckState::Stopped => "stopped",
            CheckState::CouldNotRun => "could_not_run",
            CheckState::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> CheckState {
        match s {
            "running" => CheckState::Running,
            "passed" => CheckState::Passed,
            "failed" => CheckState::Failed,
            "stopped" => CheckState::Stopped,
            "could_not_run" => CheckState::CouldNotRun,
            _ => CheckState::Unknown,
        }
    }
}

/// What had the checks run.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CheckedBy {
    /// The bot said its work was done.
    Done,
    /// The bot asked for them while it worked.
    Bot,
    /// The person asked for them.
    Person,
    #[default]
    #[serde(other)]
    Unknown,
}

impl CheckedBy {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckedBy::Done => "done",
            CheckedBy::Bot => "bot",
            CheckedBy::Person => "person",
            CheckedBy::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> CheckedBy {
        match s {
            "done" => CheckedBy::Done,
            "bot" => CheckedBy::Bot,
            "person" => CheckedBy::Person,
            _ => CheckedBy::Unknown,
        }
    }
}

/// What one command gave.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub command: String,
    /// None when it was ended from outside: it took too long, or a signal ended it.
    #[serde(default)]
    pub code: Option<i32>,
    #[serde(default)]
    pub timed_out: bool,
    pub ms: i64,
    /// The end of what it printed.
    #[serde(default)]
    pub output: String,
}

/// The checks run once for a task.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskCheckRun {
    pub id: String,
    pub state: CheckState,
    pub by: CheckedBy,
    /// How many times the bot had been sent back to mend its work by then.
    #[serde(default)]
    pub fix: u32,
    pub at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    /// The commit the project was on, where it is a git repository.
    #[serde(default)]
    pub base: Option<String>,
    /// A digest of what was changed since that commit, the same for the same changes; none without changes.
    #[serde(default)]
    pub changes: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub results: Vec<CheckResult>,
    /// When the person moved the task on though the checks had not passed.
    #[serde(default)]
    pub overridden_at: Option<i64>,
}

/// `GET /api/tasks/{task}/checks`, the newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskCheckRuns {
    pub runs: Vec<TaskCheckRun>,
}
