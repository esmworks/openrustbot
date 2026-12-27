//! The coding agents and model providers a bot can run on, besides Claude.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A model provider the person can give a key for, in `GET /api/providers`. The key itself is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    /// What a bot's model starts with: `openrouter` in `openrouter/moonshotai/kimi-k2`.
    pub id: String,
    pub name: String,
    /// Whether a key is set (for `custom`: whether the endpoint is set).
    pub set: bool,
    /// The endpoint of the person's own provider.
    #[serde(default)]
    pub base_url: Option<String>,
}

/// The engines of the other coding agents, by id and name, as the server's catalog lists them (a server test keeps the
/// two equal). A client that knows the ids can tell such a bot's engine from the others without asking the server.
pub const AGENT_ENGINES: [(&str, &str); 6] = [
    ("opencode", "OpenCode"),
    ("gemini", "Gemini CLI"),
    ("kimi", "Kimi Code"),
    ("cursor", "Cursor"),
    ("copilot", "GitHub Copilot"),
    ("antigravity", "Gemini (Antigravity)"),
];

/// The name of one of the other coding agents by its engine's id.
pub fn agent_name(engine: &str) -> Option<&'static str> {
    AGENT_ENGINES.iter().find(|(id, _)| *id == engine).map(|(_, name)| *name)
}

/// One of the other coding agents a server can run (OpenCode, Gemini CLI, …), in `GET /api/agents`. The `id` is the
/// engine's name; its models are at `GET /api/models/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    /// Whether the agent is on the server. The server installs OpenCode and Antigravity, the others are installed by hand.
    pub installed: bool,
}

/// `PUT /api/providers/{provider}`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetProvider {
    /// The API key; required except for `custom`, where an endpoint may need none.
    #[serde(default)]
    pub key: Option<String>,
    /// Required for `custom`, an `http` or `https` address of an OpenAI-compatible API (`…/v1`).
    #[serde(default)]
    pub base_url: Option<String>,
}

debug_without_secrets!(SetProvider { base_url; key });
