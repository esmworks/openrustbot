//! Talking with bots from Telegram and other chat apps.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/telegram`: the Telegram bot a bot answers through. The token
/// is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TelegramLink {
    /// The Telegram bot's user name, without `@`.
    pub username: String,
    /// The Telegram bot's display name.
    pub name: String,
    /// Opening this in Telegram and pressing Start pairs the account that does it; single-use, until `pair_until`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_link: Option<String>,
    /// Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_until: Option<i64>,
    /// The paired Telegram account's name; none until one is paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<String>,
    /// The chat the paired account writes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Why the link stopped listening, in English; none while it works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `PUT /api/bots/{bot}/telegram`: connects the bot to the Telegram bot of this token (BotFather's), replacing any.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectTelegram {
    /// The token, or text holding it.
    pub token: String,
}

debug_without_secrets!(ConnectTelegram { ; token });

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/chat-apps/{kind}` (`slack`, `discord` or `teams`): the Slack
/// app, Discord bot or Azure bot a bot answers through. The tokens are never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatAppLink {
    /// The app's bot user name.
    pub name: String,
    /// Sending `pair <code>` to the app in a direct message pairs the account that does it; single-use, until
    /// `pair_until`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_code: Option<String>,
    /// Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_until: Option<i64>,
    /// The paired account's name; none until one is paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<String>,
    /// The chat the paired account writes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Why the link stopped listening, in English; none while it works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Teams only: the messaging endpoint to give the Azure bot. A full address when the server knows the one it is
    /// reached at from outside, else only the path, to which that address is put in front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

/// `PUT /api/bots/{bot}/chat-apps/{kind}`: connects the bot to the app of these tokens, replacing any.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectChatApp {
    /// Slack's bot token (`xoxb-`), Discord's bot token, or the Azure bot's client secret; or text holding it.
    pub token: String,
    /// Slack's app-level token (`xapp-`) that opens Socket Mode; not for Discord or Teams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_token: Option<String>,
    /// Teams only: the Azure bot's Microsoft App ID (a GUID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Teams only: the Azure tenant of a single-tenant bot; none for a multi-tenant one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant: Option<String>,
}

debug_without_secrets!(ConnectChatApp { app_id, tenant; token, app_token });
