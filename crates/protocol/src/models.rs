//! The models a bot can be given, as the server lists them for each engine and provider.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A model a bot can be given, in `GET /api/models/claude`, `GET /api/models/codex`, `GET /api/models/{agent}` and `GET /api/providers/{provider}/models`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    /// What the bot's model is set to: `opus` for Claude, the provider's own id (`moonshotai/kimi-k2`) for a
    /// provider, whose bots name it as `provider/id`.
    pub id: String,
    pub name: String,
    /// The efforts the model takes, from [`EFFORTS`]; empty when it takes none. Not given when unknown, and then
    /// every effort is offered.
    #[serde(default)]
    pub efforts: Option<Vec<String>>,
    /// For the default, whose `id` is empty: the model it stands for now, as the engine names it ("Opus 5.5"). Not
    /// given when the engine does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_for: Option<String>,
}

/// How hard a bot's model can be told to think, lowest first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The models of Claude or of one provider. `error` says why the list is short or empty: no key, a key the
/// provider refused, a provider that lists none; a model it does not list can still be written by hand.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelList {
    pub models: Vec<ModelChoice>,
    #[serde(default)]
    pub error: Option<String>,
}
