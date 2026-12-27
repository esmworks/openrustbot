//! More AI accounts than the server's own sign-ins, for a bot to move to when its account hits a limit. The server
//! holds a Claude account's token sealed and never sends it back; an account of the other services is signed in on the
//! server, as its own sign-in is ([`crate::subscription`]). Only the owner and the admins change them.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The id the server's own sign-in goes by in a bot's `account` and `backupAccounts`.
pub const DEFAULT_ACCOUNT: &str = "default";

/// `GET /api/accounts`: one account a bot can run on. The secret is never part of it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AiAccount {
    /// [`DEFAULT_ACCOUNT`] for the server's own sign-in to Claude, which comes first and cannot be changed here.
    pub id: String,
    /// The engine whose bots run on it: `claude`, `codex`, `antigravity` or `opencode`.
    pub kind: String,
    pub label: String,
    /// `token` (from `claude setup-token`), `api_key`, or `sign_in` for the default account and those signed in on the
    /// server.
    pub credential: String,
    /// Unix milliseconds; 0 for the default account.
    pub created_at: i64,
}

/// `POST /api/accounts`
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewAiAccount {
    /// The engine it is for, `claude` when not given.
    #[serde(default)]
    pub kind: Option<String>,
    pub label: String,
    /// `token` (from `claude setup-token`) for Claude; `sign_in` for the others, which are then signed in as the
    /// server's own sign-ins are. `api_key` is refused, since a model paid by API key runs on a provider's key instead.
    pub credential: String,
    /// The token; empty for an account that is signed in.
    #[serde(default)]
    pub secret: String,
}

debug_without_secrets!(NewAiAccount { kind, label, credential; secret });

/// `PATCH /api/accounts/{id}`: only what is given changes. A new secret replaces the old one.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditAiAccount {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub secret: Option<String>,
}

debug_without_secrets!(EditAiAccount { label; secret });
