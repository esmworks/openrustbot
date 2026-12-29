//! The person's day as Today shows it: what waits for them, what their bots and routines did, and what they still have
//! to see to.

use crate::{BotDay, Card, Promise, RoutineRun, Schedule, SecondYes, Week};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/today?since=…`: the person's day, from a time the app chooses (its own midnight, since the server may
/// keep another clock), and what waits for them now. Only the person's own chats and routines are counted.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    /// The questions and forms bots wait on in the person's chats, oldest first.
    #[serde(default)]
    pub waiting: Vec<Card>,
    /// The bots that worked since then, the busiest first.
    #[serde(default)]
    pub bots: Vec<BotDay>,
    /// The runs of the person's routines that started since then, newest first.
    #[serde(default)]
    pub runs: Vec<RoutineRun>,
    /// The person's routines, switched on, whose last run failed, whenever it was.
    #[serde(default)]
    pub failing: Vec<String>,
    /// What the person's turns cost since then, in US dollars, as far as it is known.
    #[serde(default)]
    pub cost_usd: f64,
    /// The seven days up to the time asked for and after it.
    #[serde(default)]
    pub week: Week,
    /// The steps of others' bots waiting for the person's second yes, oldest first; only a manager has any.
    #[serde(default)]
    pub second: Vec<SecondYes>,
    /// The person's open promises to others, the soonest due first.
    #[serde(default)]
    pub promises: Vec<Promise>,
    /// How many gaps in their knowledge the person's bots flagged and nobody answered yet.
    #[serde(default)]
    pub open_flags: u32,
    /// Words the person kept sending a bot by hand, which a routine could send for them.
    #[serde(default)]
    pub routine_ideas: Vec<RoutineIdea>,
    /// Who joined the server in the last week, the newest first; only a manager has any.
    #[serde(default)]
    pub arrivals: Vec<Arrival>,
    /// The open alerts the person's routines keep, the soonest due first.
    #[serde(default)]
    pub alerts: Vec<RoutineAlert>,
    /// What the person still has to see to, noticed in their chats: those with a time first, the soonest first.
    #[serde(default)]
    pub loose_ends: Vec<LooseEnd>,
    /// What the person's bots started by themselves today. None from a server that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive: Option<crate::ProactiveDay>,
}

/// An open alert a routine keeps (`routine_alerts`): one matter, under the key its runs keep for it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAlert {
    pub routine: String,
    pub routine_name: String,
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// When it is due, Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
    /// Where it comes from, in a few words the run wrote ("Ayşe's mail").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// When a run first raised it.
    pub since: i64,
    pub updated_at: i64,
    /// The chat the routine's last run wrote in, where the person reads about it. Only the server knows it: a run
    /// keeps out of a main chat that is archived or that a chat app writes into. None from a server too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
}

/// `POST /api/routines/{routine}/alerts/close`: the person closes an open alert, and the routine's later runs leave it
/// closed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CloseAlert {
    pub key: String,
    /// They want none like it, rather than having seen to it.
    #[serde(default)]
    pub unwanted: bool,
}

/// `POST /api/routines/{routine}/alerts/later`: the person puts an open alert off to their next morning. It stays open,
/// off Today till then.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PutOffAlert {
    pub key: String,
}

/// Words the person does not want a routine for, sent to `POST /api/today/routine-ideas/decline`: the day does not
/// offer them for that bot again.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeclineRoutineIdea {
    pub bot: String,
    pub text: String,
}

/// The same words sent to one bot by hand on several days (`Today.routine_ideas`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineIdea {
    pub bot: String,
    /// The chat they were last sent in.
    pub chat: String,
    /// The words as they were last written.
    pub text: String,
    /// On how many days of the last four weeks.
    pub days: u32,
    /// Unix milliseconds.
    pub last_at: i64,
    /// The schedule they kept sending them on, when they kept one: the usual hour and one weekday, working days or
    /// every day, in `timezone`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

/// Someone new to the server (`Today.arrivals`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Arrival {
    pub id: String,
    pub name: String,
    /// When they joined, Unix milliseconds.
    pub at: i64,
}

/// What a loose end is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LooseEndKind {
    /// Something due at a time or on a day.
    Deadline,
    /// An answer the person owes someone else.
    Reply,
    /// A next step the person said they will take.
    Next,
    /// An idea the person wants to come back to.
    Idea,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Something the person still has to see to, noticed in their own chats with a bot by a look the server takes once a
/// chat goes quiet (on Today; closed with `POST /api/loose-ends/{id}/done`, put off to the next morning with
/// `POST /api/loose-ends/{id}/later`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LooseEnd {
    pub id: String,
    pub bot: String,
    /// The chat it was noticed in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub kind: LooseEndKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// When it is due, Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
    /// The due names a day alone, not a time of it.
    #[serde(default)]
    pub all_day: bool,
    pub created_at: i64,
}
