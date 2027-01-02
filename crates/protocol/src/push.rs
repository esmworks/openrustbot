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

/// Whose notices a phone gets, which says what its token looks like.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PushPlatform {
    /// Apple's: the token is hex.
    #[default]
    Ios,
    /// Google's: the token is words of Google's own, and small and capital letters in it differ.
    Android,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `PUT /api/push/device`: this phone, for notices. `sealKey` is 32 random bytes (base64url) the phone made for
/// this server: the server seals each notice's words with it, so the relay and the phone's maker that carry them
/// cannot read them, and the phone opens them.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushRegister {
    /// The token the phone's maker gave it.
    pub token: String,
    /// None is an iPhone's.
    #[serde(default)]
    pub platform: Option<PushPlatform>,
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

debug_without_secrets!(PushRegister { platform, level, name, lang; token, seal_key });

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

/// What a notice is about, for a person to choose which they hear of.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    /// A bot asks something, with a question or a form.
    Question,
    /// A bot waits to be allowed a step.
    Approval,
    /// Work that failed.
    Error,
    /// What a routine wrote, or an alert it set.
    Routine,
    /// A bot's answer to the person.
    Reply,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl NoticeKind {
    pub const ALL: [NoticeKind; 5] = [NoticeKind::Question, NoticeKind::Approval, NoticeKind::Error, NoticeKind::Routine, NoticeKind::Reply];
}

/// Whether the person hears of one kind of news: from all their bots, or as an exception from `bot`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NoticeChoice {
    pub kind: NoticeKind,
    #[serde(default)]
    pub bot: Option<String>,
    pub on: bool,
}

/// `PUT /api/push/choices`: sets one choice; `on` none takes it back, so a bot is as all of them are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EditNoticeChoice {
    pub kind: NoticeKind,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub on: Option<bool>,
}

/// Whether news of `kind` from `bot` is told by `choices`: the bot's own choice, else the one for all, else yes.
pub fn notice_told(choices: &[NoticeChoice], kind: NoticeKind, bot: Option<&str>) -> bool {
    let chosen = |of: Option<&str>| choices.iter().find(|c| c.kind == kind && c.bot.as_deref() == of).map(|c| c.on);
    bot.and_then(|b| chosen(Some(b))).or_else(|| chosen(None)).unwrap_or(true)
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
    /// What the person hears of, on the phones and on their computers; what no choice names is told. None from a server
    /// that does not keep them.
    #[serde(default)]
    pub choices: Option<Vec<NoticeChoice>>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bots_own_choice_stands_over_the_one_for_all() {
        let choice = |kind, bot: Option<&str>, on| NoticeChoice { kind, bot: bot.map(Into::into), on };
        let choices = [choice(NoticeKind::Reply, None, false), choice(NoticeKind::Reply, Some("ada"), true), choice(NoticeKind::Error, Some("ada"), false)];
        assert!(notice_told(&choices, NoticeKind::Reply, Some("ada")));
        assert!(!notice_told(&choices, NoticeKind::Reply, Some("bora")) && !notice_told(&choices, NoticeKind::Reply, None));
        assert!(!notice_told(&choices, NoticeKind::Error, Some("ada")) && notice_told(&choices, NoticeKind::Error, Some("bora")));
    }
}
