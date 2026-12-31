//! Who uses the server and from which device: people, paired devices and their sessions, and the server's link to an
//! account service.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::account;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Someone who uses this server, as the others see them (`GET /api/people`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersonInfo {
    pub id: String,
    pub name: String,
    pub role: account::Role,
    /// Whether the person signs in with an account. Someone brought from a backup of the earlier app has none until
    /// they accept an invite made for them; none from a server too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked: Option<bool>,
    /// Invited to a bot, not to the server: they talk with what is shared with them by name and have nothing else here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guest: bool,
}

/// `POST /api/sessions/pair`: a device trades the code from the QR code for a session of its own.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairDevice {
    pub code: String,
    pub device: String,
}

debug_without_secrets!(PairDevice { device; code });

/// `POST /api/sessions/ticket`: a device trades a ticket from the account service for a session of its own.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TicketDevice {
    pub ticket: String,
    pub device: String,
}

debug_without_secrets!(TicketDevice { device; ticket });

/// The key a device uses from then on, as `Authorization: Bearer <token>`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceToken {
    pub token: String,
    pub session: String,
    pub me: Person,
    /// Unix ms after which the device needs a new ticket; none for a device paired with a code.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

debug_without_secrets!(DeviceToken { session, me, expires_at; token });

/// A device with a session on this server (`GET /api/sessions`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerSession {
    pub id: String,
    pub device: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// The session this request came with.
    pub current: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerSessions {
    pub sessions: Vec<ServerSession>,
}

/// `POST /api/link`: the owner links the server to an account service with the token it gave.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkAccount {
    /// The account service, like `https://account.example.com`. Empty with an install code: openrustbot.com's.
    #[serde(default)]
    pub service: String,
    /// A link token from the server's own account service, or an install code from openrustbot.com.
    pub token: String,
}

debug_without_secrets!(LinkAccount { service; token });

/// `GET /api/link`: whether the server is linked, and how its member list stands.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatus {
    pub linked: bool,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub server: Option<String>,
    /// The address phones are given; the server tells the account service.
    #[serde(default)]
    pub url: Option<String>,
    /// Unix ms of the last member list read from the account service.
    #[serde(default)]
    pub checked_at: Option<i64>,
    /// Why the last read failed, when it did.
    #[serde(default)]
    pub error: Option<String>,
}
