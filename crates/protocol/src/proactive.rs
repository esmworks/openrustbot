//! What a person's bots may start by themselves, and what they did.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How much a person's bots start by themselves. What the person asked for (a message, a routine of theirs, a reminder
/// they wanted) comes at every level.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Proactivity {
    /// Nothing.
    Off,
    /// They bring up what the person has to see to, come back to what they said they would, and go on once with work
    /// whose goal is not met.
    #[default]
    Remind,
    /// The assistant also looks over the person's work at its times, reading only.
    Assist,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// The turns a day a person may choose among.
pub const PROACTIVE_TURNS: [u32; 5] = [3, 5, 10, 20, 50];

/// On Today: what the person's bots started by themselves this day of theirs, and the limits on it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveDay {
    pub level: Proactivity,
    pub turns: u32,
    pub turns_max: u32,
    pub cost_usd: f64,
    /// None when only the spending limits hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_max_usd: Option<f64>,
    /// Paused by the person until then, Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_until: Option<i64>,
    /// Reminders and follow-ups that wait for the pause, the day's limit or the night to end.
    pub held: u32,
    /// Quiet chats looked over for what the person has to see to.
    pub looks: u32,
    /// The newest first.
    pub did: Vec<ProactiveTurn>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveTurn {
    pub kind: ProactiveKind,
    /// What it was about, in a line; empty for a look over the person's work.
    pub what: String,
    pub bot: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProactiveKind {
    /// It brought up something the person has to see to, or a promise of theirs.
    Reminder,
    /// It came back to something it had set for itself.
    FollowUp,
    /// It went on with work whose goal was not met.
    Goal,
    /// It looked over the person's work.
    Look,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}
