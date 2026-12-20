//! The pages bots made that the person keeps among their apps.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A page a bot made, kept with the data it stores. Each is its person's own: a bot shows it in a chat, and the person
/// (or the bot, when asked) saves it among their apps.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageApp {
    pub id: String,
    /// The bot that made it; none once that bot is deleted (the app stays).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    pub name: String,
    /// Where the page opens: a path on the server whose secret part stands for the person, for this page only. The
    /// page cannot reach anything else of theirs.
    pub link: String,
    /// When it was saved among the person's apps; none while it is only shown in a chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<i64>,
    /// How many values the page keeps.
    #[serde(default)]
    pub kept: i64,
    pub updated_at: i64,
    /// Its icon on the Apps page, SVG markup its bot drew; none shows its name's first letter on its bot's colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// `GET /api/apps`: the pages the person saved among their apps, the newest change first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PageApps {
    pub apps: Vec<PageApp>,
}
