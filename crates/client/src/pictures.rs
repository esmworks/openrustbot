//! Pictures sent whole as data URLs: the person's own, and the bots' faces, which a bot's avatar names by the hash the
//! server keeps them under.

use crate::refused::refusal;
use crate::{Api, query_name};

impl Api {
    /// The person's picture as a data URL.
    pub async fn profile_photo(&self) -> anyhow::Result<Option<String>> {
        Ok(self.call::<protocol::ProfilePhoto>(self.http.get(self.url("/api/profile/photo"))).await?.photo)
    }

    /// Sets the person's picture to a data URL, or takes it away.
    pub async fn set_profile_photo(&self, photo: Option<String>) -> anyhow::Result<protocol::MyProfile> {
        self.call(self.http.put(self.url("/api/profile/photo")).json(&protocol::ProfilePhoto { photo })).await
    }

    /// A bot's kept picture by the hash its avatar names (`picture:<hash>`), as a data URL; none when the server does
    /// not keep it (anymore).
    pub async fn bot_picture(&self, hash: &str) -> anyhow::Result<Option<String>> {
        let res = self.sent(self.http.get(self.url(&format!("/api/bot-pictures/{}", query_name(hash))))).await?;
        match res.status() {
            reqwest::StatusCode::NOT_FOUND => Ok(None),
            s if s.is_success() => Ok(res.json::<protocol::BotPicture>().await?.picture),
            _ => Err(refusal(res).await),
        }
    }

    /// Gives a bot a picture, a data URL, as its face; the bot comes back with its avatar naming it.
    pub async fn set_bot_picture(&self, bot: &str, picture: String) -> anyhow::Result<protocol::Bot> {
        let req = self.http.put(self.url(&format!("/api/bots/{bot}/picture"))).json(&protocol::BotPicture { picture: Some(picture) });
        Ok(pictures_kept(self.sent(req).await?).await?.json().await?)
    }

    /// A picture drawn from the description with the person's own key, as a data URL, given to no bot yet.
    pub async fn draw_bot_picture(&self, description: &str) -> anyhow::Result<String> {
        let req = self.http.post(self.url("/api/bot-pictures/draw")).json(&protocol::DrawBotPicture { description: description.to_owned() });
        let drawn: protocol::BotPicture = pictures_kept(self.sent(req).await?).await?.json().await?;
        drawn.picture.ok_or_else(|| anyhow::anyhow!("the server drew no picture"))
    }
}

/// A server from before bots had pictures of their own, which has no route for them.
#[derive(Debug)]
pub struct NoBotPictures;

impl std::fmt::Display for NoBotPictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("this server keeps no bot pictures")
    }
}

impl std::error::Error for NoBotPictures {}

/// The answer of a bot picture route, or why not: a 404 without the server's own words is a route it does not have.
async fn pictures_kept(res: reqwest::Response) -> anyhow::Result<reqwest::Response> {
    if res.status().is_success() {
        return Ok(res);
    }
    let json = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("application/json"));
    if res.status() == reqwest::StatusCode::NOT_FOUND && !json {
        return Err(anyhow::Error::new(NoBotPictures));
    }
    Err(refusal(res).await)
}
