//! One bot on several of its person's servers. Each server has an ordinary bot of its own, with its own chats, tasks,
//! files, accounts and rights; what makes them one is a link, the same words on each, that the person's app carried
//! from one to the other while signed in to both. The servers never speak to each other, so none learns of another and
//! none can act on it, and a link lets nobody in: it is looked at only after the bot was found to be the asker's own.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use i18n::{Key, Text};
use protocol::{ErrorCode, ExportTemplate, ExportedTemplate, LinkBot, LinkedBot, LinkedBots, Person};

use crate::App;
use crate::api::{Body, Failure, bad, body, locale_of, own_bot, who_is};

fn conflict(key: Key, bot: &protocol::Bot) -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Text::with(key, [("bot", bot.name.clone())]))
}

pub(crate) async fn of(app: &App, bot: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT link FROM bot_links WHERE bot = ?").bind(bot).fetch_optional(&app.hub.read).await?)
}

/// The link must be the bot's own, so what comes from another server never lands on a bot it was not meant for.
pub(crate) async fn check(app: &App, bot: &protocol::Bot, link: &str) -> Result<(), Failure> {
    if of(app, &bot.id).await?.as_deref() == Some(link) { Ok(()) } else { Err(conflict(Key::BotLinkNone, bot)) }
}

async fn list(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<LinkedBots>, Failure> {
    let bots: Vec<(String, String)> = sqlx::query_as("SELECT l.bot, l.link FROM bot_links l JOIN bots b ON b.id = l.bot WHERE b.owner = ? ORDER BY l.linked_at")
        .bind(&me.id)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(LinkedBots { bots: bots.into_iter().map(|(bot, link)| LinkedBot { bot, link }).collect() }))
}

async fn link(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<LinkBot>) -> Result<Json<LinkedBot>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let given = match body(b)?.link {
        Some(link) => Some(uuid::Uuid::parse_str(link.trim()).map_err(|_| bad(Key::BotLinkBad))?.to_string()),
        None => None,
    };
    let (link, new) = {
        // Looked at and written under the one writer, so two requests at once cannot both take the place.
        let mut w = app.hub.writer().await;
        let have: Option<String> = sqlx::query_scalar("SELECT link FROM bot_links WHERE bot = ?").bind(&bot.id).fetch_optional(&mut *w).await.map_err(anyhow::Error::from)?;
        match (have, given) {
            (Some(have), None) => (have, false),
            (Some(have), Some(given)) if have == given => (have, false),
            (Some(_), Some(_)) => return Err(conflict(Key::BotLinkOther, &bot)),
            (None, given) => {
                // Random, not of the time: it tells another server nothing of when or where it was made.
                let link = given.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                let there: Option<String> = sqlx::query_scalar("SELECT b.name FROM bot_links l JOIN bots b ON b.id = l.bot WHERE l.link = ? AND b.owner = ?")
                    .bind(&link)
                    .bind(&me.id)
                    .fetch_optional(&mut *w)
                    .await
                    .map_err(anyhow::Error::from)?;
                if let Some(name) = there {
                    return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Text::with(Key::BotLinkTaken, [("bot", name)])));
                }
                sqlx::query("INSERT INTO bot_links (bot, link, linked_at) VALUES (?, ?, ?)").bind(&bot.id).bind(&link).bind(crate::now_ms()).execute(&mut *w).await.map_err(anyhow::Error::from)?;
                (link, true)
            }
        }
    };
    if new {
        crate::access_log::record(&app, Some(&who_is(&me)), "bot.linked", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(Json(LinkedBot { bot: bot.id, link }))
}

/// Only this server's bot leaves; the others stay one among themselves.
async fn unlink(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let gone = sqlx::query("DELETE FROM bot_links WHERE bot = ?").bind(&bot.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?.rows_affected();
    if gone > 0 {
        crate::access_log::record(&app, Some(&who_is(&me)), "bot.unlinked", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The bot as it can be made the same elsewhere: a team of one with its routines, by the rules every team file is
/// written by, and what of it stays here.
async fn definition(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, headers: HeaderMap, Path(bot): Path<String>) -> Result<Json<ExportedTemplate>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let given = ExportTemplate { name: bot.name, bots: vec![bot.id], routines: true, ..Default::default() };
    Ok(Json(crate::template_export::write(&app, &me, given, locale_of(&headers)).await?))
}

pub fn routes() -> axum::Router<Arc<App>> {
    use axum::routing::{get, post, put};
    axum::Router::new()
        .route("/api/linked-bots", get(list))
        .route("/api/bots/{bot}/link", put(link).delete(unlink))
        .route("/api/bots/{bot}/definition", get(definition))
        .route("/api/bots/{bot}/match", post(crate::bot_match::route))
}
