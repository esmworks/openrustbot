//! The browser profiles a person keeps for their bots. A profile is one set of sign-ins: the bots on it share what
//! sites remember of them (their cookies, kept in step by `browser_sync`), while each bot keeps a browser of its own, so
//! bots never wait for each other's pages. Every person has a shared profile, where their bots are unless moved; a bot
//! may have one of its own instead, or be put on a named one (one client's accounts, another's).
//!
//! A profile belongs to the bot's owner and only they move a bot or change a profile. A bot that moves closes its
//! browser, so no page keeps the sign-ins of the profile it left.

use crate::access::Caller;
use crate::api::{Body, Failure, bad, body};
use crate::{App, new_id, now_ms};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{BROWSER_PROFILE_NAME_MAX, BrowserProfile, ErrorCode, NameBrowserProfile, OWN_BROWSER_PROFILE, SHARED_BROWSER_PROFILE};
use sqlx::Row;
use std::sync::Arc;

pub const PATH: &str = "/api/browser-profiles";
pub const ONE: &str = "/api/browser-profiles/{id}";

/// Where a bot's browser keeps its sign-ins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What the browser's own folder is told apart by: empty on the shared profile (the folder a bot always had, so
    /// what it signed in to before stays), `own`, or `p-<profile>`.
    pub folder: String,
    /// The jar its cookies are kept in on the server, by name: shared with the profile's other bots, or the bot's
    /// alone on a profile of its own, where it keeps the sign-ins a site holds only until the browser closes.
    pub jar: Option<String>,
}

/// The place of `profile` (a bot's `browser_profile`) for `bot`, a bot of `owner`.
pub fn place(owner: &str, bot: &str, profile: Option<&str>) -> Place {
    match profile.filter(|p| !p.is_empty() && *p != SHARED_BROWSER_PROFILE) {
        None => Place { folder: String::new(), jar: Some(format!("shared-{owner}")) },
        Some(OWN_BROWSER_PROFILE) => Place { folder: OWN_BROWSER_PROFILE.to_owned(), jar: (!bot.is_empty()).then(|| format!("own-{bot}")) },
        Some(id) => Place { folder: format!("p-{id}"), jar: Some(format!("p-{id}")) },
    }
}

/// The place of `bot`'s browser now; a bot that is gone has one of its own, which shares nothing.
pub async fn place_of(app: &App, bot: &str) -> Place {
    match app.hub.bot(bot).await {
        Ok(Some((owner, b))) => place(&owner, bot, b.browser_profile.as_deref()),
        _ => place("", "", Some(OWN_BROWSER_PROFILE)),
    }
}

/// The profiles of `owner`, by name.
pub async fn list(app: &App, owner: &str) -> anyhow::Result<Vec<BrowserProfile>> {
    let rows = sqlx::query("SELECT id, name FROM browser_profiles WHERE owner = ? ORDER BY name COLLATE NOCASE, created_at").bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(|r| BrowserProfile { id: r.get(0), name: r.get(1) }).collect())
}

/// Whether `id` is one of `owner`'s profiles.
pub async fn owns(app: &App, owner: &str, id: &str) -> anyhow::Result<bool> {
    let found: Option<String> = sqlx::query_scalar("SELECT id FROM browser_profiles WHERE id = ? AND owner = ?").bind(id).bind(owner).fetch_optional(&app.hub.read).await?;
    Ok(found.is_some())
}

/// Checks the profile a bot of `owner` is moved to: the shared one, its own, or one of the owner's.
pub async fn check(app: &App, owner: &str, profile: &str) -> Result<(), Failure> {
    let profile = profile.trim();
    if profile.is_empty() || profile == SHARED_BROWSER_PROFILE || profile == OWN_BROWSER_PROFILE || owns(app, owner, profile).await? {
        Ok(())
    } else {
        Err(bad(Key::BrowserProfileUnknown))
    }
}

fn clean_name(name: &str) -> Result<String, Failure> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > BROWSER_PROFILE_NAME_MAX || name.chars().any(char::is_control) {
        return Err(bad(Key::BrowserProfileName));
    }
    Ok(name.to_owned())
}

fn no_such() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::BrowserProfileUnknown.into())
}

/// `GET /api/browser-profiles`: the caller's profiles; their shared one is not among them, it is every bot's unless moved.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Vec<BrowserProfile>>, Failure> {
    Ok(Json(list(&app, &caller.person.id).await?))
}

/// `POST /api/browser-profiles`
pub async fn create_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, b: Body<NameBrowserProfile>) -> Result<Json<BrowserProfile>, Failure> {
    let name = clean_name(&body(b)?.name)?;
    let id = new_id();
    {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO browser_profiles (id, owner, name, created_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(&caller.person.id)
            .bind(&name)
            .bind(now_ms())
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    Ok(Json(BrowserProfile { id, name }))
}

/// `PATCH /api/browser-profiles/{id}`: renames it; its sign-ins stay.
pub async fn rename_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(id): Path<String>,
    b: Body<NameBrowserProfile>,
) -> Result<Json<BrowserProfile>, Failure> {
    let name = clean_name(&body(b)?.name)?;
    let changed = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE browser_profiles SET name = ? WHERE id = ? AND owner = ?")
            .bind(&name)
            .bind(&id)
            .bind(&caller.person.id)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?
            .rows_affected()
    };
    if changed == 0 {
        return Err(no_such());
    }
    Ok(Json(BrowserProfile { id, name }))
}

/// `DELETE /api/browser-profiles/{id}`: its bots go back to the shared profile, their browsers closed, and the
/// sign-ins it kept are forgotten.
pub async fn delete_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let gone = {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM browser_profiles WHERE id = ? AND owner = ?").bind(&id).bind(&caller.person.id).execute(&mut *w).await.map_err(anyhow::Error::from)?.rows_affected()
    };
    if gone == 0 {
        return Err(no_such());
    }
    let moved: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE browser_profile = ?").bind(&id).fetch_all(&app.hub.read).await.map_err(anyhow::Error::from)?;
    let back = protocol::UpdateBot { browser_profile: Some(SHARED_BROWSER_PROFILE.to_owned()), ..Default::default() };
    for bot in &moved {
        app.hub.update_bot(bot, &back).await?;
        app.browsers.close(bot).await;
    }
    crate::browser_sync::forget(&app, &format!("p-{id}")).await;
    remove_folders(&app, &id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Removes the browser folders of profile `id` (`browser::profile_dir`), of every bot that was ever on it, not only
/// those on it now: a browser keeps what sites remember in its folder too.
async fn remove_folders(app: &App, id: &str) {
    let end = format!("-p-{id}");
    let Ok(mut all) = tokio::fs::read_dir(app.config.data_dir.join("browsers")).await else { return };
    while let Ok(Some(folder)) = all.next_entry().await {
        if folder.file_name().to_str().is_some_and(|n| n.ends_with(&end))
            && let Err(e) = tokio::fs::remove_dir_all(folder.path()).await
        {
            tracing::warn!(profile = id, "a browser folder of a deleted profile stays: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_is_on_its_owners_shared_profile_unless_moved_and_shares_nothing_on_its_own() {
        assert_eq!(place("ann", "b1", None), Place { folder: String::new(), jar: Some("shared-ann".into()) });
        assert_eq!(place("ann", "b1", Some("shared")), place("ann", "b1", None));
        assert_eq!(place("ann", "b1", Some("own")), Place { folder: "own".into(), jar: Some("own-b1".into()) });
        assert_eq!(place("ann", "", Some("own")), Place { folder: "own".into(), jar: None });
        assert_eq!(place("ann", "b1", Some("abc")), Place { folder: "p-abc".into(), jar: Some("p-abc".into()) });
    }
}
