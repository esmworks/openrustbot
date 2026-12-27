//! What went wrong on the server, for its owner.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How bad a problem is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ProblemLevel {
    /// A part of the server stopped short on a mistake in its own code.
    Crash,
    /// Something could not be done.
    Error,
    /// Something went another way than it should have, and the work went on.
    Warning,
    #[default]
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One kind of problem: all that say the same from the same part of the server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub id: i64,
    pub level: ProblemLevel,
    /// The part of the server it comes from, as its code names it.
    pub source: String,
    /// What the kind says, without what differs from one time to the next.
    pub kind: String,
    /// The last of them as it was written, with what looks like a secret hidden.
    pub sample: String,
    /// The server's version when it last came.
    pub version: String,
    pub count: i64,
    /// In milliseconds since 1970.
    pub first_at: i64,
    pub last_at: i64,
    /// It comes from a library the server uses, not from the server's own code: the owner is never told of it.
    #[serde(default)]
    pub outside: bool,
    /// The owner is not told of it.
    #[serde(default)]
    pub muted: bool,
}

/// `GET /api/problems`, for the owner: the worst first, then the latest.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Problems {
    pub problems: Vec<Problem>,
    /// Whether the owner's phones are told of new ones.
    pub tells: bool,
}

/// `PUT /api/problems/{id}/muted` and `PUT /api/problems/tells`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProblemSwitch {
    pub on: bool,
}
