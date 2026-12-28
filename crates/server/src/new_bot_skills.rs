//! The skills a person gives to each new bot of theirs, so rules every bot follows (how to write to customers, what a
//! report looks like) need not be turned on by hand for each. A skill is taken from the bot it was chosen on, as it is
//! when the new bot is made; the words kept beside it stand in once that bot is gone or no longer has it. Bots there
//! already are left as they are.

use crate::access::Caller;
use crate::api::{Body, Failure, body, own_bot};
use crate::App;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{ErrorCode, GiveNewBots, NewBotSkill, SkillText};
use std::sync::Arc;

pub const PATH: &str = "/api/new-bot-skills";
pub const ONE: &str = "/api/new-bot-skills/{name}";

/// `GET /api/new-bot-skills`: what the caller's new bots are given.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Vec<NewBotSkill>>, Failure> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT name, bot FROM new_bot_skills WHERE owner = ? ORDER BY name").bind(&caller.person.id).fetch_all(&app.hub.read).await.map_err(anyhow::Error::from)?;
    Ok(Json(rows.into_iter().map(|(name, bot)| NewBotSkill { name, bot }).collect()))
}

/// `PUT /api/new-bot-skills/{name}`: the caller's new bots are given this skill of one of their bots, in place of one of
/// that name taken from another.
pub async fn give_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(name): Path<String>,
    b: Body<GiveNewBots>,
) -> Result<StatusCode, Failure> {
    let bot = own_bot(&app, &caller.person, &body(b)?.bot).await?;
    let Some(skill) = read(&app, &bot.id, &name).await? else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()));
    };
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT OR REPLACE INTO new_bot_skills (owner, name, bot, description, body) VALUES (?, ?, ?, ?, ?)")
        .bind(&caller.person.id)
        .bind(&skill.name)
        .bind(&bot.id)
        .bind(&skill.description)
        .bind(&skill.body)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/new-bot-skills/{name}`: new bots no longer get it; those that have it keep it.
pub async fn leave_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, Path(name): Path<String>) -> Result<StatusCode, Failure> {
    let mut w = app.hub.writer().await;
    sqlx::query("DELETE FROM new_bot_skills WHERE owner = ? AND name = ?").bind(&caller.person.id).bind(&name).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn read(app: &App, bot: &str, name: &str) -> anyhow::Result<Option<SkillText>> {
    let (data, bot, name) = (app.config.data_dir.clone(), bot.to_owned(), name.to_owned());
    tokio::task::spawn_blocking(move || crate::skills::get(&data, &bot, &name)).await?
}

/// Writes them into the folder of `bot`, which `owner` just made. The bot is there either way: one that could not be
/// written is only logged.
pub(crate) async fn give(app: &App, owner: &str, bot: &str) {
    if let Err(e) = give_all(app, owner, bot).await {
        tracing::warn!(bot, "a new bot was not given all the skills its owner chose for new bots: {e:#}");
    }
}

async fn give_all(app: &App, owner: &str, bot: &str) -> anyhow::Result<()> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT name, bot, description, body FROM new_bot_skills WHERE owner = ? ORDER BY name").bind(owner).fetch_all(&app.hub.read).await?;
    for (name, from, description, body) in rows {
        let skill = match read(app, &from, &name).await {
            Ok(Some(now)) => now,
            _ => SkillText { name, description, body },
        };
        let (data, bot) = (app.config.data_dir.clone(), bot.to_owned());
        tokio::task::spawn_blocking(move || crate::skills::put(&data, &bot, &skill.name, &skill.description, &skill.body)).await??;
    }
    Ok(())
}
