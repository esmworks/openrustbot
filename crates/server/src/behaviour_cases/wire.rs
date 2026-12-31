//! The apps' side of a bot's cases, for those who may change the bot.

use super::{add, announce, checked_target, cleaned, kind_name, list, one_run, run, runs};
use crate::App;
use crate::api::{Body, Failure, INSTRUCTIONS_MAX, bad, body, usable_bot, who_is};
use crate::hub::Use;
use crate::notes::Error;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use i18n::{Key, Text};
use protocol::{BehaviourCase, BehaviourCases, Bot, CaseKind, CaseRun, CaseStatus, CaseTarget, ErrorCode, Person, SaveCase, StartCases};
use std::sync::Arc;

pub(crate) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new()
        .route("/api/bots/{bot}/cases", get(read).post(create))
        .route("/api/bots/{bot}/cases/{case}", put(save).delete(remove))
        .route("/api/bots/{bot}/case-runs", post(start))
        .route("/api/bots/{bot}/case-runs/{run}", delete(stop))
}

type Me = axum::Extension<Person>;

async fn read(State(app): State<Arc<App>>, axum::Extension(me): Me, Path(bot): Path<String>) -> Result<Json<BehaviourCases>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let runs = runs(&app, &me.id, &bot.id).await?;
    let mut cases = list(&app, &me.id, &bot.id).await?;
    for c in &mut cases {
        // A text that was only tried says nothing of the bot as it is.
        c.last = runs.iter().filter(|r| !r.candidate).flat_map(|r| &r.results).find(|r| r.case == c.id && r.status != CaseStatus::NotRun).map(|r| r.status);
    }
    Ok(Json(BehaviourCases { cases, runs, why_not: run::why_not(&bot).map(|t| t.render(app.locale_of(&me.id))) }))
}

fn no_such() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchCase.into())
}

async fn one(app: &App, me: &Person, bot: &Bot, id: &str) -> Result<BehaviourCase, Failure> {
    list(app, &me.id, &bot.id).await?.into_iter().find(|c| c.id == id).ok_or_else(no_such)
}

/// Who changed a bot's cases, and which: they decide what a later change is held to.
async fn changed(app: &App, me: &Person, bot: &Bot, case: &str) {
    crate::access_log::record(app, Some(&who_is(me)), "bot.cases", &bot.id, Some(&bot.name), &[case.to_owned()]).await;
    announce(app, &me.id, &bot.id).await;
}

async fn create(State(app): State<Arc<App>>, axum::Extension(me): Me, Path(bot): Path<String>, b: Body<SaveCase>) -> Result<Json<BehaviourCase>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let new = cleaned(&app, &me.id, &bot.id, body(b)?).await?;
    let id = add(&app, &me.id, &bot.id, &new, false).await?;
    changed(&app, &me, &bot, &new.name).await;
    Ok(Json(one(&app, &me, &bot, &id).await?))
}

/// Saving a case the bot proposed says yes to it.
async fn save(State(app): State<Arc<App>>, axum::Extension(me): Me, Path((bot, id)): Path<(String, String)>, b: Body<SaveCase>) -> Result<Json<BehaviourCase>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    one(&app, &me, &bot, &id).await?;
    let new = cleaned(&app, &me.id, &bot.id, body(b)?).await?;
    sqlx::query("UPDATE bot_cases SET name = ?, why = ?, kind = ?, of = ?, say = ?, expect = ?, waiting = 0, changed_at = ? WHERE id = ?")
        .bind(&new.name)
        .bind(&new.why)
        .bind(kind_name(new.target.kind))
        .bind(new.target.of.as_deref().unwrap_or_default())
        .bind(&new.say)
        .bind(serde_json::to_string(&new.expect).map_err(anyhow::Error::from)?)
        .bind(crate::now_ms())
        .bind(&id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    changed(&app, &me, &bot, &new.name).await;
    Ok(Json(one(&app, &me, &bot, &id).await?))
}

async fn remove(State(app): State<Arc<App>>, axum::Extension(me): Me, Path((bot, id)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let case = one(&app, &me, &bot, &id).await?;
    sqlx::query("DELETE FROM bot_cases WHERE id = ?").bind(&id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    changed(&app, &me, &bot, &case.name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `text` as it would be saved for `target`, or why it cannot be. A skill's may be its whole file or only its words.
pub(super) fn candidate(app: &App, bot: &str, target: &CaseTarget, text: &str) -> Result<String, Error> {
    match (target.kind, target.of.as_deref()) {
        (CaseKind::Skill, Some(name)) => {
            let saved = crate::skills::get(&app.config.data_dir, bot, name)?;
            let (description, body) = match crate::skills::parse(text) {
                Some((_, description, body)) => (description, body),
                None => (saved.map(|s| s.description).unwrap_or_default(), text.to_owned()),
            };
            let description = crate::skills::check(name, &description, &body).map_err(Error::Refused)?;
            Ok(crate::skills::text(name, &description, &body))
        }
        (CaseKind::Routine, _) => crate::routines::checked_prompt(text),
        _ if text.chars().count() > INSTRUCTIONS_MAX => Err(Error::Refused(Text::with(Key::InstructionsLength, [("max", INSTRUCTIONS_MAX.to_string())]))),
        _ => Ok(text.trim().to_owned()),
    }
}

async fn start(State(app): State<Arc<App>>, axum::Extension(me): Me, Path(bot): Path<String>, b: Body<StartCases>) -> Result<Json<CaseRun>, Failure> {
    let asked = body(b)?;
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let target = match &asked.target {
        Some(t) => Some(checked_target(&app, &me.id, &bot.id, t).await?),
        None => None,
    };
    let text = match (asked.candidate.as_deref(), &target) {
        (None, _) => None,
        (Some(_), None) => return Err(bad(Key::CasesCandidate)),
        (Some(text), Some(t)) => Some(candidate(&app, &bot.id, t, text)?),
    };
    let mut cases = super::of_target(&app, &me.id, &bot.id, target.as_ref()).await?;
    cases.retain(|c| asked.cases.is_empty() || asked.cases.contains(&c.id));
    Ok(Json(run::start(&app, run::Ask { person: &me.id, bot: &bot, origin: "person", cases, target, text }).await?))
}

async fn stop(State(app): State<Arc<App>>, axum::Extension(me): Me, Path((bot, id)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    one_run(&app, &me.id, &bot.id, &id).await?.ok_or_else(no_such)?;
    run::stop(&id);
    Ok(StatusCode::NO_CONTENT)
}
