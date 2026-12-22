//! All of a person's routines switched off at once, and the same ones on again. Before a trip, a change of plans or a
//! run of trouble with a service, the person stops every routine with one press instead of one switch at a time, and
//! puts back exactly those that were on: what was off before stays off. Each routine the pause switched off carries a
//! note ([`NOTE`]) until it is switched on again, by the resume or by hand, so the person can put them back days later
//! from any app, not only from the note's Undo.

use crate::App;
use crate::api::{Body, Failure, body, who_is};
use axum::extract::State;
use axum::routing::post;
use axum::{Extension, Json, Router};
use protocol::Person;
use std::sync::Arc;

/// The note a routine "Pause all" switched off carries, in `routine_events`.
const NOTE: &str = "paused:all";

/// A routine switched on, by any way: it is no longer one the pause holds.
pub(crate) async fn switched_on(app: &App, routine: &str) {
    crate::routine_triggers::forget(app, routine, NOTE).await;
}

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/routines/pause-all", post(pause_all))
        .route("/api/routines/resume", post(resume))
        .route("/api/routines/paused", axum::routing::get(paused))
}

/// The person's routines "Pause all" switched off that are still off, for the apps to offer to resume them.
async fn paused(State(app): State<Arc<App>>, Extension(me): Extension<Person>) -> Result<Json<Vec<String>>, Failure> {
    Ok(Json(held(&app, &me.id).await?))
}

async fn held(app: &App, owner: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT e.routine FROM routine_events e JOIN routines r ON r.id = e.routine WHERE e.key = ? AND r.owner = ? AND r.enabled = 0",
    )
    .bind(NOTE)
    .bind(owner)
    .fetch_all(&app.hub.read)
    .await?)
}

/// Switches off every routine of the person that is on, but not what follows their work: the apps do not show that as a
/// routine, and it has a switch of its own. Gives their ids, for the app to switch them on again.
async fn pause_all(State(app): State<Arc<App>>, Extension(me): Extension<Person>) -> Result<Json<Vec<String>>, Failure> {
    let mut paused = vec![];
    for routine in crate::routines::list(&app, &me.id).await?.into_iter().filter(|r| r.enabled && !r.follows_work) {
        let before = routine.clone();
        let change = protocol::EditRoutine { enabled: Some(false), ..Default::default() };
        match crate::routines::edit(&app, &me.id, routine, &change).await {
            Ok(changed) => {
                crate::access_log::routine(&app, Some(&who_is(&me)), &changed, Some(&before), false).await;
                crate::routine_triggers::note(&app, &changed.id, NOTE, crate::now_ms()).await;
                paused.push(changed.id);
            }
            // One that cannot be switched off now stays on; the others are still paused.
            Err(e) => tracing::warn!(routine = before.id, "cannot pause a routine: {e:?}"),
        }
    }
    Ok(Json(paused))
}

/// Switches on the routines named, those of the person's that are off, or with none named all that "Pause all"
/// switched off and are still off; gives the ids it switched on. One that cannot run any more (its last day is gone)
/// stays off.
async fn resume(State(app): State<Arc<App>>, Extension(me): Extension<Person>, b: Body<Vec<String>>) -> Result<Json<Vec<String>>, Failure> {
    let mut ids = body(b)?;
    if ids.is_empty() {
        ids = held(&app, &me.id).await?;
    }
    let mut resumed = vec![];
    for id in ids.iter().take(1000) {
        let Some((owner, routine)) = crate::routines::get(&app, id).await? else { continue };
        if owner != me.id || routine.enabled {
            continue;
        }
        let before = routine.clone();
        let change = protocol::EditRoutine { enabled: Some(true), ..Default::default() };
        match crate::routines::edit(&app, &me.id, routine, &change).await {
            Ok(changed) => {
                crate::access_log::routine(&app, Some(&who_is(&me)), &changed, Some(&before), false).await;
                resumed.push(changed.id);
            }
            Err(e) => tracing::info!(routine = id, "a paused routine stays off: {e:?}"),
        }
    }
    Ok(Json(resumed))
}
