//! The person's task board: tasks, their comments, and changes to them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a task stands; the board has a column for each but `WontDo`, which folds under `Done`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    InProgress,
    InReview,
    Blocked,
    Done,
    WontDo,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 6] =
        [TaskStatus::Todo, TaskStatus::InProgress, TaskStatus::InReview, TaskStatus::Blocked, TaskStatus::Done, TaskStatus::WontDo];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::InProgress => "in_progress",
            TaskStatus::InReview => "in_review",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Done => "done",
            TaskStatus::WontDo => "wont_do",
            TaskStatus::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> TaskStatus {
        TaskStatus::ALL.into_iter().find(|t| t.as_str() == s).unwrap_or(TaskStatus::Unknown)
    }

    /// A bot given the task works on it only while it is open.
    pub fn open(self) -> bool {
        matches!(self, TaskStatus::Todo | TaskStatus::InProgress)
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl TaskPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskPriority::Low => "low",
            TaskPriority::Normal | TaskPriority::Unknown => "normal",
            TaskPriority::High => "high",
            TaskPriority::Urgent => "urgent",
        }
    }

    pub fn parse(s: &str) -> TaskPriority {
        match s {
            "low" => TaskPriority::Low,
            "high" => TaskPriority::High,
            "urgent" => TaskPriority::Urgent,
            _ => TaskPriority::Normal,
        }
    }
}

/// A task of the person's board (`GET /api/tasks`), with its comments oldest first. Named `BoardTask` in the
/// schema, since Swift's own `Task` runs async work.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BoardTask")]
pub struct Task {
    pub id: String,
    /// Shown as #12; each person's board counts from 1.
    pub number: u32,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    /// The bot it is given to.
    #[serde(default)]
    pub bot: Option<String>,
    /// The chat its bot works on it in, once started.
    #[serde(default)]
    pub chat: Option<String>,
    /// Its place in its column, smallest first.
    pub position: f64,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The bot that opened it; none when the person did.
    #[serde(default)]
    pub created_by_bot: Option<String>,
    /// The task it is part of.
    #[serde(default)]
    pub parent: Option<String>,
    /// The tasks it waits for: its bot starts on it by itself once all of them are done.
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub comments: Vec<TaskComment>,
    /// The checks last run on its bot's work, with the output of a failed one cut short.
    #[serde(default)]
    pub check: Option<crate::TaskCheckRun>,
    /// The GitHub issue it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<crate::TaskIssue>,
    /// The branch and folder of its own its bot works in, when its bot is set to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<crate::TaskWorktree>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskComment {
    pub id: String,
    /// The bot that wrote it; none for the person.
    #[serde(default)]
    pub bot: Option<String>,
    /// Neither wrote it: it tells what happened on GitHub to the task's issue.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub github: bool,
    pub text: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tasks {
    pub tasks: Vec<Task>,
}

/// `POST /api/tasks`. Given to a bot, the bot starts on it at once, or once the tasks it waits for are done.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The id of the task it is part of, on the same board.
    #[serde(default)]
    pub parent: Option<String>,
    /// The ids of the tasks it waits for: given to a bot, it starts once they are done.
    #[serde(default)]
    pub needs: Vec<String>,
}

/// `PATCH /api/tasks/{task}`: the fields given change. `bot` empty takes the task from its bot. A bot newly
/// given an open task starts on it, once the tasks it waits for are done; moved into progress, it starts at once.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditTask {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    /// Empty takes it out of the task it is part of.
    #[serde(default)]
    pub parent: Option<String>,
    /// All it waits for, in place of what it waited for.
    #[serde(default)]
    pub needs: Option<Vec<String>>,
    /// Its place in its column; a task moved to another column without one goes to the column's top.
    #[serde(default)]
    pub position: Option<f64>,
}

/// `POST /api/tasks/{task}/comments`. The person's comment on a task given to a bot sends the bot back to it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewTaskComment {
    pub text: String,
}
