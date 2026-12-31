//! Events a script on this machine gives a routine: through `POST /api/routines/{routine}/events`, or from the files
//! the `trigger` command wrote while the server did not answer (`trigger_spool`). Both go the same way.
//!
//! An event is taken by writing its key (`routine_events`) and its words (`routine_queue`) in one step; the run is
//! started from the line, and the item leaves the line in the step that records the run. So an event that was taken is
//! not lost and does not run twice, wherever the server stops. One that is refused leaves no key: its sender may try
//! again. A script's words are data that someone else may have written, so its runs are held as a webhook's are
//! (`routine_outside`).

use crate::App;
use crate::api::{Body, Failure, bad, body};
use crate::trigger_spool::{self, Spooled};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, EventOutcome, Person, Routine, RoutineEvent, RoutineEventTaken, RoutineInput};
use std::sync::Arc;

/// The prefix of these keys in `routine_events`, where they are forgotten with the other triggers'.
pub(crate) const PREFIX: &str = "local:";

fn full() -> Text {
    Text::with(Key::RoutineQueueFull, [("max", crate::routine_queue::QUEUE_MAX.to_string())])
}

/// Takes the event, and starts its run when nothing is before it.
pub(crate) async fn take(app: &App, routine: &Routine, event: &RoutineEvent) -> Result<RoutineEventTaken, Failure> {
    crate::hook_calls::ready(app, routine).await?;
    if matches!(app.hub.bot(&routine.bot).await?, Some((_, b)) if b.paused == Some(true)) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::BotPaused.into()));
    }
    let key = format!("{PREFIX}{}", trigger_spool::digest(&event.key));
    let given = crate::routines::given_cut(&event.payload);
    let starting = crate::routine_queue::STARTING.lock().await;
    let item = match crate::routine_queue::push_once(app, &routine.id, &key, &given).await? {
        crate::routine_queue::Pushed::Waits(item) => item,
        crate::routine_queue::Pushed::Before => return Ok(RoutineEventTaken { outcome: EventOutcome::Duplicate, run: None }),
        crate::routine_queue::Pushed::Full => return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Busy, full())),
    };
    // A server about to stop starts nothing more; the next start does.
    let run = if *app.draining.borrow() { None } else { crate::routine_queue::next(app, &starting, &routine.id).await };
    drop(starting);
    // What waited before it goes first.
    let run = run.filter(|(started, _)| *started == item).map(|(_, run)| run);
    app.routines_changed.notify_one();
    Ok(RoutineEventTaken { outcome: if run.is_some() { EventOutcome::Started } else { EventOutcome::Queued }, run })
}

/// Takes an event that also gives the routine's inputs other values. Such a run cannot wait in line, which keeps words
/// only, so while the routine is busy it is refused and its key is free again.
pub(crate) async fn take_with(app: &App, owner: &str, routine: &Routine, event: &RoutineEvent, inputs: &[RoutineInput]) -> Result<RoutineEventTaken, Failure> {
    crate::hook_calls::ready(app, routine).await?;
    let key = format!("{PREFIX}{}", trigger_spool::digest(&event.key));
    if !crate::routine_triggers::claim(app, &routine.id, &key).await? {
        return Ok(RoutineEventTaken { outcome: EventOutcome::Duplicate, run: None });
    }
    match crate::routine_start::run_with_inputs(app, owner, routine, inputs, &event.payload).await {
        Ok(run) => Ok(RoutineEventTaken { outcome: EventOutcome::Started, run: Some(run.id) }),
        Err(e) => {
            crate::routine_triggers::forget(app, &routine.id, &key).await;
            Err(e.into())
        }
    }
}

async fn event(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<RoutineEvent>,
) -> Result<Json<RoutineEventTaken>, Failure> {
    let event = body(b)?;
    let routine = crate::api::own_routine(&app, &me, &id).await?;
    trigger_spool::check(&event).map_err(|why| bad(Text::with(Key::RoutineEventBad, [("why", why)])))?;
    // On its own task: a script that gives up waiting does not leave the event half taken.
    let taken = tokio::spawn(async move { take(&app, &routine, &event).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(taken))
}

/// Gives the routines the events that were written down for them, the oldest first. Called with the schedule's beat.
pub(crate) async fn drain(app: &App) {
    let data = app.config.data_dir.clone();
    let found = tokio::task::spawn_blocking(move || trigger_spool::read(&data)).await.unwrap_or_default();
    // A routine whose line is full takes no later event before the one that did not fit.
    let mut full = std::collections::HashSet::new();
    for (path, spooled) in found {
        if full.contains(&spooled.routine) {
            continue;
        }
        let why = match one(app, &spooled).await {
            Ok(None) => {
                if let Err(e) = std::fs::remove_file(&path) {
                    // Read again on the next beat, where its key is known.
                    tracing::error!(file = %path.display(), "cannot remove an event that was taken: {e}");
                }
                continue;
            }
            Ok(Some(why)) => why,
            Err(Failure(StatusCode::TOO_MANY_REQUESTS, ..)) => {
                full.insert(spooled.routine);
                continue;
            }
            Err(e) => {
                tracing::error!(routine = spooled.routine, "an event that waited was not taken; it is tried again: {}", e.2.render(i18n::Locale::En));
                continue;
            }
        };
        tracing::warn!(routine = spooled.routine, "an event that came while the server did not run was set aside: {why}");
        if let Err(e) = trigger_spool::refuse(&app.config.data_dir, &path, spooled, &why) {
            tracing::error!(file = %path.display(), "cannot set an event aside: {e:#}");
        }
    }
}

/// Takes an event that was written down; why no routine ever will, when none does.
async fn one(app: &App, spooled: &Spooled) -> Result<Option<String>, Failure> {
    if let Err(why) = trigger_spool::check(&spooled.event) {
        return Ok(Some(why));
    }
    let Some((owner, routine)) = crate::routines::get(app, &spooled.routine).await? else { return Ok(Some("no such routine".into())) };
    if !crate::hook_calls::owner_here(app, &owner).await? {
        return Ok(Some("the routine's owner is gone".into()));
    }
    match take(app, &routine, &spooled.event).await {
        Ok(_) => Ok(None),
        // The routine is off, or its bot paused or archived: its history says so too, where the person looks.
        Err(Failure(StatusCode::CONFLICT, _, why)) => {
            let why = why.render(i18n::Locale::En);
            crate::routine_scheduler::record_skip(app, &routine.id, crate::now_ms(), &format!("A script's event came while the server did not run. {why}")).await?;
            crate::routine_scheduler::announce(app, &routine.id).await;
            Ok(Some(why))
        }
        Err(e) => Err(e),
    }
}

pub fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/routines/{routine}/events", axum::routing::post(event))
}
