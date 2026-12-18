//! Pictures sent whole as `data:image/...;base64,` URLs: a person's own, and a bot's face.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/profile/photo` and `PUT /api/profile/photo`: the person's picture as a `data:image/...;base64,` URL;
/// none when they have none, or to take it away.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePhoto {
    #[serde(default)]
    pub photo: Option<String>,
}

/// A bot's own picture as a `data:image/png;base64,` URL. `PUT /api/bots/{bot}/picture` gives the bot one, which the
/// server keeps as a 256-pixel square and names in the bot's avatar as `picture:<hash>`; `GET
/// /api/bot-pictures/{hash}` reads it back; `POST /api/bot-pictures/draw` answers with one drawn from a description,
/// not yet given to any bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotPicture {
    #[serde(default)]
    pub picture: Option<String>,
}

/// `POST /api/bot-pictures/draw`: what the picture shows, in the person's words. It is drawn with their own key for a
/// provider that makes pictures.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DrawBotPicture {
    pub description: String,
}
