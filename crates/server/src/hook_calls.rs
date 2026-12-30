//! What a call from outside does with a routine, whichever address it came to: the routine's own or one of its bot's
//! (`bot_webhooks`). Each address checks its caller; from there on both go the same way, so no address reaches a run
//! past what holds the others.

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use i18n::{Key, Text};
use protocol::{ErrorCode, Routine, RoutineRun};

use crate::App;
use crate::api::Failure;
use crate::notes::Error;

/// What became of a call that was let in.
pub(crate) enum Taken {
    /// A run of its own, or a post in the routine's chat.
    Run(Box<RoutineRun>),
    /// A run that waited for it goes on.
    On(String),
    /// It waits in the routine's line, or repeats an alert.
    Queued,
    /// The filter turned it away.
    Filtered,
}

impl Taken {
    pub(crate) fn run(&self) -> Option<&str> {
        match self {
            Taken::Run(r) => Some(&r.id),
            Taken::On(id) => Some(id),
            Taken::Queued | Taken::Filtered => None,
        }
    }
}

impl IntoResponse for Taken {
    fn into_response(self) -> Response {
        match self {
            Taken::Run(run) => (StatusCode::ACCEPTED, Json(run)).into_response(),
            Taken::On(run) => (StatusCode::ACCEPTED, Json(serde_json::json!({ "run": run }))).into_response(),
            Taken::Queued => (StatusCode::ACCEPTED, Json(serde_json::json!({ "queued": true }))).into_response(),
            // Answered as taken, so its sender does not send it again.
            Taken::Filtered => (StatusCode::OK, Json(serde_json::json!({ "filtered": true }))).into_response(),
        }
    }
}

/// Whether `owner` is still on the server: a removed person's addresses are gone with them.
pub(crate) async fn owner_here(app: &App, owner: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM people WHERE id = ? AND removed_at IS NULL)").bind(owner).fetch_one(&app.hub.read).await?)
}

/// From outside a routine runs only when it would run at its time: switched on, and of a bot not archived.
pub(crate) async fn ready(app: &App, routine: &Routine) -> Result<(), Failure> {
    let off = |why: Key| Failure(StatusCode::CONFLICT, ErrorCode::Conflict, why.into());
    if !routine.enabled {
        return Err(off(Key::RoutineOff));
    }
    if matches!(app.hub.bot(&routine.bot).await?, Some((_, b)) if b.archived == Some(true)) {
        return Err(off(Key::BotArchived));
    }
    Ok(())
}

/// The call's body, up to what a run is given (in the most bytes its characters may take).
pub(crate) async fn body(body: axum::body::Body) -> Result<axum::body::Bytes, Failure> {
    let max = crate::routines::GIVEN_MAX;
    axum::body::to_bytes(body, max * 4)
        .await
        .map_err(|_| Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::HookTooLong, [("max", max.to_string())])))
}

/// GitHub's first call to a new address, which only checks it is there and starts nothing.
pub(crate) fn is_ping(headers: &HeaderMap) -> bool {
    headers.get("x-github-event").is_some_and(|e| e == "ping")
}

pub(crate) fn pong() -> Response {
    (StatusCode::OK, Json(serde_json::json!({ "pong": true }))).into_response()
}

pub(crate) fn repeated() -> Response {
    (StatusCode::OK, Json(serde_json::json!({ "repeated": true }))).into_response()
}

/// Whether `filter` lets the call through; without one every call.
pub(crate) fn passes(filter: Option<&str>, headers: &HeaderMap, bytes: &[u8]) -> bool {
    passes_as(filter, crate::hook_signature::event_header(headers).as_deref(), bytes)
}

/// [`passes`], with the kind of event the sender's header names given by itself.
pub(crate) fn passes_as(filter: Option<&str>, event: Option<&str>, bytes: &[u8]) -> bool {
    filter.is_none_or(|f| crate::routine_filter::passes(f, |field| crate::hook_signature::call_values(bytes, event, field)))
}

/// Gives a call that its address let in to the routine: to a run that waits for one, whose step has a filter of its
/// own, else past `filter` to a new run, which waits in line when one goes.
pub(crate) async fn take(app: &App, owner: &str, routine: &Routine, filter: Option<&str>, headers: &HeaderMap, bytes: &[u8]) -> Result<Taken, Failure> {
    let given = crate::routines::given_cut(&String::from_utf8_lossy(bytes));
    let event = crate::hook_signature::event_header(headers);
    if let Some(run) = crate::routine_wait_events::take_hook(app, &routine.id, bytes, event.as_deref(), &given).await {
        return Ok(Taken::On(run));
    }
    if !passes(filter, headers, bytes) {
        return Ok(Taken::Filtered);
    }
    if routine.settings.hook_post {
        return Ok(Taken::Run(Box::new(crate::routine_hook_post::post(app, routine, &given).await?)));
    }
    match crate::routines::run_from_hook(app, owner, routine, given).await {
        Ok(Some(run)) => Ok(Taken::Run(Box::new(run))),
        Ok(None) => Ok(Taken::Queued),
        Err(Error::Refused(why)) => Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Busy, why)),
        Err(e) => Err(e.into()),
    }
}
