//! Meetings a bot writes the minutes of, and the tasks taken from them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a meeting's minutes are: `writing` while its bot writes them, `ready` once written, `failed` when they
/// could not be (the reason is in `error`; they can be written again).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    Writing,
    Ready,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Something to do after a meeting, as the minutes name it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub text: String,
    /// Who took it on, as the meeting named them; empty when no one did.
    #[serde(default)]
    pub owner: String,
    /// The day it is due, `YYYY-MM-DD`, when the meeting gave one.
    #[serde(default)]
    pub due: Option<String>,
    /// The task on the person's board made from it, once there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// That task's number on the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_number: Option<u32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MeetingMinutes {
    pub summary: String,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub actions: Vec<ActionItem>,
    /// What was left open for the next time.
    #[serde(default)]
    pub questions: Vec<String>,
}

/// A meeting the person gave a transcript of, and the minutes its bot wrote.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// When it took place (Unix ms).
    pub held_at: i64,
    /// The bot that writes the minutes; none once that bot is gone.
    #[serde(default)]
    pub bot: Option<String>,
    /// The chat the minutes are written in.
    #[serde(default)]
    pub chat: Option<String>,
    pub status: MeetingStatus,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub minutes: Option<MeetingMinutes>,
    /// What was said. Left out of lists: only `GET /api/meetings/{id}` carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Meetings {
    pub meetings: Vec<Meeting>,
}

/// `POST /api/meetings`: the transcript is plain text, or a WebVTT or SRT file's text (its cues are stripped).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewMeeting {
    pub title: String,
    /// When it took place (Unix ms); now when left out.
    #[serde(default)]
    pub held_at: Option<i64>,
    /// The bot that writes the minutes; the person's first usable bot when left out.
    #[serde(default)]
    pub bot: Option<String>,
    pub transcript: String,
}

/// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board, by their place in
/// the list. None given: every one that is not a task yet.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MeetingTasks {
    #[serde(default)]
    pub actions: Vec<u32>,
}
