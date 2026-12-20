//! Sign-ins brought into the vault from a passwords file that a browser or a password manager exported (CSV). The
//! file is read on the server; the first call only says what would be added and what left out, and why, and nothing
//! is kept until the person says so with a second call.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `POST /api/vault/logins/import`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultImport {
    /// The file's text.
    pub csv: String,
    /// Keeps what the preview showed; left out, nothing is kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apply: bool,
}

debug_without_secrets!(VaultImport { apply; csv });

/// Why a line of the file is not brought in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum VaultImportReason {
    /// A card, a note or another kind of item in a password manager's export.
    NotLogin,
    NoPassword,
    /// The vault keeps a sign-in under an account; the line has none.
    NoUsername,
    /// No website's address: an app's sign-in, or an empty address.
    NoSite,
    /// Over plain http the bots neither type nor ask for a password.
    NotHttps,
    /// The file has the same site and account more than once; the first is taken.
    Duplicate,
    /// The vault already has it; it is left as it is there.
    Exists,
    TooLong,
    #[default]
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A sign-in the import brings, without its password.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportAdd {
    /// The file's line, counting the header as 1.
    pub line: u32,
    pub site: String,
    pub username: String,
    pub has_totp: bool,
}

/// A line the import leaves out.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportSkip {
    pub line: u32,
    pub site: String,
    pub username: String,
    pub reason: VaultImportReason,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportResult {
    pub add: Vec<VaultImportAdd>,
    pub skipped: Vec<VaultImportSkip>,
    /// Sign-ins taken without their authenticator setup, which could not be read.
    pub totp_dropped: u32,
    /// How many were kept; 0 for a preview.
    pub saved: u32,
}
