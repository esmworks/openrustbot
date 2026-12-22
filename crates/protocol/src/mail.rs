//! Mail: who the person's bots mail without asking, and the bots' own addresses.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/mail` and `PUT /api/mail`: the addresses, or `@domain`s, the person's bots mail from the person's own
/// Gmail or Outlook without a card. A mail with anyone else on it still asks. `PUT` gives the whole list.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailSettings {
    #[serde(default)]
    pub recipients: Vec<String>,
}

/// `GET /api/mail-relay`: the server's mail relay, the domain bots' addresses are under, and the names given.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailRelay {
    /// Empty when bots have no addresses.
    pub domain: String,
    /// Whether the relay has a secret; it is shown only when made.
    pub has_secret: bool,
    #[serde(default)]
    pub names: Vec<MailName>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailName {
    pub name: String,
    pub bot: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetMailDomain {
    pub domain: String,
}

/// A new secret for the mail relay, and the path on this server it posts each message to (`?to=<recipient>`, with
/// `Authorization: Bearer <secret>`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailSecret {
    pub secret: String,
    pub path: String,
}

debug_without_secrets!(MailSecret { path; secret });

/// A bot's mail address and how much of its mail is unread.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotMailbox {
    /// The name before the `@`; none when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The server's mail domain; none when bots have no addresses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// The whole address, when both are set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub unread: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClaimMailName {
    /// Empty gives the address up.
    pub name: String,
}
