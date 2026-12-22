//! What starts a routine other than its schedule: a mail, a table row, a message in Slack, Teams, Telegram or
//! WhatsApp, or a calendar event.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A filter is one condition a line, all of which must hold: `field=value` (the same, without regard to case),
/// `field!=value`, `field~=text` (holds the text) or `field` alone (is not empty). Empty means always.
/// Mail's fields are `from`, `to`, `subject` and `text`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EmailTrigger {
    #[serde(default)]
    pub filter: String,
    /// Mail to the bot's own address, not to the person's Gmail inbox: no Gmail connection is needed, and a mail
    /// starts its run as it arrives.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// Mail in the inbox of the person's connected Outlook, not of their Gmail. Means nothing with `own`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outlook: bool,
}

/// A table row as the trigger: the filter's fields are the table's column names.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableTrigger {
    /// The table's id.
    pub table: String,
    #[serde(default)]
    pub filter: String,
}

/// A Slack message as the trigger. The filter's fields are `from`, `text` and, for a reaction, `emoji` (its name,
/// such as `white_check_mark`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SlackTrigger {
    /// The channel's id: `C…` for a channel, `G…` for a private one.
    pub channel: String,
    #[serde(default)]
    pub filter: String,
    /// It also runs when someone adds a reaction to a message of the channel; `from` is who reacted and `text` the
    /// message. The Slack app needs the `reaction_added` event and the `reactions:read` permission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reactions: bool,
}

/// A Teams channel's message as the trigger. The filter's fields are `from` and `text`. Teams gives an app only the
/// messages that mention it, unless its manifest asks for a team's channel messages (`ChannelMessage.Read.Group`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TeamsTrigger {
    /// The channel's conversation id, as Teams gives it (`19:…@thread.tacv2`); a reply in one of its threads counts.
    pub channel: String,
    #[serde(default)]
    pub filter: String,
}

/// A Telegram group's message as the trigger, read by the Telegram bot the routine's own bot is connected to. The
/// filter's fields are `from` (the sender's name, `@username` or number), `chat` (the group's title) and `text`.
/// Telegram gives a bot only the messages that speak to it, unless its privacy mode is off or it is an admin there.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TelegramTrigger {
    /// The group: its number (`-100…`), or a public group's `@username`. Always named, since anyone may add a
    /// Telegram bot to a group of theirs, and its messages would then start runs.
    pub chat: String,
    #[serde(default)]
    pub filter: String,
}

/// New WhatsApp messages as the trigger: a run starts once a chat the link reads has been quiet for `wait` seconds
/// after them (at once with none), and is given the messages that came since its last run for that chat. The filter's
/// fields are `from` (the sender's number or name), `chat` (the chat's number, address or name) and `text`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppTrigger {
    /// The link's id.
    pub link: String,
    /// One chat (a number, or a group's address ending `@g.us`); none for every direct chat the link reads. A group
    /// starts a run only when it is named here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(default)]
    pub filter: String,
    /// The run may answer the direct chat that started it without the person pressing Send, at most a few messages an
    /// hour; anything else it writes waits as a draft. Never a group.
    #[serde(default)]
    pub answer: bool,
    /// How long a chat stays quiet before its new messages start a run, in seconds, at most
    /// [`WHATSAPP_WAIT_MAX`]. People write in bursts, so waiting gives one run the whole of what was said; 0 starts a run
    /// for each message as it comes, the next ones following once the run before is done.
    #[serde(default = "whatsapp_wait_default")]
    pub wait: u32,
}

/// The wait of a WhatsApp trigger that names none: a minute.
pub const WHATSAPP_WAIT_DEFAULT: u32 = 60;

/// The longest a WhatsApp trigger waits, in seconds.
pub const WHATSAPP_WAIT_MAX: u32 = 600;

fn whatsapp_wait_default() -> u32 {
    WHATSAPP_WAIT_DEFAULT
}

impl Default for WhatsAppTrigger {
    fn default() -> WhatsAppTrigger {
        WhatsAppTrigger { link: String::new(), chat: None, filter: String::new(), answer: false, wait: WHATSAPP_WAIT_DEFAULT }
    }
}

/// Whether a calendar trigger runs before an event starts or after it ends.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CalendarWhen {
    #[default]
    Before,
    After,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

fn fifteen() -> u32 {
    15
}

/// A calendar event as the trigger. The filter's fields are `title`, `guest`, `organizer` and `description`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarTrigger {
    #[serde(default)]
    pub when: CalendarWhen,
    /// How many minutes before the start or after the end, 0 to 1440.
    #[serde(default = "fifteen")]
    pub minutes: u32,
    #[serde(default)]
    pub filter: String,
}

impl Default for CalendarTrigger {
    fn default() -> Self {
        CalendarTrigger { when: CalendarWhen::Before, minutes: fifteen(), filter: String::new() }
    }
}
