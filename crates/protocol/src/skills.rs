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
