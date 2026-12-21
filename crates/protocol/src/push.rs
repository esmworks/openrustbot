//! Notices on the person's phones, and the live activities that show a running turn.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which notices a phone gets.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PushLevel {
    /// Answers, waiting cards and failed work.
    #[default]
    All,
    /// Only what waits for the person: cards, and work that failed.
    NeedsYou,
    Off,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `PUT /api/push/device`: this phone, for notices. `sealKey` is 32 random bytes (base64url) the phone made for
/// this server: the server seals each notice's words with it, so the relay that carries them to Apple cannot read
/// them, and the phone opens them.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushRegister {
    /// The APNs device token, hex.
    pub token: String,
    pub seal_key: String,
    /// None keeps the level the person chose for this phone before; the phone registers again on every start.
    #[serde(default)]
    pub level: Option<PushLevel>,
    /// The phone's name, to tell it from the person's other phones.
    #[serde(default)]
    pub name: Option<String>,
    /// The phone's language for the relay's own words (`tr`, `en`).
    #[serde(default)]
    pub lang: Option<String>,
}

debug_without_secrets!(PushRegister { level, name, lang; token, seal_key });

/// A phone that gets the person's notices.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushDevice {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub level: PushLevel,
    pub created_at: i64,
}

/// A bot whose answers send no notices, until `until` (unix milliseconds) or for good. Its cards still do.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushMute {
    pub bot: String,
    #[serde(default)]
    pub until: Option<i64>,
}

/// `GET /api/push`: the person's phones and muted bots, and whether the server can send at all (`available`:
/// linked to an account service whose relay holds Apple's key; `reason` says why not).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushDevices {
    pub available: bool,
    #[serde(default)]
    pub reason: Option<String>,
    pub devices: Vec<PushDevice>,
    #[serde(default)]
    pub mutes: Vec<PushMute>,
    /// When the phones are told while the person is at a computer; none from a server that does not look at that.
    #[serde(default)]
    pub away: Option<PushAway>,
}

/// `PUT /api/push/away`: a person at a computer that shows their bots' news hears it there, and their phones are told
/// once they have not touched it for `afterSeconds` (30 to 600). None tells the phones at once, wherever they are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PushAway {
    #[serde(default)]
    pub after_seconds: Option<u32>,
}

/// `POST /api/push/computer`: the person used this computer `idleSeconds` ago, and it shows them news of the level
/// `shows` itself; `off` when it shows none, which leaves all of it to the phones. `computer` is a name the app makes
/// for itself, which tells apart computers that all came in with the access key.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AtComputer {
    pub idle_seconds: u32,
    pub shows: PushLevel,
    #[serde(default)]
    pub computer: Option<String>,
}

/// `phones` is false when no phone of the person's waits for this, so the app need not say it again for a while.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AtComputerKept {
    pub phones: bool,
}

/// `PATCH /api/push/devices/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditPushDevice {
    pub level: PushLevel,
}

/// `PUT /api/chats/{chat}/activity`: the phone started a Live Activity for the chat's work and gives its push token,
/// so the server moves it on while the phone is closed.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityStart {
    pub token: String,
    /// When the work began, unix milliseconds.
    pub since: i64,
}

debug_without_secrets!(ActivityStart { since; token });

/// `pushing` is false when the server cannot move the activity on (no relay); the phone ends it itself then.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityStarted {
    pub pushing: bool,
}
