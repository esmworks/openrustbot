//! What a bot keeps watching to come back to the person about.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Something a bot keeps for itself to come back to: at `due_at` it is woken once in the chat it was set in. It is
/// not a routine and does not show among them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowUp {
    pub id: String,
    pub bot: String,
    /// What the bot wrote for itself.
    pub note: String,
    /// When the bot is woken (Unix ms). For a follow-up that watches something, the time it gives up waiting.
    pub due_at: i64,
    pub created_at: i64,
    /// What the follow-up waits for, looked at with no AI; none for one that only waits for its time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<FollowUpWatch>,
}

/// What a follow-up waits for. The server looks at it every so often with no AI, and wakes the bot once when it is
/// seen, or at `due_at` when it never was.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowUpWatch {
    pub kind: WatchKind,
    /// The page's address, the path of the file inside the bot's folder, or the name or address whose mail is waited for.
    pub target: String,
    /// For a page: words it must hold, or conditions on a JSON answer's fields (`status=done`), one a line. Without
    /// them, any change of the page counts. A file has none: it counts once it is there and not empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    /// Minutes between two looks.
    pub every_minutes: u32,
    /// When it was last looked at (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    /// Why the last look could not read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    /// For mail: only what came after this counts (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// What a follow-up watches.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WatchKind {
    Page,
    File,
    /// A mail of someone's to the person.
    Mail,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/bots/{bot}/followups`: the bot's open follow-ups, the soonest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FollowUps {
    pub follow_ups: Vec<FollowUp>,
}
