//! A bot's skills, and the skills bots propose to the person.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A skill of a bot (`GET /api/bots/{bot}/skills`). `name` is also its folder.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// Its `SKILL.md` has no header that can be read, so the bot may not find it by its description.
    #[serde(default)]
    pub unreadable: bool,
    /// It is given to every bot, by the server or by its owner; none for the bot's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<SkillLayer>,
    /// It is neither changed nor taken away on one bot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Given to every bot, and turned off for this one: it is not in the bot's folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The bot's own, in place of one of this name that every bot is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<SkillLayer>,
}

/// Which bots a shared skill is given to.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SkillLayer {
    /// Every bot on the server; only its managers change it.
    Server,
    /// Every bot of one person.
    Person,
}

/// A skill given to every bot of a layer (`GET /api/shared-skills`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedSkill {
    pub name: String,
    pub description: String,
    pub layer: SkillLayer,
    #[serde(default)]
    pub locked: bool,
}

/// `PUT /api/shared-skills/{layer}/{name}`: gives the skill to every bot of the layer as `bot` has it, or in the words
/// sent; with neither, only `locked` changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PutSharedSkill {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

/// A skill with its instructions (`GET /api/bots/{bot}/skills/{name}`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillText {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// `PUT /api/bots/{bot}/skills/{name}`: the name is lowercase letters and digits joined by hyphens.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PutSkill {
    /// When the agent should use it; one line.
    pub description: String,
    pub body: String,
}

/// A skill each new bot of the person's is given (`GET /api/new-bot-skills`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewBotSkill {
    pub name: String,
    /// The bot it is taken from, as it is there when a new bot is made.
    pub bot: String,
}

/// `PUT /api/new-bot-skills/{name}`: gives the skill `name` of this bot to each new bot of the person's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GiveNewBots {
    pub bot: String,
}

/// A skill a bot proposed (`GET /api/skill-suggestions`). Nothing is in the bot's folder until the person accepts.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillSuggestion {
    pub id: String,
    pub bot: String,
    /// The chat the bot proposed it in, if that chat still exists.
    #[serde(default)]
    pub chat: Option<String>,
    pub name: String,
    pub description: String,
    pub body: String,
    /// Unix milliseconds.
    pub created_at: i64,
    /// It replaces the bot's skill of this name, rather than adding a new one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updates: bool,
    /// How this text did in the bot's cases for the skill, when they ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<crate::CaseEvidence>,
    /// Why, and the finished work it came from, for one suggested from the bot's tasks and routine runs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<crate::WorkSource>,
}

/// `POST /api/skill-suggestions/{id}/accept`: what the person changed in the proposal; a field left out stays as the bot
/// wrote it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AcceptSkillSuggestion {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

/// A change to one of a bot's skills, newest first in [`SkillHistory`]. The texts are cut when long.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillChange {
    pub id: String,
    pub bot: String,
    pub name: String,
    /// What the skill said before; none when it was added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// What it said after; none when it was taken away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// `person`, `bot`, `shared` (a skill given to every bot) or `outside` (its file was found changed).
    pub by: String,
    /// The person who made it, when it was someone else than the one asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    pub at: i64,
    /// Whether it can be taken back now: nothing changed the skill since.
    pub restorable: bool,
}

/// `GET /api/bots/{bot}/skill-history`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillHistory {
    pub changes: Vec<SkillChange>,
}

/// `POST /api/bots/{bot}/skills/{name}/restore`: the change to take back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSkill {
    pub change: String,
}

/// `GET /api/learned`: what the person's bots learned, and what of it waits for the person.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Learned {
    pub bots: Vec<LearnedBot>,
    /// What the bots found missing or wrong in their notes.
    pub flags: Vec<crate::MemoryFlag>,
    /// The skills they propose.
    pub suggestions: Vec<SkillSuggestion>,
    /// The notes suggested from their finished work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note_suggestions: Vec<crate::NoteSuggestion>,
    pub skill_changes: Vec<SkillChange>,
    pub note_changes: Vec<crate::NoteChange>,
}

/// How much one bot keeps.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LearnedBot {
    pub bot: String,
    pub notes: u32,
    pub skills: u32,
}
