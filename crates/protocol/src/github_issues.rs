use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/github-repos`: the repositories whose issues become tasks of this bot. Only the bot's owner
/// reads and sets them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepos {
    #[serde(default)]
    pub repos: Vec<GithubRepo>,
    /// The GitHub connections the bot may use.
    #[serde(default)]
    pub accounts: Vec<GithubAccount>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GithubAccount {
    /// The connection's id.
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepo {
    pub id: String,
    pub bot: String,
    /// The connection it is read with; none once that was removed.
    #[serde(default)]
    pub connection: Option<String>,
    /// `owner/name`, as GitHub last gave it.
    pub name: String,
    /// Only issues with one of these labels; empty takes every issue.
    #[serde(default)]
    pub labels: Vec<String>,
    /// The bot starts on an issue by itself when someone who works on the repository opened it.
    #[serde(default)]
    pub start: bool,
    /// Done comments on the issue and closes it.
    #[serde(default)]
    pub close: bool,
    /// That comment carries the bot's last report.
    #[serde(default)]
    pub report: bool,
    /// A merged pull request moves the task to done.
    #[serde(default)]
    pub merged_done: bool,
    #[serde(default)]
    pub enabled: bool,
    /// GitHub may call the server for it.
    #[serde(default)]
    pub webhook: bool,
    /// When it was last read.
    #[serde(default)]
    pub polled_at: Option<i64>,
    /// When it is read next.
    #[serde(default)]
    pub next_at: Option<i64>,
    /// Why it could not be read, in the reader's language.
    #[serde(default)]
    pub problem: Option<String>,
    /// Issues that wait to be told that their task is done.
    #[serde(default)]
    pub waiting: u32,
    pub created_at: i64,
}

/// `POST /api/bots/{bot}/github-repos`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewGithubRepo {
    /// `owner/name`, or the repository's address.
    pub repo: String,
    /// The connection to read it with; the first GitHub connection the bot may use when left out.
    #[serde(default)]
    pub connection: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub start: bool,
    /// On unless told otherwise.
    #[serde(default)]
    pub close: Option<bool>,
    #[serde(default)]
    pub report: bool,
    /// On unless told otherwise.
    #[serde(default)]
    pub merged_done: Option<bool>,
    /// Brings in the issues that are open now, once. Their tasks wait for the person.
    #[serde(default)]
    pub backfill: bool,
}

/// `PATCH /api/bots/{bot}/github-repos/{id}`: the fields given change.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditGithubRepo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// `POST /api/bots/{bot}/github-repos/{id}/webhook`: what is written into the repository's webhook settings. The secret
/// is given this once; asking again makes a new one.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GithubWebhook {
    /// Under the server's own address.
    pub path: String,
    pub secret: String,
}

/// The issue a task came from, with the pull requests that name it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskIssue {
    /// `owner/name`.
    pub repo: String,
    pub number: u32,
    pub url: String,
    pub open: bool,
    #[serde(default)]
    pub pulls: Vec<TaskPull>,
    /// Whether the issue was told that the task is done.
    #[serde(default)]
    pub report: IssueReport,
    /// Why it was not yet.
    #[serde(default)]
    pub report_error: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IssueReport {
    #[default]
    None,
    Waiting,
    Sent,
    GaveUp,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskPull {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub state: PullState,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Closed,
    Merged,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}
