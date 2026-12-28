//! A run whose bot step failed for a reason that passes on its own is taken up again once, by itself: a provider that
//! was overloaded or out of reach, or an agent that did not get ready, a few minutes later, an account at its limit
//! once the limit resets. A bot whose sign-in was refused does not get better by trying, so its routine's times are
//! skipped for a while and the person is told once.

use crate::App;
use engine::trouble::{Kind, Trouble};
use i18n::{Key, Text};

/// How long after an overloaded provider or a lost connection the run is tried again.
const AGAIN_AFTER: i64 = 5 * 60_000;
/// The longest wait for a limit to reset; a limit further off leaves the run to the routine's next time.
const LIMIT_WAIT_MAX: i64 = 12 * 3_600_000;
/// How long a routine's times are skipped after its bot's sign-in was refused, before one tries again.
const SIGNIN_REST: i64 = 6 * 3_600_000;
const SIGNIN_KEY: &str = "problem:signin";

/// The engine failures of runs' turns, by run, until the run's failure is handled: only these are tried again, not a
/// failure the bot reported in its own words (a site that refused it is not a provider that was busy).
static ENGINE_FAILED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Trouble>>> = std::sync::LazyLock::new(Default::default);

/// Notes that the turn of `run` failed in its engine with `why`. A turn that called a tool may have done part of its
/// work, which running it again could do twice, so it is not tried again; a refused sign-in is noted either way.
pub(crate) fn engine_failed(run: &str, why: &str, acted: bool) {
    // An agent too slow to start is to a run what a busy provider is. Only here: a person at the chat would rather
    // read it than have their words sent again for a day.
    let trouble = if engine::agents::not_ready(why) { Trouble::of(Kind::Overloaded) } else { engine::trouble::classify(why) };
    if acted && trouble.kind != Kind::Auth {
        return;
    }
    ENGINE_FAILED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(run.to_owned(), trouble);
}

/// The note, with the run's id after it, on a run that failed on a usage limit, a refused sign-in or the provider
/// busy or out of reach.
pub(crate) const PASSING_PREFIX: &str = "passing:";

/// After a run ended failed: sets when it is tried again, or notes a refused sign-in, when its engine failed.
pub(crate) async fn after_failure(app: &App, owner: &str, routine: &str, bot: &str, run: &str) {
    let Some(trouble) = ENGINE_FAILED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(run) else { return };
    let now = crate::now_ms();
    // A failure that passes by itself, or that the person mends outside the routine, says nothing of its instructions:
    // it does not space the routine's times out (`routine_backoff`).
    if matches!(trouble.kind, Kind::Limit | Kind::Auth | Kind::Overloaded | Kind::Network) {
        crate::routine_triggers::note(app, routine, &format!("{PASSING_PREFIX}{run}"), now).await;
    }
    let at = match trouble.kind {
        Kind::Overloaded | Kind::Network => Some(now + AGAIN_AFTER),
        Kind::Limit => {
            let rested = match app.hub.bot(bot).await.ok().flatten() {
                Some((_, b)) => {
                    let engine = b.engine.as_deref().unwrap_or("claude");
                    let model = crate::routine_model::of_run(app, run, engine).await.or_else(|| b.model.clone());
                    crate::turn_trouble::all_rest_until(&app.runners.resting, engine, &b, model.as_deref(), now)
                }
                None => None,
            };
            Some(rested.unwrap_or_else(|| crate::turn_trouble::rest_until(now, trouble.resets_at))).filter(|at| *at - now <= LIMIT_WAIT_MAX)
        }
        Kind::Auth => {
            signin_lost(app, owner, routine, bot, now).await;
            None
        }
        _ => None,
    };
    let Some(at) = at else { return };
    // Not past the routine's next time, which does the work anyway, and only once a run.
    let done = sqlx::query(
        "UPDATE routine_runs SET resume_at = ?, retried = 1 WHERE id = ? AND status = 'failed' AND retried = 0
         AND NOT EXISTS (SELECT 1 FROM routines o WHERE o.id = routine_runs.routine AND o.enabled = 1 AND o.next_run_at IS NOT NULL AND o.next_run_at <= ?)",
    )
    .bind(at)
    .bind(run)
    .bind(at)
    .execute(&mut *app.hub.writer().await)
    .await;
    if let Err(e) = done {
        tracing::error!(run, "cannot set when a failed run is tried again: {e:#}");
    }
}

/// Takes up the failed runs whose time to try again came; the next such time.
pub async fn due(app: &App, now: i64) -> Option<i64> {
    let ready: Vec<(String, String)> = sqlx::query_as("SELECT id, routine FROM routine_runs WHERE status = 'failed' AND resume_at IS NOT NULL AND resume_at <= ?")
        .bind(now)
        .fetch_all(&app.hub.read)
        .await
        .unwrap_or_default();
    for (run, routine) in ready {
        let position: Option<i64> = sqlx::query_scalar("UPDATE routine_runs SET resume_at = NULL WHERE id = ? RETURNING position")
            .bind(&run)
            .fetch_optional(&mut *app.hub.writer().await)
            .await
            .unwrap_or_else(|e| {
                tracing::error!(run, "cannot take up a failed run again: {e:#}");
                None
            });
        let Some(position) = position else { continue };
        match crate::routines::get(app, &routine).await {
            // A run after it, a paused bot or a routine turned off leaves it as it failed.
            Ok(Some((owner, r))) if r.enabled => {
                // A failed step after the run's own prompt is taken up where it failed; the prompt itself is a run to
                // start again, with what the failed one was started with, and that one is not tried a third time.
                let again = if position >= 1 { crate::routines::retry(app, &r, &run).await.map(|_| ()).map_err(|e| format!("{e:?}")) } else { crate::routines::run_again(app, &owner, &r, &run).await.map_err(|e| format!("{e:#}")) };
                if let Err(e) = again {
                    tracing::info!(run, "a failed run was not tried again: {e}");
                }
            }
            Ok(_) => {}
            Err(e) => tracing::error!(run, "cannot read the routine of a failed run: {e:#}"),
        }
        crate::routines::announce(app, &routine).await;
    }
    sqlx::query_scalar("SELECT MIN(resume_at) FROM routine_runs WHERE status = 'failed' AND resume_at IS NOT NULL").fetch_one(&app.hub.read).await.ok().flatten()
}

/// Why the routine's time is skipped: its bot's sign-in was refused a short while ago.
pub async fn signin_skip(app: &App, routine: &str, now: i64) -> Option<String> {
    signed_out_since(app, routine, now).await?;
    Some("Its bot's sign-in was refused at a run a short while ago; it tries again in a few hours, or at once after a run by hand goes well.".to_owned())
}

/// When the routine's bot's sign-in was refused, while its runs still wait for it.
pub async fn signed_out_since(app: &App, routine: &str, now: i64) -> Option<i64> {
    let at = crate::routine_triggers::noted(app, routine, SIGNIN_KEY).await?;
    (now - at < SIGNIN_REST).then_some(at)
}

/// A run that went well shows the sign-in works again.
pub(crate) async fn went_well(app: &App, routine: &str) {
    if crate::routine_triggers::noted(app, routine, SIGNIN_KEY).await.is_some() {
        crate::routine_triggers::forget(app, routine, SIGNIN_KEY).await;
    }
}

async fn signin_lost(app: &App, owner: &str, routine: &str, bot: &str, now: i64) {
    let told = crate::routine_triggers::noted(app, routine, SIGNIN_KEY).await.is_some();
    crate::routine_triggers::note(app, routine, SIGNIN_KEY, now).await;
    if told {
        return;
    }
    let said = async {
        let (_, r) = crate::routines::get(app, routine).await?.ok_or_else(|| anyhow::anyhow!("the routine is gone"))?;
        let (_, b) = app.hub.bot(bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        let chat = crate::run_place::chat_for_run(app, owner, &r).await?;
        // What follows the person's work is no routine to them, so these words name none.
        let text = if r.follows_work { Text::from(Key::WorkFinderSigninLost) } else { Text::with(Key::RoutineSigninLost, [("routine", r.name.clone())]) };
        let text = text.render(app.locale_of(owner));
        app.hub.add_bot_message(&chat, &b, &text).await?;
        crate::push::routine_signed_out(app, &chat, &r).await;
        anyhow::Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(routine, "cannot tell that a routine's bot lost its sign-in: {e:#}");
    }
}
