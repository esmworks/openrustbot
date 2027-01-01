//! The apps' side of a task's own copy of the project: turning it on for a bot, reading what the work changed, merging
//! it and removing the folder.

use super::{changes, merge, on, remove, why_not};
use crate::App;
use crate::api::{Body, Failure, body, own_bot, own_task, who_is};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use i18n::Key;
use protocol::{Bot, BotTaskWorktrees, ErrorCode, MergeTask, Person, SetBotTaskWorktrees, Task, TaskChanges};
use std::sync::Arc;

pub(crate) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new()
        .route("/api/bots/{bot}/task-worktrees", get(read).put(write))
        .route("/api/tasks/{task}/worktree", get(seen).delete(put_away))
        .route("/api/tasks/{task}/worktree/merge", post(merged))
}

/// What is merged or removed is on the server's own computer, so only one who runs or administers the server does it.
fn manages(app: &App, me: &Person) -> Result<(), Failure> {
    if me.id == app.owner.id || app.hub.manages_server(&me.id) { Ok(()) } else { Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::TaskWorktreeNotYours.into())) }
}

async fn page(app: &App, me: &Person, bot: &Bot) -> anyhow::Result<BotTaskWorktrees> {
    Ok(BotTaskWorktrees { on: on(app, &bot.id).await?, why_not: why_not(app, bot).await?.map(|t| t.render(app.locale_of(&me.id))) })
}

async fn read(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<BotTaskWorktrees>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    manages(&app, &me)?;
    Ok(Json(page(&app, &me, &bot).await?))
}

async fn write(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<SetBotTaskWorktrees>) -> Result<Json<BotTaskWorktrees>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    manages(&app, &me)?;
    let new = body(b)?.on;
    if new
        && let Some(why) = why_not(&app, &bot).await?
    {
        return Err(crate::api::bad(why));
    }
    if new != on(&app, &bot.id).await? {
        let sql = if new { "INSERT OR IGNORE INTO bot_task_worktrees (bot) VALUES (?)" } else { "DELETE FROM bot_task_worktrees WHERE bot = ?" };
        sqlx::query(sql).bind(&bot.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
        crate::access_log::record(&app, Some(&who_is(&me)), "bot.taskWorktrees", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(Json(page(&app, &me, &bot).await?))
}

async fn seen(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>) -> Result<Json<TaskChanges>, Failure> {
    let task = own_task(&app, &me, &task).await?;
    manages(&app, &me)?;
    Ok(Json(changes(&app, &me.id, &task).await?))
}

/// On a task of its own, so that a person who closes the app meanwhile does not leave it half done.
async fn merged(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>, b: Body<MergeTask>) -> Result<Json<Task>, Failure> {
    let task = own_task(&app, &me, &task).await?;
    manages(&app, &me)?;
    let commit = body(b)?.commit;
    let id = task.id.clone();
    let work = {
        let (app, owner) = (app.clone(), me.id.clone());
        tokio::spawn(async move { merge(&app, &owner, &task, &commit).await })
    };
    work.await.map_err(anyhow::Error::from)??;
    Ok(Json(own_task(&app, &me, &id).await?))
}

async fn put_away(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>) -> Result<Json<Task>, Failure> {
    let task = own_task(&app, &me, &task).await?;
    manages(&app, &me)?;
    let id = task.id.clone();
    let work = {
        let (app, owner) = (app.clone(), me.id.clone());
        tokio::spawn(async move { remove(&app, &owner, &task).await })
    };
    work.await.map_err(anyhow::Error::from)??;
    Ok(Json(own_task(&app, &me, &id).await?))
}
