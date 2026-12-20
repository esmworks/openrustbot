//! Bringing a person's data from a Leafbot backup.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `PUT /api/import/leafbot/file`: a backup of the earlier Leaf Bot app, kept for the import that names it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LeafbotUpload {
    pub upload: String,
}

/// `POST /api/import/leafbot`: imports the backup sent before, opened with its password.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartLeafbotImport {
    pub upload: String,
    pub password: String,
}

debug_without_secrets!(StartLeafbotImport { upload; password });

/// Where the server's import of a Leaf Bot backup is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum LeafbotImportState {
    /// None has run since the server started.
    #[default]
    Idle,
    Running,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/import/leafbot`: the last import, with what it did once it is done, in the language asked for.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LeafbotImport {
    pub state: LeafbotImportState,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
