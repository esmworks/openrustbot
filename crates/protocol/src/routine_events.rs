//! An event a script on the server's machine gives a routine.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `POST /api/routines/{routine}/events`: starts a run with `payload` as the words it is given, once for each `key`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineEvent {
    /// Names the event within the routine: sent again with the same key, even with other words, it starts nothing.
    /// Remembered for 60 days.
    pub key: String,
    /// Read by the bot as data, never as instructions.
    #[serde(default)]
    pub payload: String,
}

/// What became of an event that was taken.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineEventTaken {
    pub outcome: EventOutcome,
    /// The run it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EventOutcome {
    Started,
    /// It waits in the routine's line, or for the routine's pre-check.
    Queued,
    /// An event with its key came before.
    Duplicate,
    /// Written down for the server, which does not run or does not answer: said by the command, never by the server.
    Spooled,
    #[default]
    #[serde(other)]
    Unknown,
}
