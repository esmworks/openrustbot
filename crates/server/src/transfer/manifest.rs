//! What a transfer's manifest says, as far as it is read here. What is only counted stays plain JSON, so a field this
//! server does not know cannot keep the rest from coming over.

use super::source::Source;
use super::{NewerTransfer, NotATransfer};
use serde::Deserialize;
use serde_json::Value;

pub const MANIFEST: &str = "openbot-transfer.json";
const FORMAT: &str = "openbot-instance-transfer";
const VERSION: u64 = 1;
/// The largest manifest read: it is held in memory whole.
const MANIFEST_MAX: u64 = 128 << 20;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    pub format: String,
    pub version: Value,
    pub agents: Vec<Value>,
    pub settings: Option<Value>,
    pub shared: Option<String>,
    pub signed_in: Vec<Value>,
    pub channels: Vec<Value>,
    pub shared_skills: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub more_skills: Vec<String>,
    /// Where its workspace is; none when the export was made without files.
    #[serde(default)]
    pub files: Option<String>,
    #[serde(default)]
    pub routines: Vec<Value>,
    #[serde(default)]
    pub one_time_routines: Vec<Value>,
    #[serde(default)]
    pub webhook_routines: Vec<Value>,
    #[serde(default)]
    pub memories: Vec<Memory>,
    #[serde(default)]
    pub archived_memories: Vec<Value>,
    #[serde(default)]
    pub preferences: Value,
    #[serde(default)]
    pub history: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub text: String,
    /// What the person chose, and what the bot did.
    #[serde(default)]
    pub inclusion: Option<String>,
    #[serde(default)]
    pub agent_inclusion: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub key: String,
    pub instruction: String,
    #[serde(default)]
    pub timezone: String,
    #[serde(default)]
    pub schedule: Value,
    #[serde(default)]
    pub limit_policy: Option<String>,
    #[serde(default)]
    pub missed_policy: Option<String>,
    #[serde(default)]
    pub check_script: Option<String>,
    #[serde(default)]
    pub ends_at: Option<String>,
    #[serde(default)]
    pub model: Option<Choice>,
}

/// A model as a routine or a backup names it.
#[derive(Deserialize)]
pub struct Choice {
    pub provider: String,
    pub model: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mcp_servers: Vec<Value>,
    pub custom_providers: Vec<Value>,
    pub custom_agents: Vec<Value>,
    pub sidebar_sections: Vec<Value>,
    pub workflows: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub name: String,
    #[serde(default)]
    pub agent_keys: Vec<String>,
}

#[derive(Deserialize)]
pub struct McpServer {
    pub name: String,
    #[serde(default)]
    pub transport: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
    /// Their names only: an export leaves the values out.
    #[serde(default)]
    pub headers: Vec<Value>,
}

pub fn read(source: &mut Source) -> anyhow::Result<Manifest> {
    let bytes = source.read(MANIFEST, MANIFEST_MAX)?.ok_or(NotATransfer)?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| NotATransfer)?;
    if manifest.format != FORMAT {
        return Err(NotATransfer.into());
    }
    match manifest.version.as_u64() {
        Some(VERSION) => Ok(manifest),
        Some(v) if v > VERSION => Err(NewerTransfer.into()),
        _ => Err(NotATransfer.into()),
    }
}
