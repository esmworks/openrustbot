//! Routines: editing, running and trying them, their feeds, webhooks, runs and health, and today's ideas.

use super::*;

pub(crate) async fn own_routine(app: &App, me: &Person, id: &str) -> Result<protocol::Routine, Failure> {
    match crate::routines::get(app, id).await? {
        Some((owner, r)) if owner == me.id => Ok(r),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into())),
    }
}

pub(super) async fn list_routines(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::Routine>>, Failure> {
    Ok(Json(crate::routines::list(&app, &me.id).await?))
}

pub(super) async fn new_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::NewRoutine>,
) -> Result<Json<protocol::Routine>, Failure> {
    let new = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let made = crate::routines::create(&app, &me.id, &bot, &new).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &made, None, false).await;
    Ok(Json(made))
}

pub(super) async fn edit_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditRoutine>,
) -> Result<Json<protocol::Routine>, Failure> {
    let change = body(b)?;
    let routine = own_routine(&app, &me, &id).await?;
    let before = routine.clone();
    let changed = crate::routines::edit(&app, &me.id, routine, &change).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &changed, Some(&before), false).await;
    // The person's edit is saved already; what its cases say of it is shown with the bot.
    if changed.prompt != before.prompt
        && let Some((_, bot)) = app.hub.bot(&changed.bot).await?
    {
        let target = protocol::CaseTarget { kind: protocol::CaseKind::Routine, of: Some(changed.id.clone()) };
        crate::behaviour_cases::proposals::in_background(&app, &me.id, &bot, target, None).await;
    }
    Ok(Json(changed))
}

pub(super) async fn delete_routine(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    crate::routines::delete(&app, &me.id, &id).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &routine, None, true).await;
    Ok(StatusCode::NO_CONTENT)
}

/// A copy of the routine, off, to change into a new one.
pub(super) async fn copy_routine(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    let copy = crate::routine_copy::copy(&app, &me.id, &routine, None).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &copy, None, false).await;
    Ok(Json(copy))
}

/// The body is optional: an empty one runs with the routine's own values.
pub(super) async fn run_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<protocol::RoutineRun>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    let ask: protocol::RunRoutine = if body.iter().all(u8::is_ascii_whitespace) {
        Default::default()
    } else if body.trim_ascii_start().first() == Some(&b'{') {
        serde_json::from_slice(&body).map_err(|e| bad(Text::with(Key::RoutineRunBody, [("why", e.to_string())])))?
    } else {
        // Plain words are what the run is given, as a script that has text at hand sends it.
        protocol::RunRoutine { given: Some(String::from_utf8_lossy(&body).into_owned()), ..Default::default() }
    };
    Ok(Json(crate::routines::run_now(&app, &me.id, &routine, &ask.inputs, ask.given.as_deref()).await?))
}

pub(super) async fn routine_versions(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineVersions>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineVersions { versions: crate::routines::versions(&app, &id).await? }))
}

pub(super) async fn routine_trials(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineTrials>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineTrials { trials: crate::routine_trials::trials(&app, &id).await? }))
}

/// Starts a rehearsal of the routine, or advice on it; the answer comes in the trial's chat and its row.
pub(super) async fn start_routine_trial(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(body): Json<protocol::StartTrial>,
) -> Result<Json<protocol::RoutineTrial>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routine_trials::start_trial(&app, &me.id, &routine, &body).await?))
}

/// The answer to the routine's run that waits at a wait or approval step.
pub(super) async fn answer_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(body): Json<protocol::AnswerRun>,
) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    match body.change.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(change) => crate::routines::ask_change(&app, &routine, change).await?,
        None => crate::routines::answer(&app, &routine, body.yes).await?,
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    Ok(Json(crate::routine_feed::get(&app, &me.id).await?))
}

pub(super) async fn new_routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    Ok(Json(crate::routine_feed::renew(&app, &me.id).await?))
}

pub(super) async fn drop_routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    crate::routine_feed::drop(&app, &me.id).await?;
    Ok(Json(protocol::RoutineFeed::default()))
}

pub(super) async fn routine_feed_file(State(app): State<AppState>, Path(file): Path<String>) -> Result<axum::response::Response, Failure> {
    let gone = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into());
    let token = file.strip_suffix(".ics").ok_or_else(gone)?;
    let person = crate::routine_feed::person_of(&app, token).await?.ok_or_else(gone)?;
    let name = Text::from(Key::RoutineFeedName).render(app.locale_of(&person));
    let body = crate::routine_feed::calendar(&app, &person, crate::now_ms(), &name).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (axum::http::header::CACHE_CONTROL, "no-store")], body).into_response())
}

pub(super) async fn new_routine_webhook(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::set_webhook(&app, &me.id, routine).await?))
}

pub(super) async fn drop_routine_webhook(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::clear_webhook(&app, &me.id, routine).await?))
}

/// A run started from outside: the token is checked before the body is read, and the body (plain words, at most
/// [`crate::routines::GIVEN_MAX`] characters) goes to the run as data.
/// The deliveries of routine webhooks seen lately, so one a sender sends again runs once.
pub(super) static HOOK_DELIVERIES: std::sync::LazyLock<crate::hook_signature::Seen> = std::sync::LazyLock::new(Default::default);

pub(super) async fn routine_hook(
    State(app): State<AppState>,
    Path((id, token)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
    body: axum::body::Body,
) -> Result<axum::response::Response, Failure> {
    let gone = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into());
    let Some((owner, routine)) = crate::routines::get(&app, &id).await? else { return Err(gone()) };
    let Some(kept) = routine.webhook.as_deref() else { return Err(gone()) };
    if !same(kept.as_bytes(), token.as_bytes()) {
        return Err(gone());
    }
    if !crate::hook_calls::owner_here(&app, &owner).await? {
        return Err(gone());
    }
    crate::hook_calls::ready(&app, &routine).await?;
    let bytes = crate::hook_calls::body(body).await?;
    let proof = match routine.settings.hook_secret.as_deref() {
        Some(secret) => match crate::hook_signature::holds(secret, &headers, &bytes, crate::now_ms() / 1000) {
            Some(proof) => Some(proof),
            None => return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::HookSignature.into())),
        },
        None => None,
    };
    if crate::hook_calls::is_ping(&headers) {
        return Ok(crate::hook_calls::pong());
    }
    // A delivery sent again (the sender did not hear the first answer) is answered as taken, and not run twice; one
    // that was not taken is forgotten again below, so the sender's next try of it runs.
    // A signed call is told apart by what its sender signed, which someone sending it again cannot change.
    let delivery = crate::hook_signature::delivery_of(proof.as_ref(), &headers, &bytes);
    if let Some(delivery) = &delivery
        && !HOOK_DELIVERIES.first(&routine.id, delivery, crate::now_ms())
    {
        return Ok(crate::hook_calls::repeated());
    }
    let taken = crate::hook_calls::take(&app, &owner, &routine, routine.settings.hook_filter.as_deref(), &headers, &bytes).await;
    if taken.is_err() && let Some(delivery) = &delivery {
        HOOK_DELIVERIES.forget(&routine.id, delivery);
    }
    Ok(taken?.into_response())
}

pub(super) async fn retry_routine_run(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((id, run)): Path<(String, String)>,
) -> Result<Json<protocol::RoutineRun>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    match crate::routines::retry(&app, &routine, &run).await {
        Ok(run) => Ok(Json(run)),
        Err(crate::notes::Error::Refused(why)) => Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, why)),
        Err(e) => Err(e.into()),
    }
}

pub(super) async fn routine_runs(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineRuns>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineRuns { runs: crate::routines::runs(&app, &id, 50).await? }))
}

pub(super) async fn routine_health(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineHealth>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::health(&app, &id).await?))
}

/// Hides or mends one of a routine's findings; the routine's health after it.
pub(super) async fn act_on_finding(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(action): Json<protocol::FindingAction>,
) -> Result<Json<protocol::RoutineHealth>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    crate::routine_health::act(&app, &me.id, routine, &action).await?;
    Ok(Json(crate::routines::health(&app, &id).await?))
}

/// The person's routines whose runs need a look.
pub(super) async fn routines_health(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutinesHealth>, Failure> {
    Ok(Json(crate::routine_health::of_owner(&app, &me.id).await?))
}

/// `GET /api/today?since=<unix ms>`: the person's day from the time the app gives, its own midnight. Without one,
/// the last day.
pub(super) async fn today(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(query): axum::extract::Query<TodayQuery>,
) -> Result<Json<protocol::Today>, Failure> {
    let since = query.since.unwrap_or_else(|| crate::now_ms() - 24 * 3600 * 1000);
    let zone = match query.tz {
        Some(zone) => {
            // The day can be read when nothing can be written (a full disk).
            if let Err(e) = crate::person_hours::heard(&app, &caller.person.id, &zone).await {
                tracing::warn!("cannot keep the time zone a person is in: {e:#}");
            }
            Some(zone)
        }
        // An app nobody is at does not say where the person is.
        None => crate::person_hours::known(&app, &caller.person.id).await?,
    };
    let mut day = crate::today::of(&app, &caller.person.id, since, zone.as_deref()).await?;
    day.second = crate::second_yes::waiting_for(&app, &caller.person.id, caller.role).await?;
    if is_admin(&caller) {
        day.arrivals = crate::today_ideas::arrivals(&app, &caller.person.id, crate::now_ms()).await?;
    }
    Ok(Json(day))
}

pub(super) async fn close_alert(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(close): Json<protocol::CloseAlert>,
) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    if crate::routine_alerts::close(&app, &routine.id, &close.key, close.unwanted).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchNote.into()))
    }
}

pub(super) async fn put_off_alert(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(off): Json<protocol::PutOffAlert>,
) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    if crate::routine_alerts::put_off(&app, &me.id, &routine.id, &off.key).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchNote.into()))
    }
}

pub(super) async fn decline_routine_idea(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Json(no): Json<protocol::DeclineRoutineIdea>,
) -> Result<StatusCode, Failure> {
    crate::today_ideas::decline(&app, &caller.person.id, &no.bot, &no.text).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
pub(super) struct TodayQuery {
    #[serde(default)]
    since: Option<i64>,
    /// The person's time zone, so the rhythm of what they send by hand is read on their clock.
    #[serde(default)]
    tz: Option<String>,
}
