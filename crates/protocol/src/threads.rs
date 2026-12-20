//! Threads: work a bot carries on apart from the chat it started in.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a thread stands: `running` while its turn works, then `done` with its answer, `failed` with the reason, or
/// `stopped` when the person stopped it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    Running,
    Done,
    Failed,
    Stopped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Long work a bot handed to a chat of its own (`thread_start`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub bot: String,
    /// The chat the thread was opened from, where its report goes.
    pub parent: String,
    /// The thread's own chat, which the person may open; none once it was deleted.
    pub chat: Option<String>,
    pub title: String,
    pub task: String,
    pub status: ThreadStatus,
    /// The final answer of a finished thread, or why it ended without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/chats/{chat}/threads`: the threads opened from the chat, the oldest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Threads {
    pub threads: Vec<Thread>,
}
