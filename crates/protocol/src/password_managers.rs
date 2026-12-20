//! Password managers a person connects to their vault, so their bots sign in with the logins kept there without
//! each one being copied in. A password is read from the manager only when a page asks for it, and not kept.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PasswordManagerKind {
    /// Through its `bw` program, with the account's API key and master password.
    #[default]
    Bitwarden,
    /// Through its `pass-cli` program, with a personal access token.
    ProtonPass,
    /// One a newer server knows, so an older app still reads the list it is in.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Why a manager could not be read last time.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PasswordManagerProblem {
    /// The details it is connected with are no longer taken.
    Auth,
    /// The vault or folder named is not there.
    Scope,
    /// Its program is not installed where the server runs.
    NoCli,
    Failed,
    /// One a newer server knows, so an older app still reads the manager it is on.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PasswordManager {
    pub id: String,
    pub kind: PasswordManagerKind,
    /// The folder (Bitwarden) or vault (Proton Pass) read; empty for all a Proton Pass token sees.
    pub scope: String,
    /// A Bitwarden server of the person's own, or the EU one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// How many logins the last read found.
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<PasswordManagerProblem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PasswordManagerList {
    pub managers: Vec<PasswordManager>,
}

/// `POST /api/vault/managers`: connects a manager. It is read once first; nothing is kept when that fails.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewPasswordManager {
    pub kind: PasswordManagerKind,
    #[serde(default)]
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// Proton Pass's personal access token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Bitwarden's API key and master password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

debug_without_secrets!(NewPasswordManager { kind, scope, server, client_id; token, client_secret, password });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_or_a_problem_from_a_newer_server_is_read_as_unknown() {
        let list: PasswordManagerList = serde_json::from_str(
            r#"{"managers":[{"id":"m","kind":"onePassword","scope":"","count":1,"problem":"locked","createdAt":1},{"id":"b","kind":"bitwarden","scope":"Bots","count":2,"createdAt":1}]}"#,
        )
        .unwrap();
        assert_eq!(list.managers.iter().map(|m| (m.kind, m.problem)).collect::<Vec<_>>(), [
            (PasswordManagerKind::Unknown, Some(PasswordManagerProblem::Unknown)),
            (PasswordManagerKind::Bitwarden, None),
        ]);
    }
}
