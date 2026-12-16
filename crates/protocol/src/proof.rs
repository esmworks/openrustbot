//! What a turn did, as the server saw it: the files it left changed in the bot's folder, the tasks and routines it
//! made, the mail that went, the changes it made through a connection. Shown as one quiet line under the answer, so
//! the person sees what was done without taking the bot's word for it. That each thing was done is what the server
//! saw, never what the bot or a service says; a thing's name (a task's title, a file's path) may be the bot's, and
//! comes as one short line without the marks the apps draw. With it, the goal the bot set for longer work and which
//! of its checks were met.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The kind of thing a turn did. Each app draws its own mark for it, so the line needs no words of any language.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProofKind {
    /// A file left changed in the bot's folder; `text` is its path there.
    File,
    /// A task opened on the board; `text` is its title.
    Task,
    /// A routine made; `text` is its name.
    Routine,
    /// Mail sent; `text` is who it went to.
    Mail,
    /// A change made through a connection; `text` is the service and the tool, `Linear › create_issue`.
    Action,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One thing a turn did.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct ProofItem {
    pub kind: ProofKind,
    pub text: String,
}

/// The goal a bot set for work of several steps (`set_goal`), and how its checks stood when the turn ended.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct ProofGoal {
    /// In the bot's words.
    pub text: String,
    pub checks: Vec<ProofCheck>,
}

/// A check of a goal: something the server can see, as the bot named it (`a task`, `report.md`), and whether it saw it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct ProofCheck {
    pub kind: ProofKind,
    /// What it waits for: a file's path, or nothing when any of its kind will do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub met: bool,
}
