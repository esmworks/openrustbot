//! Parts of a routine kept apart from the core types: the checks made before a run at its time, what a wait step
//! waits for, what its health finds and how each saved version ran.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The most checks a routine makes before a run at its time.
pub const CHECKS_MAX: usize = 5;
/// How often one run may go back to a step it passed, so a loop cannot run for ever.
pub const BACKS_MAX: u32 = 20;
/// The number readings kept for a check that compares with the average, and how many it needs at least.
pub const READINGS_MAX: u32 = 100;
pub const READINGS_MIN: u32 = 3;

/// What a check before a run looks at.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CheckKind {
    /// A page's text holds `contains` (or, when it is JSON, passes `filter`).
    #[default]
    Page,
    /// A read-only tool of a connection answers something that passes `filter` or holds `contains`; with neither,
    /// something not empty.
    Tool,
    /// A row of a table of the person's passes `filter`.
    Table,
    /// A file or folder in the bot's own folder is there and not empty (`path`). When `path` is a pattern (`*`, `?`,
    /// `**/`), or `min` or `hours` is given, at least `min` files match it, changed within `hours` when given.
    File,
    /// A mail that passes `filter` reached the bot's address within `hours`.
    Mail,
    /// A WhatsApp message that passes `filter` reached the person's linked account within `hours`.
    Whatsapp,
    /// A number read from a page (`url`) or a tool, compared as `number` says.
    Number,
    /// A command the person wrote (`command`), run in the bot's computer: it holds when the command ends with code 0
    /// and what it prints holds `contains` or passes `filter`, when given. What it prints goes to the run as the
    /// input `output`. A bot adds or changes one only on the person's yes on a card, as with a command step.
    Command,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A check made with no AI before a run at its time. With `absent` it holds when what it looks for is not there
/// (not for a number). With `ask`, a small model also answers this yes/no question on what it found.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineCheck {
    pub kind: CheckKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub absent: bool,
    /// A page's or a number's address (https).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// A tool's, or a number's when it reads one from a tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<crate::WatchedTool>,
    /// A table's id.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub table: String,
    /// A trigger's filter over what it found: a table's columns, a mail's `from`, `to`, `subject` and `text`, a
    /// message's `from`, `chat` and `text`, a JSON answer's fields.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// Words what it found must hold, without regard to case.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contains: String,
    /// A file's path in the bot's folder, or a pattern over the paths in it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// How many files must match a file check's path, 1 to 1000; none is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u32>,
    /// How far back a mail or message counts, in hours (1 to 720); none: since the routine's last run. For a file,
    /// how recently it changed; none: at any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<NumberRule>,
    /// A command check's shell command.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    /// A yes/no question a small model answers on what the check found, up to 500 characters.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ask: String,
}

/// How a check reads a number and when it holds. The number is found at `path` in a JSON answer (`data.price`), or
/// after the words `after`, or else it is the first number in the text; `1.234,5` and `1,234.5` both read.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NumberRule {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after: String,
    /// It holds when the number is above this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<f64>,
    /// It holds when the number is below this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<f64>,
    /// It holds when the number is more than this many percent away from the average of the last `readings`
    /// readings at the routine's times (either way).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<f64>,
    /// How many readings the average is over, [`READINGS_MIN`] to [`READINGS_MAX`]; none is 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readings: Option<u32>,
}

/// What a wait step waits for, besides time.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WaitOn {
    /// A call to the routine's web address.
    Webhook,
    /// A new mail in its owner's connected Gmail inbox.
    Mail,
    /// The person's reply in the run's chat.
    Reply,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Something a routine's runs show, with what it is about.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HealthFinding {
    /// What it found: `failing` (its last runs keep failing), `turned-off` (it turned itself off after failures),
    /// `step-fails` (one step keeps failing with no route for it), `wait-times-out` (a wait or approval keeps ending
    /// unanswered), `mostly-quiet` (most runs had nothing to say, though nothing is checked first), `idle` (on, but
    /// nothing ran in 30 days).
    pub code: String,
    /// The step it is about, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// How many runs show it.
    #[serde(default)]
    pub count: u32,
    /// For `mostly-quiet`: what those runs cost, in US dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// `POST /api/routines/{routine}/findings`: hides a finding for 30 days, or does what mends it where that is plain
/// (`wait-times-out`: the step waits twice as long, at most 30 days).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FindingAction {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Mend it rather than hide it.
    #[serde(default)]
    pub apply: bool,
}

/// How the runs made with one saved version of a routine went.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VersionStats {
    pub runs: u32,
    pub ok: u32,
    pub quiet: u32,
    pub failed: u32,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_ms: Option<i64>,
}

/// `GET /api/routines/health`: the person's routines that need a look, by routine, the most pressing first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutinesHealth {
    #[serde(default)]
    pub routines: Vec<RoutineAttention>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAttention {
    pub routine: String,
    pub findings: Vec<HealthFinding>,
}
