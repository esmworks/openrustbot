//! One bot on several servers: each has a bot of its own with the same link, and only the person's app, which is
//! signed in to them, knows that they are one. A link opens nothing; what a bot may do stays each server's.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Schedule, TeamTemplate};

/// The person's own bots here that are also on another server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkedBots {
    pub bots: Vec<LinkedBot>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkedBot {
    pub bot: String,
    /// The same on every server the bot is on.
    pub link: String,
}

/// Says that a bot here is the one with `link` elsewhere; without one, a fresh link is made for the others to take.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkBot {
    #[serde(default)]
    pub link: Option<String>,
}

/// Brings a bot in line with what it is on another server. Without `seen` nothing is changed and the answer says what
/// would be; with the `seen` of that answer it is done, unless something changed in between.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchBot {
    /// The link of the bot it comes from, which must be this one's too.
    pub link: String,
    /// The bot as the other server wrote it: a team of one.
    pub template: TeamTemplate,
    /// The time zone of routines made anew.
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub seen: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotChanges {
    /// Empty when the bot is the same already.
    pub changes: Vec<BotChange>,
    /// What stays different, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub seen: String,
    /// The changes were made.
    #[serde(default)]
    pub done: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotChange {
    pub part: BotPart,
    /// The skill's or the routine's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// None for something new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// When a routine starts, for the app to put into words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_before: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_after: Option<Schedule>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum BotPart {
    Name,
    Description,
    Instructions,
    /// Its avatar and colour.
    Face,
    /// The agent it runs on and the model.
    Engine,
    Browser,
    /// What it asks before it does.
    Approval,
    Reviewer,
    /// Steps it always asks about, never does, or needs a second yes for.
    Rules,
    Labels,
    Skill,
    Routine,
    #[default]
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}
