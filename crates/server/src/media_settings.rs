//! Which provider and model make the pictures and videos a person's bots make. Kept on the person, as the voice
//! settings are, because their key pays: the tools read it for the bot's owner. Empty is automatic, the first provider
//! in `Media::providers` the owner has a key for with its usual model, so a key alone is enough, as it was before this
//! could be chosen.

use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::Json;
use axum::extract::State;
use i18n::Key;
use protocol::{EditMediaSettings, MediaSettings, Person};
use std::sync::Arc;

/// What is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Media {
    Image,
    Video,
}

impl Media {
    /// The providers that make this, in the order an automatic choice tries them.
    pub fn providers(self) -> &'static [&'static str] {
        match self {
            Media::Image => &["openai", "xai", "gemini"],
            Media::Video => &["xai", "gemini"],
        }
    }

    /// The model a provider is asked for when the person chose none.
    pub fn usual(self, provider: &str) -> Option<&'static str> {
        match (self, provider) {
            (Media::Image, "openai") => Some("gpt-image-2"),
            (Media::Image, "xai") => Some("grok-imagine-image-2.0"),
            (Media::Image, "gemini") => Some("gemini-3.1-flash-image"),
            (Media::Video, "xai") => Some("grok-imagine-video-1.5"),
            (Media::Video, "gemini") => Some("gemini-omni-1.1-flash"),
            _ => None,
        }
    }
}

/// The person's settings.
pub async fn read(app: &App, person: &str) -> anyhow::Result<MediaSettings> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT image_model, video_model FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    let (image, video) = row.unwrap_or_default();
    Ok(MediaSettings { image, video })
}

/// The provider and model id of a saved `provider/model`, when the provider makes `kind`. A model id goes into the
/// provider's address for Gemini, so it is only the characters a model id is made of, and none of its parts is empty
/// or a dot or two: those would take the request to another path than the model's.
pub fn chosen(kind: Media, model: &str) -> Option<(&'static str, &str)> {
    let (provider, id) = model.split_once('/')?;
    let provider = kind.providers().iter().copied().find(|p| *p == provider)?;
    let fits = !id.is_empty()
        && id.len() <= 200
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/'))
        && id.split('/').all(|part| !matches!(part, "" | "." | ".."));
    fits.then_some((provider, id))
}

/// The providers to try for `kind`, each with its model: the one the person chose, or every provider with its usual
/// model when they chose none.
pub fn candidates(kind: Media, saved: &str) -> Vec<(&'static str, String)> {
    if let Some((provider, id)) = chosen(kind, saved.trim()) {
        return vec![(provider, id.to_owned())];
    }
    kind.providers().iter().filter_map(|p| Some((*p, kind.usual(p)?.to_owned()))).collect()
}

/// What `owner` chose for `kind`.
pub async fn saved(app: &App, owner: &str, kind: Media) -> anyhow::Result<String> {
    let s = read(app, owner).await?;
    Ok(match kind {
        Media::Image => s.image,
        Media::Video => s.video,
    })
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<MediaSettings>, Failure> {
    Ok(Json(read(&app, &me.id).await?))
}

pub async fn edit(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, b: Body<EditMediaSettings>) -> Result<Json<MediaSettings>, Failure> {
    let edit = body(b)?;
    for (kind, given, column, refused) in [
        (Media::Image, edit.image.as_deref(), "image_model", Key::MediaImageModel),
        (Media::Video, edit.video.as_deref(), "video_model", Key::MediaVideoModel),
    ] {
        let Some(m) = given.map(str::trim) else { continue };
        if !m.is_empty() && chosen(kind, m).is_none() {
            return Err(bad(refused));
        }
        sqlx::query(&format!("UPDATE people SET {column} = ? WHERE id = ?"))
            .bind(m)
            .bind(&me.id)
            .execute(&mut *app.hub.writer().await)
            .await
            .map_err(anyhow::Error::from)?;
    }
    Ok(Json(read(&app, &me.id).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_names_a_provider_that_makes_it_and_a_plain_model_id() {
        assert_eq!(chosen(Media::Image, "gemini/gemini-3.1-flash-image"), Some(("gemini", "gemini-3.1-flash-image")));
        assert_eq!(chosen(Media::Video, "openai/sora-2"), None, "OpenAI makes no videos here");
        assert_eq!(chosen(Media::Image, "deepseek/anything"), None);
        assert_eq!(chosen(Media::Image, "gemini/a b?c"), None, "a model id is not a path or a query");
        assert_eq!(chosen(Media::Image, "openai/"), None);
        assert_eq!(chosen(Media::Image, "gemini/../../v1beta/cachedContents/x"), None, "a model id stays under models/");
        assert_eq!(chosen(Media::Image, "gemini/a//b"), None);
        assert_eq!(chosen(Media::Image, "gemini/./x"), None);
        assert_eq!(chosen(Media::Image, "gemini/tunedModels/my-model"), Some(("gemini", "tunedModels/my-model")));
    }

    #[test]
    fn nothing_chosen_tries_every_provider_with_its_usual_model_in_order() {
        let auto = candidates(Media::Image, "");
        assert_eq!(auto.iter().map(|(p, _)| *p).collect::<Vec<_>>(), ["openai", "xai", "gemini"]);
        assert_eq!(auto[0].1, "gpt-image-2");
        assert_eq!(candidates(Media::Video, "gemini/gemini-omni-1.1-flash"), [("gemini", "gemini-omni-1.1-flash".to_owned())]);
        // A choice the server no longer takes is treated as none, so pictures keep coming.
        assert_eq!(candidates(Media::Video, "openai/sora-2").len(), 2);
    }
}
