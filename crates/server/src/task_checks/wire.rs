//! The apps' side of a task's checks: a bot's commands, what they gave for a task, and running or stopping them.

use super::{again, cleaned, end, for_guest, rule, runs, why_not};
use crate::App;
use crate::api::{Body, Failure, body, own_bot, own_task, who_is};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use i18n::Key;
use protocol::{Bot, ErrorCode, Person, Task, TaskCheckRuns, TaskChecks, TaskChecksPage};
use std::sync::Arc;

pub(crate) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/bots/{bot}/checks", get(read).put(write)).route("/api/tasks/{task}/checks", get(list).post(start).delete(stop))
}

async fn page(app: &App, me: &Person, bot: &Bot) -> anyhow::Result<TaskChecksPage> {
    Ok(TaskChecksPage { rule: rule(app, &bot.id).await?, why_not: why_not(bot).map(|t| t.render(app.locale_of(&me.id))) })
}

/// A command runs on the server's own computer, so only one who runs or administers the server sets it, as with the
/// folder it runs in.
fn manages(app: &App, me: &Person) -> Result<(), Failure> {
    if me.id == app.owner.id || app.hub.manages_server(&me.id) { Ok(()) } else { Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::TaskChecksNotYours.into())) }
}

async fn read(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<TaskChecksPage>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    manages(&app, &me)?;
    Ok(Json(page(&app, &me, &bot).await?))
}

async fn write(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<TaskChecks>) -> Result<Json<TaskChecksPage>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    manages(&app, &me)?;
    let new = cleaned(body(b)?).map_err(crate::api::bad)?;
    if !new.checks.is_empty()
        && let Some(why) = why_not(&bot)
    {
        return Err(crate::api::bad(why));
    }
    if new != rule(&app, &bot.id).await? {
        let text = serde_json::to_string(&new).map_err(anyhow::Error::from)?;
        sqlx::query("INSERT INTO bot_task_checks (bot, rule) VALUES (?1, ?2) ON CONFLICT (bot) DO UPDATE SET rule = ?2")
            .bind(&bot.id)
            .bind(text)
            .execute(&mut *app.hub.writer().await)
            .await
            .map_err(anyhow::Error::from)?;
        crate::access_log::record(&app, Some(&who_is(&me)), "bot.checks", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(Json(page(&app, &me, &bot).await?))
}

async fn list(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>) -> Result<Json<TaskCheckRuns>, Failure> {
    let task = own_task(&app, &me, &task).await?;
    let mut runs = runs(&app, &task.id).await?;
    if app.hub.is_guest(&me.id) {
        runs = runs.into_iter().map(for_guest).collect();
    }
    Ok(Json(TaskCheckRuns { runs }))
}

async fn start(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>) -> Result<Json<Task>, Failure> {
    let task = own_task(&app, &me, &task).await?;
    again(&app, &me.id, &task).await?;
    Ok(Json(own_task(&app, &me, &task.id).await?))
}

async fn stop(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(task): Path<String>) -> Result<StatusCode, Failure> {
    let task = own_task(&app, &me, &task).await?;
    end(&task.id, super::End::Stopped);
    Ok(StatusCode::NO_CONTENT)
}
