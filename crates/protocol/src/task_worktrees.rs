//! A bot's work on a task in a folder and on a branch of its own, and the person's merging of it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/task-worktrees`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotTaskWorktrees {
    /// Each task the bot starts on gets its own copy of the project, on a branch of its own.
    pub on: bool,
    /// Why it cannot be turned on as things are: no project folder, or one that is no git repository.
    #[serde(default)]
    pub why_not: Option<String>,
}

/// `PUT /api/bots/{bot}/task-worktrees`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetBotTaskWorktrees {
    pub on: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeState {
    /// The folder is being made; the bot starts once it is there.
    Making,
    /// The work is on its branch and not in the project yet.
    Open,
    /// The person merged it.
    Merged,
    /// The person had the folder removed without merging; the branch holds the work.
    Removed,
    #[default]
    #[serde(other)]
    Unknown,
}

impl WorktreeState {
    pub fn as_str(self) -> &'static str {
        match self {
            WorktreeState::Making => "making",
            WorktreeState::Open => "open",
            WorktreeState::Merged => "merged",
            WorktreeState::Removed => "removed",
            WorktreeState::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> WorktreeState {
        match s {
            "making" => WorktreeState::Making,
            "open" => WorktreeState::Open,
            "merged" => WorktreeState::Merged,
            "removed" => WorktreeState::Removed,
            _ => WorktreeState::Unknown,
        }
    }
}

/// Where a task's work is kept apart from the project's own folder.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskWorktree {
    pub state: WorktreeState,
    pub branch: String,
    /// The branch the project was on when the work began, which it is merged into.
    pub base_branch: String,
    /// Whether the folder is still there.
    #[serde(default)]
    pub folder: bool,
    /// What stands in the way: why it could not be merged, or why the folder was kept.
    #[serde(default)]
    pub note: Option<String>,
}

/// One file the work changed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    /// Its name before, when it was renamed.
    #[serde(default)]
    pub before: Option<String>,
    /// Lines added and removed; none for a file that is not text.
    #[serde(default)]
    pub added: Option<u32>,
    #[serde(default)]
    pub removed: Option<u32>,
}

/// `GET /api/tasks/{task}/worktree`: what the work changed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskChanges {
    pub worktree: TaskWorktree,
    /// The commit these changes end at; merging names it, so what is merged is what was shown.
    pub commit: String,
    pub files: Vec<ChangedFile>,
    /// The changes as a unified diff.
    pub diff: String,
    /// The diff was too long and ends early.
    #[serde(default)]
    pub cut: bool,
    /// Files in the folder that are not on the branch, so not part of what would be merged.
    #[serde(default)]
    pub uncommitted: u32,
    /// Why it cannot be merged now; none when it can.
    #[serde(default)]
    pub why_not: Option<String>,
}

/// `POST /api/tasks/{task}/worktree/merge`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MergeTask {
    /// [`TaskChanges::commit`] as the person saw it; refused when the branch has moved on since.
    pub commit: String,
}
