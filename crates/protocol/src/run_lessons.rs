//! What a bot's finished tasks and routine runs taught, suggested to its owner: looked for only where they turned it on,
//! and nothing changes until they accept it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How often a bot's finished work is gone over.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum LessonsEvery {
    #[default]
    Off,
    Daily,
    Weekly,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/bots/{bot}/run-lessons`, for the bot's owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunLessons {
    pub every: LessonsEvery,
    /// When its work was last gone over (Unix milliseconds), and why that did not come to an end, when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Why nothing is gone over for this bot, in the person's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

/// `PUT /api/bots/{bot}/run-lessons`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetRunLessons {
    pub every: LessonsEvery,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WorkKind {
    #[default]
    Task,
    /// A run of a routine.
    Run,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// The finished work a suggestion came from.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkSource {
    pub kind: WorkKind,
    /// The task or the run.
    pub id: String,
    /// The routine a run is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<String>,
    /// The task's title or the routine's name, as it was.
    pub name: String,
    /// The chat the work was done in, while it is there, and the message that ended it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When it ended (Unix milliseconds).
    pub at: i64,
}

/// One of `GET /api/note-suggestions`: a note for the bot that waits for its owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteSuggestion {
    pub id: String,
    pub bot: String,
    pub text: String,
    /// The note whose words it would replace, and what that says; none for a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// Why, written for the person.
    pub reason: String,
    pub work: WorkSource,
    /// The words of that work it rests on.
    pub quote: String,
    /// The note it would replace changed or went since, so it can no longer be accepted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// `POST /api/note-suggestions/{id}/accept`: with `text`, the note is kept in the person's own words.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AcceptNoteSuggestion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
