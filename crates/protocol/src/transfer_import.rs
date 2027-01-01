//! Bringing bots over from another bot app's export. How the import goes is told as a
//! [`LeafbotImport`](crate::LeafbotImport).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `PUT /api/import/transfer/file`: the export as the server read it, kept for the import that names it. Nothing has
/// been brought over yet.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TransferPreview {
    pub upload: String,
    /// What would come over and what would not, in the language asked for.
    pub lines: Vec<String>,
    /// The files of the bots' folders, which come over only when asked for, and their size in bytes.
    pub files: u64,
    pub bytes: u64,
}

/// `POST /api/import/transfer`: imports the export sent before.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartTransferImport {
    pub upload: String,
    /// The bots' folders and the one they share come over too.
    #[serde(default)]
    pub files: bool,
}
