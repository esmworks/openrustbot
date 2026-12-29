//! The server's own settings, as its managers see and change them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/settings`: the server's own settings. Changed by the owner and the admins.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerSettings {
    /// The IANA time zone spending is counted in; the server's own clock's when not set.
    pub timezone: String,
    #[serde(default)]
    pub daily_limit_usd: Option<f64>,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
    /// `provider/model` (as a codezal bot's model is written) that answers a turn when a bot's own account or model
    /// cannot, on the bot owner's key for that provider; empty for none.
    #[serde(default)]
    pub fallback_model: String,
    /// The Claude model (`fable`, `opus` or `sonnet`) Claude bots may consult mid-turn when their own model is of
    /// another family; empty for none. Its use is billed at its own rates.
    #[serde(default)]
    pub claude_advisor_model: String,
    /// `provider/model` that codezal bots may ask through the `advisor` tool, on the bot owner's key for that
    /// provider; empty for none. Its use is billed at its own rates.
    #[serde(default)]
    pub codezal_advisor_model: String,
    /// The engine a bot made without one starts on (`claude`, `codex`, `codezal` or another coding agent); empty
    /// is the server's own default.
    #[serde(default)]
    pub new_bot_engine: String,
    /// The model such a bot starts with, written as a bot's model is for that engine; empty is the engine's default.
    #[serde(default)]
    pub new_bot_model: String,
    /// Bots on Anthropic API keys keep their prompt cache an hour rather than five minutes: writing it costs twice
    /// the input price rather than a quarter more, and pays when a person writes again after a pause of five
    /// minutes to an hour. A routine's run with no run of its bot due within the hour keeps five minutes.
    #[serde(default)]
    pub prompt_cache_hour: bool,
    /// The most context a chat builds up before it is summarised, in tokens; 0 is the server's default (200K).
    #[serde(default)]
    pub context_limit_tokens: u64,
    /// What the AI plans the server's bots run on cost a month together, in US dollars; compared with what the work done
    /// on them would have cost at API prices.
    #[serde(default)]
    pub plans_monthly_usd: Option<f64>,
    /// What this server does beyond its usual work, each off until it is turned on.
    #[serde(default)]
    pub features: Features,
}

/// The features a server may have on. The list is closed: each is named here, and off when a server says nothing of it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    /// Bots look over the week's chats for work asked for again and again, and propose a skill for it.
    #[serde(default)]
    pub proactive_skill_proposals: bool,
    /// Managers may let a bot of their own look after the server, within rights they choose.
    #[serde(default)]
    pub bot_admin: bool,
}

/// Which features to turn on or off; one left out stays as it is, and an unknown one is refused.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditFeatures {
    #[serde(default)]
    pub proactive_skill_proposals: Option<bool>,
    #[serde(default)]
    pub bot_admin: Option<bool>,
}

/// `PATCH /api/settings`: only what is given changes. A limit of 0 removes it; an empty time zone goes back to the
/// server's clock's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditServerSettings {
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub daily_limit_usd: Option<f64>,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
    /// Empty removes the fallback model.
    #[serde(default)]
    pub fallback_model: Option<String>,
    /// Empty removes the Claude advisor.
    #[serde(default)]
    pub claude_advisor_model: Option<String>,
    /// Empty removes the codezal advisor.
    #[serde(default)]
    pub codezal_advisor_model: Option<String>,
    /// Empty goes back to the server's own default engine, and its model to that engine's default.
    #[serde(default)]
    pub new_bot_engine: Option<String>,
    #[serde(default)]
    pub new_bot_model: Option<String>,
    #[serde(default)]
    pub prompt_cache_hour: Option<bool>,
    /// 0 goes back to the server's default; otherwise between 20K and 1M tokens.
    #[serde(default)]
    pub context_limit_tokens: Option<u64>,
    /// 0 removes it.
    #[serde(default)]
    pub plans_monthly_usd: Option<f64>,
    #[serde(default)]
    pub features: Option<EditFeatures>,
}
