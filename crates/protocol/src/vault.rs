//! The vault: keys and logins a person keeps for their bots to use without seeing them.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a vault key is put into a request.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyPlacement {
    /// `Authorization: Bearer <key>`.
    #[default]
    Bearer,
    /// In the header named `param`.
    Header,
    /// In the query parameter named `param`.
    Query,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/vault/keys`: an API key a person keeps; its value is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultKey {
    pub id: String,
    /// What bots call it.
    pub name: String,
    /// The only origin it is sent to, like `https://api.example.com`.
    pub origin: String,
    pub placement: KeyPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
    /// A trap key: it guards nothing, and a bot that uses it, or reaches its origin, is stopped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trap: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultKeys {
    pub keys: Vec<VaultKey>,
}

/// `POST /api/vault/keys`: keeps a key, in place of one of the same name. An empty `secret` keeps the value of the
/// key of that name when its origin stays the same.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewVaultKey {
    pub name: String,
    pub origin: String,
    #[serde(default)]
    pub placement: KeyPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// Empty for a trap key: the server makes one up.
    pub secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A key that guards nothing, shown to bots like the others (`VaultKey::trap`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trap: bool,
}

debug_without_secrets!(NewVaultKey { name, origin, placement, param, note, trap; secret });

/// `GET /api/vault/logins`: a person's sign-in to a website; its password and authenticator secret are never sent
/// back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultLogin {
    pub id: String,
    /// The site, like `example.com`; its subdomains share the login.
    pub site: String,
    pub username: String,
    /// Whether it keeps an authenticator secret, from which `browser_code` makes the site's six-digit codes.
    pub has_totp: bool,
    /// When to use it, in the person's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultLogins {
    pub logins: Vec<VaultLogin>,
}

/// `POST /api/vault/logins`: keeps a sign-in, in place of the one for the same site and username.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewVaultLogin {
    /// An address or a host; the site is taken from it.
    pub site: String,
    pub username: String,
    /// Needed for a new login; left out, the one kept goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The authenticator secret (base32) or its `otpauth://` link; left out, the one kept goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp: Option<String>,
    /// Takes the authenticator secret away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_totp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

debug_without_secrets!(NewVaultLogin { site, username, remove_totp, note; password, totp });
