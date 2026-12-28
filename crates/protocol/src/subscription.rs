//! The server's own sign-ins to the people's subscriptions (Claude, ChatGPT, Google, OpenCode) through the agent CLIs it runs.
//! One login per CLI serves every bot on it, beside the accounts added for bots to move to (`ai_account`), so only the
//! server's owner and admins see and change them. Where a path names a subscription, an added account's id stands for
//! that account's own sign-in.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/subscriptions`: one CLI the server can sign in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    /// `claude`, `codex`, `antigravity` or `opencode`, the engine that uses it.
    pub id: String,
    /// The subscription: Claude, ChatGPT, Google, OpenCode.
    pub name: String,
    /// The CLI that signs in to it: Claude Code, Codex, Antigravity, OpenCode.
    pub cli: String,
    /// Whether the CLI is on the server; it is downloaded when the server starts, so it may not be there yet.
    pub installed: bool,
    /// Why the server could not install the CLI, while it is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_error: Option<String>,
    pub signed_in: bool,
    /// The sign-in under way, when one is.
    #[serde(default)]
    pub sign_in: Option<SignIn>,
    /// The accounts added beside the server's own sign-in, in the order they were added. A Claude account has a token
    /// rather than a sign-in, so none is listed here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<SignedAccount>,
}

impl Subscription {
    /// Whether some bot can run on it: the server's own sign-in, or an account signed in beside it.
    pub fn answers(&self) -> bool {
        self.signed_in || self.accounts.iter().any(|a| a.signed_in)
    }
}

/// An added account's sign-in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignedAccount {
    pub id: String,
    pub label: String,
    pub signed_in: bool,
    #[serde(default)]
    pub sign_in: Option<SignIn>,
}

/// A sign-in under way: what the person does on the vendor's page, and where it is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignIn {
    /// The vendor's page to open.
    pub url: String,
    /// The code to enter on that page (a device code). None when the page gives a code to paste back instead.
    #[serde(default)]
    pub code: Option<String>,
    pub state: SignInState,
    /// Why it failed.
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SignInState {
    /// Waiting for the person on the vendor's page (and, without a device code, for the code they paste here).
    Waiting,
    /// The code reached the CLI, which is finishing.
    Checking,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `POST /api/subscriptions/{id}/code`: the code the vendor's page showed.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignInCode {
    pub code: String,
}

debug_without_secrets!(SignInCode { ; code });
