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

/// Whose a problem is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum ProblemApp {
    /// Also of a server from before the apps sent their crashes.
    #[default]
    Server,
    Desktop,
    Phone,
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
    /// The version, of the server or the app it is from, when it last came.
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
    #[serde(default)]
    pub app: ProblemApp,
}

/// `GET /api/problems`, for the owner: the worst first, then the latest.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Problems {
    pub problems: Vec<Problem>,
    /// Whether the owner's phones are told of new ones.
    pub tells: bool,
    /// Whether one can be sent to those who make OpenRustBot (`POST /api/problems/report`).
    #[serde(default)]
    pub reports: bool,
}

/// `POST /api/problems/crashes`: an app's crashes since it last sent them, from anyone signed in. An app that got no
/// answer sends them again, and the server counts each once.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppCrashes {
    pub app: ProblemApp,
    pub crashes: Vec<AppCrash>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppCrash {
    /// In milliseconds since 1970.
    pub at: i64,
    /// Where in the app's code it stopped.
    pub place: String,
    pub words: String,
    /// The app's version when it crashed.
    pub version: String,
    /// The device's system, such as `iOS 27.1, iPhone17,1`.
    #[serde(default)]
    pub system: String,
}

/// `POST /api/problems/report`, for the owner: the words they read and agreed to send, unchanged.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProblemReport {
    pub text: String,
}

/// `GET /api/messages/{message}/report`, for the owner: a failed answer in the words a report of it would go in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TurnReport {
    pub text: String,
    /// Whether it can be sent (`POST /api/problems/report`), or only read and copied.
    pub sends: bool,
}

/// `PUT /api/problems/{id}/muted` and `PUT /api/problems/tells`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProblemSwitch {
    pub on: bool,
}
