//! Which of a vault a bot may use, the server's own vault, and what bots used of either.

use crate::{VaultKey, VaultLogin};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a thing kept in a vault is. A site's login goes into the browser only, and a key into requests only.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "snake_case")]
pub enum VaultKind {
    #[default]
    Key,
    Login,
    Card,
    Contact,
    /// A connected password manager, with all the logins it gives.
    Manager,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/vault/access/{bot}`: what the bot may use of the caller's vault, in the caller's chats.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultAccess {
    /// Whether the bot uses only what it was given; otherwise it uses all of the caller's vault.
    pub limited: bool,
    /// The caller's vault, then what the bot was given of the server's.
    pub items: Vec<VaultAccessItem>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultAccessItem {
    pub kind: VaultKind,
    pub item: String,
    /// A key's name, a login's username, or what a card or record is called.
    pub name: String,
    /// The origin or site it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Whether it is of the server's vault, which only those who look after the server give.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server: bool,
    pub granted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

/// `PUT /api/vault/access/{bot}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LimitVault {
    pub limited: bool,
}

/// `PUT /api/vault/access/{bot}/{kind}/{item}`: gives it to the bot; `DELETE` on the same path takes it back. The same
/// under `/api/server-vault/access/…` for the server's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GrantVaultItem {
    /// When it ends by itself; none for until it is taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

/// `GET /api/server-vault`: the keys and logins kept for the server, for those who look after it. Kept with
/// `POST /api/server-vault/keys` and `/logins`, as a person's are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerVault {
    pub keys: Vec<VaultKey>,
    pub logins: Vec<VaultLogin>,
    /// Every bot on the server, each with what it was given.
    pub bots: Vec<ServerVaultBot>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerVaultBot {
    pub bot: String,
    pub name: String,
    /// The name of whose bot it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The ids of the keys and logins it was given.
    pub items: Vec<String>,
}

/// `GET /api/vault/uses`: what bots used lately of the caller's vault, newest first; `GET /api/server-vault/uses` of
/// the server's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultUses {
    pub uses: Vec<VaultUse>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultUse {
    pub kind: VaultKind,
    pub item: String,
    pub name: String,
    pub bot: String,
    pub bot_name: String,
    /// Whose chat it was used in, for the server's vault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The origin or site it went to.
    pub place: String,
    pub at: i64,
}
