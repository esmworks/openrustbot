//! A person's WhatsApp accounts, each linked to the server as one of the account's linked devices, the way WhatsApp Web
//! links: the person scans a QR code with the phone, or types a pairing code on it. A person may link more than one
//! (their own number and a firm's line). What a link reads is the person's choice and starts at nothing; bots read the
//! chats it keeps, and what a bot writes goes out only when the person presses Send, or by itself in a chat the person
//! handed to a routine that may answer.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a link stands. Each of these enums reads a value a newer server sends as `Unknown`, so an older app still
/// shows the rest of the answer.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WhatsAppState {
    /// Nothing is linked.
    #[default]
    Off,
    /// A QR code (or pairing code) waits to be used on the phone.
    Linking,
    /// A linked device is reaching WhatsApp.
    Connecting,
    Connected,
    /// The link stopped; `error` says why.
    Error,
    /// A value this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Which chats a link reads and keeps, groups among them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WhatsAppReads {
    /// Nothing is read or kept.
    #[default]
    None,
    /// Every chat and group but those the person set aside.
    All,
    /// Only the chats the person picked.
    Chosen,
    /// A value this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One linked account.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppStatus {
    /// The link's id; empty when the person has none.
    #[serde(default)]
    pub id: String,
    pub state: WhatsAppState,
    /// What the QR code holds while `linking`; it changes every minute or so, so a client reads the status again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr: Option<String>,
    /// The code to type on the phone (Linked devices, Link with phone number instead), when a number was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_code: Option<String>,
    /// Until when the link in progress waits, in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_until: Option<i64>,
    /// The linked account's number, digits only with the country code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The name the linked account goes by on WhatsApp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Why the link stopped or did not finish: `expired`, `loggedOut`, `unreachable`, `banned`, `outdated`,
    /// `replaced`, `otherAccount` (the phone linked another account than the link's) or `failed`; none while it works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub reads: WhatsAppReads,
    /// Drafts of this link waiting for the person to send them.
    #[serde(default)]
    pub drafts: u32,
}

/// `GET /api/whatsapp`: the person's linked accounts, oldest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppLinks {
    pub links: Vec<WhatsAppStatus>,
}

/// `POST /api/whatsapp/links` (a new account) and `POST /api/whatsapp/links/{id}/link` (the same account again, in
/// place of the device linked now once the new one is used).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkWhatsApp {
    /// The number of the account to link, with the country code: then a pairing code is shown too, for a phone that
    /// cannot scan the screen the QR code is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
}

/// `PATCH /api/whatsapp/links/{id}`: what the link reads.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWhatsApp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<WhatsAppReads>,
}

/// What the person set for one chat.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WhatsAppRule {
    /// Read and keep it.
    Read,
    /// Never read or keep it.
    Skip,
    /// A value this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A chat of a link.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppChat {
    /// The other side's number (digits with the country code), or the chat's WhatsApp address: a group's ends `@g.us`.
    pub chat: String,
    #[serde(default)]
    pub group: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the person set; none follows the link's `reads`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<WhatsAppRule>,
    /// Whether the link reads it now.
    pub read: bool,
    /// When its newest kept message came, in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_at: Option<i64>,
}

/// `GET /api/whatsapp/links/{id}/chats`: the link's chats (groups among them), newest first, `q` narrowing them by
/// name or number.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppChats {
    pub chats: Vec<WhatsAppChat>,
}

/// `PUT /api/whatsapp/links/{id}/chats`: sets what one chat does, naming it by its number or address (a number need
/// not have written yet, so a chat can be set aside before its first message).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetWhatsAppChat {
    pub chat: String,
    /// None goes back to following the link's `reads`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<WhatsAppRule>,
}

/// Where a draft stands.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WhatsAppDraftState {
    /// Waits for the person to send it.
    Draft,
    Sending,
    Sent,
    Failed,
    /// The person dropped it, or a newer draft to the same chat took its place.
    Dropped,
    /// A value this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A message a bot wrote to send from a link.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppDraft {
    pub id: String,
    pub link: String,
    pub chat: String,
    /// The chat's name, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_name: Option<String>,
    pub text: String,
    /// The bot that wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    pub state: WhatsAppDraftState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: i64,
}

/// `GET /api/whatsapp/drafts`: the drafts waiting for the person, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppDrafts {
    pub drafts: Vec<WhatsAppDraft>,
}

/// The most numbers a routine may write to without a card.
pub const WHATSAPP_RECIPIENTS_MAX: usize = 20;

/// `GET`/`PUT /api/routines/{routine}/whatsapp-recipients`: the numbers a run of the routine may write to from `link`
/// without a card. Only the person sets them; empty, every message waits for the person as before. A `PUT` replaces
/// the whole list; numbers come back as digits with their country code.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppRecipients {
    /// The link the numbers are written to from; empty when the list is.
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub numbers: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_a_newer_server_sends_is_read_as_unknown_and_the_rest_still_reads() {
        let links: WhatsAppLinks = serde_json::from_str(r#"{"links":[{"id":"a","state":"paused","reads":"some_new"},{"id":"b","state":"connected","reads":"all"}]}"#)
            .unwrap_or_default();
        let read: Vec<_> = links.links.iter().map(|l| (l.id.as_str(), l.state, l.reads)).collect();
        assert_eq!(read, [("a", WhatsAppState::Unknown, WhatsAppReads::Unknown), ("b", WhatsAppState::Connected, WhatsAppReads::All)]);
        let chats: WhatsAppChats = serde_json::from_str(r#"{"chats":[{"chat":"905321234567","rule":"mute","read":false}]}"#).unwrap_or_default();
        assert_eq!(chats.chats.first().and_then(|c| c.rule), Some(WhatsAppRule::Unknown));
        let drafts: WhatsAppDrafts = serde_json::from_str(r#"{"drafts":[{"id":"d","link":"a","chat":"x","text":"hi","state":"scheduled","createdAt":1}]}"#).unwrap_or_default();
        assert_eq!(drafts.drafts.first().map(|d| d.state), Some(WhatsAppDraftState::Unknown));
    }
}
