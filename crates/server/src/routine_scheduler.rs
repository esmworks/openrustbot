//! The scheduler: it wakes when a routine is due, looks with no AI at what a time needs (a watched page, the bot's
//! limits, the routine's own checks) and starts the run, or records why the time was skipped or looked at again.

use crate::App;
use crate::hub::write_event;
use crate::schedule;
use crate::{new_id, now_ms};
use protocol::{Missed, Routine, RoutineInput, ServerMsg};
use sqlx::Row;
use std::sync::Arc;
use std::time::Duration;
use crate::routine_start::{Start, Started, run_at_startup, start};
use crate::routine_waits::{end_held, resume_waiting};
use crate::routines::{COLUMNS, LATE_GRACE, RUNNABLE, SERVER_STOPPED, ended, fill, from_row, get, missed_since, next_within};

/// Runs kept in a routine's history.
const RUNS_KEPT: i64 = 200;
/// How much of a watched page a run is given.
const WATCHED_SHOWN: usize = 4000;
/// How long the scheduler waits for a watched page.
const WATCH_READ: Duration = Duration::from_secs(20);

/// Why a run at its time does not go, when its bot cannot answer before a limit resets: none when it can.
async fn at_limit(app: &App, chat: &str) -> Option<String> {
    let row = app.hub.chat(chat).await.ok().flatten()?;
    crate::plan_gate::held_until(app, &row, now_ms())
        .await
        .map(|_| "Every AI account of its bot was at its limit or near it, and the routine skips such times.".to_owned())
}

/// How often in minutes a routine held back by the page it checks first may look again, and for how long after its
/// time: a page that is late by a little still lets that time run, and a look every few seconds would load the site.
pub(crate) const CHECK_AGAIN: (u32, u32) = (5, 180);
const CHECK_AGAIN_FOR: i64 = 12 * 3_600_000;

/// How long after a run that could not start it is tried again.
const START_AGAIN: i64 = 60_000;

/// When to try again a run due at `first` that could not start at `now`: while that time is still on (as late as a
/// run may start) and before the next time; none after.
fn start_again(first: i64, now: i64, regular: Option<i64>) -> Option<i64> {
    let at = now + START_AGAIN;
    (at <= first + LATE_GRACE && regular.is_none_or(|r| at < r)).then_some(at)
}

/// The next look of a routine whose page held back the time it was due at `first`, at `now`: none once the hour is
/// over or the next time comes first.
fn look_again(minutes: Option<u32>, first: i64, now: i64, regular: Option<i64>) -> Option<i64> {
    let again = now + i64::from(minutes?) * 60_000;
    (again <= first + CHECK_AGAIN_FOR && regular.is_none_or(|r| again < r)).then_some(again)
}

/// Why a run at its time `slot` does not go, by what it checks first with no AI: none when it goes. The numbers its
/// checks read are added to the run's inputs.
async fn checked_before(app: &App, owner: &str, routine: &Routine, slot: i64, inputs: &mut Vec<RoutineInput>) -> Option<String> {
    let s = &routine.settings;
    if let Some(url) = s.check_url.as_deref() {
        match crate::fetch::read(app, owner, url).await {
            Err(why) => return Some(format!("The page checked first could not be read: {why}")),
            Ok(text) => {
                if let Some(words) = s.check_holds.as_deref().filter(|w| !crate::routine_filter::page_holds(&text, w)) {
                    return Some(format!("The page checked first does not hold {words:?}."));
                }
            }
        }
    }
    if let Some(t) = &s.check_table
        && let Some(why) = crate::routine_triggers::table_holds_back(app, owner, t).await
    {
        return Some(why);
    }
    if let Some(why) = crate::routine_checks::holds_back(app, owner, routine, s).await {
        return Some(why);
    }
    match crate::routine_conditions::holds_back(app, owner, routine, slot).await {
        Ok(found) => {
            for f in found {
                match inputs.iter_mut().find(|i| i.name == f.name) {
                    Some(i) => i.value = f.value,
                    None => inputs.push(f),
                }
            }
            None
        }
        Err(why) => Some(why),
    }
}

/// Writes the routine's note for a time its checks held back, with no AI, where its runs write.
async fn say_otherwise(app: &App, owner: &str, routine: &Routine) {
    let Some(note) = routine.settings.otherwise.as_deref() else { return };
    let said = async {
        let chat = crate::run_place::chat_for_run(app, owner, routine).await?;
        let (_, bot) = app.hub.bot(&routine.bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        app.hub.add_bot_message(&chat, &bot, &fill(note, &routine.settings.inputs)).await?;
        anyhow::Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(routine = routine.id, "cannot write a routine's note for a time held back: {e:#}");
    }
}

/// What a look at the routine's watched page found.
enum Watched {
    /// It changed since the last look: what was taken out and added, when the last look was kept, and what it reads
    /// now.
    Changed(Option<String>, String),
    Same,
    /// The first look: later ones are compared with it.
    First,
    Unread(String),
}

/// Reads the watched pages of the routines due now, all at once and each for so long at most, so a slow page holds
/// up neither the other routines nor the runs that wait. Gives what each read, by routine.
async fn read_watched(app: &App, now: i64, due: &[(String, Routine)]) -> std::collections::HashMap<String, Result<String, String>> {
    let reads = due
        .iter()
        .filter(|(_, r)| r.next_run_at.is_none_or(|slot| now - slot <= LATE_GRACE || r.settings.missed == Missed::Run))
        .filter(|(_, r)| r.settings.watch_url.is_some() || r.settings.watch_tool.is_some())
        .map(|(owner, r)| async move {
            // A paused or archived bot's time is skipped before what it watches is looked at; its page and its
            // connection are not called for nothing.
            let idle = app.hub.bot(&r.bot).await.ok().flatten().is_some_and(|(_, b)| b.paused == Some(true) || b.archived == Some(true));
            if idle {
                return (r.id.clone(), Err(String::new()));
            }
            let read = match (&r.settings.watch_url, &r.settings.watch_tool) {
                (Some(url), _) => tokio::time::timeout(WATCH_READ, crate::fetch::read(app, owner, url)).await,
                (None, Some(w)) => tokio::time::timeout(WATCH_READ, crate::routine_checks::read_tool(app, owner, r, w)).await,
                (None, None) => Ok(Err(String::new())),
            };
            let read = read.unwrap_or_else(|_| Err(format!("It did not answer within {} seconds.", WATCH_READ.as_secs())));
            (r.id.clone(), read)
        });
    futures_util::future::join_all(reads).await.into_iter().collect()
}

/// What the watched page that was `read` says against the routine's last look, and the fingerprint to keep once a
/// run that is given the change starts. Only the first look is kept at once: there is no run to wait for.
async fn look_at_page(app: &App, routine: &str, read: Result<String, String>) -> anyhow::Result<(Watched, Option<(String, String)>)> {
    let text = match read {
        Ok(text) => text,
        Err(why) => return Ok((Watched::Unread(why), None)),
    };
    let hash = crate::fetch::fingerprint(&text);
    let (before, before_text): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT watch_hash, watch_text FROM routines WHERE id = ?").bind(routine).fetch_one(&app.hub.read).await?;
    if before.as_deref() == Some(hash.as_str()) {
        return Ok((Watched::Same, None));
    }
    if !before.as_deref().is_some_and(crate::fetch::read_alike) {
        keep_watch_hash(app, routine, &hash, &text).await?;
        return Ok((Watched::First, None));
    }
    let changes = crate::routine_page_diff::changes(before_text.as_deref(), &text);
    Ok((Watched::Changed(changes, text.chars().take(WATCHED_SHOWN).collect()), Some((hash, text))))
}

/// What a routine watches, in a word for the reason a time was skipped.
fn watched_word(routine: &Routine) -> &'static str {
    if routine.settings.watch_url.is_none() && routine.settings.watch_tool.is_some() { "connection" } else { "page" }
}

async fn keep_watch_hash(app: &App, routine: &str, hash: &str, text: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE routines SET watch_hash = ?, watch_text = ? WHERE id = ?")
        .bind(hash)
        .bind(crate::routine_page_diff::kept(text))
        .bind(routine)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

/// Tells the routine's owner it changed, so a page showing its runs reads them again.
pub(crate) async fn announce(app: &App, routine: &str) {
    let result: anyhow::Result<()> = async {
        let Some((owner, routine)) = get(app, routine).await? else { return Ok(()) };
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let event = write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine) }).await?;
        tx.commit().await?;
        drop(conn);
        app.hub.publish(event);
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::error!(routine, "cannot tell that a routine's run moved on: {e:#}");
    }
}

/// Runs a server left running when it stopped: they will not end now.
pub async fn close_leftover_runs(hub: &crate::hub::Hub) -> anyhow::Result<u64> {
    let now = now_ms();
    let mut conn = hub.writer().await;
    sqlx::query("UPDATE routine_step_runs SET status = 'failed', reason = 'The server stopped during the step.', ended_at = ? WHERE status = 'running'")
        .bind(now)
        .execute(&mut *conn)
        .await?;
    let done = sqlx::query(
        "UPDATE routine_runs SET status = 'failed', outcome = 'failed', reason = ?, ended_at = ?
         WHERE status = 'running'",
    )
    .bind(SERVER_STOPPED)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// The spending limit `routine`'s chat has reached, if one is.
async fn spending_limit(app: &App, routine: &Routine) -> Option<String> {
    let chat = app.hub.chat(&routine.chat).await.ok().flatten()?;
    match crate::usage::reached(app, &chat).await {
        Ok(why) => why.map(|w| w.render(i18n::Locale::En)),
        Err(e) => {
            tracing::error!(routine = routine.id, "cannot check the spending limits: {e:#}");
            None
        }
    }
}

/// Writes what the latest look at the page found on the skipped line of the time it was first due.
async fn record_look(app: &App, routine: &str, first: i64, reason: &str) -> anyhow::Result<()> {
    let now = now_ms();
    sqlx::query(
        "INSERT INTO routine_runs (id, routine, slot, started_at, ended_at, status, reason) VALUES (?, ?, ?, ?, ?, 'skipped', ?)
         ON CONFLICT (routine, slot) DO UPDATE SET reason = excluded.reason, ended_at = excluded.ended_at WHERE status = 'skipped'",
    )
    .bind(new_id())
    .bind(routine)
    .bind(first)
    .bind(now)
    .bind(now)
    .bind(reason)
    .execute(&mut *app.hub.writer().await)
    .await?;
    Ok(())
}

pub(crate) async fn record_skip(app: &App, routine: &str, slot: i64, reason: &str) -> anyhow::Result<()> {
    let now = now_ms();
    // The same reason as the routine's latest line, a skip too: that line counts this time as well.
    let folded = sqlx::query(
        "UPDATE routine_runs SET repeats = repeats + 1, ended_at = ? WHERE id =
         (SELECT id FROM routine_runs WHERE routine = ? ORDER BY started_at DESC, rowid DESC LIMIT 1) AND status = 'skipped' AND reason = ?",
    )
    .bind(now)
    .bind(routine)
    .bind(reason)
    .execute(&mut *app.hub.writer().await)
    .await?;
    if folded.rows_affected() > 0 {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO routine_runs (id, routine, slot, started_at, ended_at, status, reason) VALUES (?, ?, ?, ?, ?, 'skipped', ?)
         ON CONFLICT (routine, slot) DO NOTHING",
    )
    .bind(new_id())
    .bind(routine)
    .bind(slot)
    .bind(now)
    .bind(now)
    .bind(reason)
    .execute(&mut *app.hub.writer().await)
    .await?;
    Ok(())
}

/// Starts what is due at `now` and plans each routine's next run. Gives the earliest next run.
pub async fn tick(app: &App, now: i64) -> anyhow::Result<Option<i64>> {
    // With the time each was last changed, read with it: an edit after this read keeps what it set (see below).
    let due = sqlx::query(&format!("SELECT {COLUMNS}, updated_at FROM routines WHERE enabled = 1 AND next_run_at <= ? AND {RUNNABLE} ORDER BY next_run_at"))
        .bind(now)
        .fetch_all(&app.hub.read)
        .await?;
    let read_at: std::collections::HashMap<String, i64> = due.iter().map(|r| (r.get::<String, _>(0), r.get::<i64, _>("updated_at"))).collect();
    let due = due.iter().map(from_row).collect::<anyhow::Result<Vec<_>>>()?;
    let (mut watched_pages, quiet) = tokio::join!(read_watched(app, now, &due), crate::work_news::quiet_looks(app, now, &due));
    for (owner, mut routine) in due {
        let slot = routine.next_run_at.unwrap_or(now);
        // The time it was first due, while the page it checks first keeps holding it back; one older than the hour
        // belongs to a look that an edit left behind.
        // A routine deleted since the list was read is not run.
        let Some(checking) = sqlx::query_scalar::<_, Option<i64>>("SELECT checking_since FROM routines WHERE id = ?")
            .bind(&routine.id)
            .fetch_optional(&app.hub.read)
            .await?
        else {
            continue;
        };
        let read_at = read_at.get(&routine.id).copied().unwrap_or_default();
        let first = checking.filter(|f| *f <= slot && slot - f <= CHECK_AGAIN_FOR).unwrap_or(slot);
        let tz = schedule::time_zone(&routine.timezone).ok();
        let regular = tz.as_ref().and_then(|tz| next_within(&routine.schedule, tz, now.max(slot), Some(first), routine.settings.ends_on.as_deref()));
        let mut again = None;
        let mut by_check = false;
        let bot = app.hub.bot(&routine.bot).await?.map(|(_, b)| b);
        let outcome = if bot.as_ref().is_some_and(|b| b.archived == Some(true)) {
            record_skip(app, &routine.id, slot, "The bot is archived.").await.map(|_| false)
        } else if bot.as_ref().is_some_and(|b| b.paused == Some(true)) {
            record_skip(app, &routine.id, slot, "The bot is paused.").await.map(|_| false)
        } else if now - slot > LATE_GRACE && routine.settings.missed != Missed::Run {
            let why = match missed_since(&routine, slot, now) {
                0 => "The server was off or asleep at that time.".to_owned(),
                more => format!("The server was off or asleep at that time, and at {more} more of its times after it."),
            };
            record_skip(app, &routine.id, slot, &why).await.map(|_| false)
        } else if let Some(why) = crate::routine_retry::signin_skip(app, &routine.id, now).await {
            record_skip(app, &routine.id, slot, &why).await.map(|_| false)
        } else if let Some(why) = crate::routine_backoff::held(app, &routine.id, now).await {
            record_skip(app, &routine.id, slot, &why).await.map(|_| false)
        } else if let Some(why) = spending_limit(app, &routine).await {
            // A run would fail at once on the limit; skipping the slot says why without counting against the
            // routine as a failure.
            record_skip(app, &routine.id, slot, &format!("A spending limit was reached: {why}")).await.map(|_| false)
        } else {
            let mut with = Start::at(&routine, Some(slot));
            let watched = match watched_pages.remove(&routine.id) {
                None => None,
                Some(read) => Some(look_at_page(app, &routine.id, read).await.unwrap_or_else(|e| (Watched::Unread(format!("{e:#}")), None))),
            };
            // The change counts as seen only once a run that is told of it starts; a slot skipped tells it later.
            let seen = watched.as_ref().and_then(|(_, hash)| hash.clone());
            let held_back = match watched.map(|(w, _)| w) {
                Some(Watched::Changed(changes, text)) => {
                    with.outside = true;
                    let changes = changes.map(|c| format!("\n\n{c}\n")).unwrap_or_default();
                    with.given = Some(match (&routine.settings.watch_url, &routine.settings.watch_tool) {
                        (None, Some(w)) => format!("What {} of the connection {} gives changed since the last look.{changes}\nIt now gives:\n{text}", w.tool, w.connection),
                        (url, _) => format!("The page {} changed since the last look.{changes}\nIt now reads:\n{text}", url.as_deref().unwrap_or("")),
                    });
                    None
                }
                Some(Watched::Same) => Some(format!("The watched {} did not change.", watched_word(&routine))),
                Some(Watched::First) => Some(format!("The watched {} was read for the first time; later times compare with it.", watched_word(&routine))),
                Some(Watched::Unread(why)) => Some(format!("The watched {} could not be read: {why}", watched_word(&routine))),
                None => None,
            };
            let held_back = match held_back {
                Some(why) => Some(why),
                None if quiet.contains_key(&routine.id) => quiet.get(&routine.id).map(|why| (*why).to_owned()),
                None => match checked_before(app, &owner, &routine, first, &mut with.inputs).await {
                    None => None,
                    Some(why) => {
                        by_check = true;
                        again = look_again(routine.settings.check_again_minutes, first, now, regular);
                        match (again, tz.as_ref()) {
                            (Some(at), Some(tz)) => {
                                let clock = jiff::Timestamp::from_millisecond(at).map(|t| t.to_zoned_datetime(tz.clone()).strftime("%H:%M").to_string()).unwrap_or_default();
                                Some(format!("{why} It looks again at {clock}."))
                            }
                            _ => Some(why),
                        }
                    }
                },
            };
            let held_back = match held_back {
                None if routine.settings.skip_at_limit => at_limit(app, &routine.chat).await,
                other => other,
            };
            if let Some(why) = held_back {
                // The person's note is written once the last look is done.
                if by_check && again.is_none() {
                    say_otherwise(app, &owner, &routine).await;
                }
                if by_check && first != slot {
                    // A later look tells on the line of the time it was due, rather than a line of its own each.
                    record_look(app, &routine.id, first, &why).await.map(|_| false)
                } else {
                    record_skip(app, &routine.id, slot, &why).await.map(|_| false)
                }
            } else {
            if let Err(e) = crate::routine_waits::give_way(app, &routine.id, regular).await {
                tracing::error!(routine = routine.id, "cannot end the run that waits for an answer: {e:#}");
            }
            match start(app, &owner, &routine, with).await {
                Ok(Started::Run(_)) => {
                    if let Some((hash, text)) = &seen
                        && let Err(e) = keep_watch_hash(app, &routine.id, hash, text).await
                    {
                        tracing::error!(routine = routine.id, "cannot keep what the watched page read: {e:#}");
                    }
                    Ok(true)
                }
                Ok(Started::Busy) => record_skip(app, &routine.id, slot, "The previous run was still going or waiting.").await.map(|_| false),
                Ok(Started::Taken) => Ok(false),
                Err(e) => {
                    tracing::error!(routine = routine.id, "a routine run did not start: {e:#}");
                    // What failed may pass: the start is tried again while its time is still on.
                    match start_again(first, now, regular) {
                        Some(at) => {
                            again = Some(at);
                            Ok(false)
                        }
                        None => record_skip(app, &routine.id, slot, &format!("It could not start: {e:#}")).await.map(|_| false),
                    }
                }
            }
            }
        };
        let ran = match outcome {
            Ok(ran) => ran,
            Err(e) => {
                tracing::error!(routine = routine.id, "cannot record a routine run: {e:#}");
                false
            }
        };
        // The schedule goes on from the time it was due, so a run that starts late, or after a second look, keeps its
        // beat.
        routine.next_run_at = again.or(regular);
        if ran {
            routine.last_run_at = Some(slot);
        }
        // Past its last day it switches itself off, so the list shows it off rather than on with no next time.
        let over = routine.next_run_at.is_none() && ended(&routine);
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        // The next time is the schedule's as it was read; an edit made meanwhile set its own, which stays.
        let kept = sqlx::query("UPDATE routines SET next_run_at = ?, last_run_at = ?, checking_since = ? WHERE id = ? AND updated_at = ?")
            .bind(routine.next_run_at)
            .bind(routine.last_run_at)
            .bind(again.map(|_| first))
            .bind(&routine.id)
            .bind(read_at)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if kept == 0 && ran {
            sqlx::query("UPDATE routines SET last_run_at = ? WHERE id = ?").bind(slot).bind(&routine.id).execute(&mut *tx).await?;
        }
        if over && kept > 0 {
            sqlx::query("UPDATE routines SET enabled = 0 WHERE id = ?").bind(&routine.id).execute(&mut *tx).await?;
        }
        let dropped: Vec<Option<String>> = sqlx::query_scalar(
            "DELETE FROM routine_runs WHERE routine = ? AND status NOT IN ('running', 'waiting') AND id NOT IN
             (SELECT id FROM routine_runs WHERE routine = ? ORDER BY started_at DESC LIMIT ?) RETURNING session",
        )
        .bind(&routine.id)
        .bind(&routine.id)
        .bind(RUNS_KEPT)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        drop(conn);
        crate::agent_records::forget(app, crate::agent_records::of_runs(dropped.into_iter().flatten().collect())).await;
        if over && kept > 0 && !ran {
            end_held(app, &routine.id, "The routine's last day passed.").await;
        }
        // The routine as it is now, which an edit or a delete made meanwhile may have changed; a deleted one is not
        // shown again.
        announce(app, &routine.id).await;
    }
    let next: Option<i64> = sqlx::query_scalar(&format!("SELECT MIN(next_run_at) FROM routines WHERE enabled = 1 AND {RUNNABLE}")).fetch_one(&app.hub.read).await?;
    let resume = resume_waiting(app, now).await?;
    let again = crate::routine_retry::due(app, now).await;
    crate::routine_queue::due(app).await;
    Ok([next, resume, again].into_iter().flatten().min())
}

/// Runs the schedule until the server stops: wakes at the next run, when a routine changes, and at least once a
/// minute (a clock that jumps is caught up with).
pub fn spawn_scheduler(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut draining = app.draining.subscribe();
        run_at_startup(&app).await;
        let mut polled = crate::routine_triggers::Polled::default();
        loop {
            // A server waiting for its turns to end before it stops starts no routine: the next start does.
            if *stopping.borrow() || *draining.borrow() {
                return;
            }
            crate::local_events::drain(&app).await;
            let now = now_ms();
            let next = match tick(&app, now).await {
                Ok(next) => next,
                Err(e) => {
                    tracing::error!("routine schedule: {e:#}");
                    None
                }
            };
            // A bot's follow-ups come up from the same beat.
            let next_follow_up = match crate::followups::tick(&app, now).await {
                Ok(next) => next,
                Err(e) => {
                    tracing::error!("follow-ups: {e:#}");
                    None
                }
            };
            let next = [next, next_follow_up].into_iter().flatten().min();
            // Mail and calendar triggers are looked at from the same beat, each at its own pace.
            crate::routine_triggers::poll_due(&app, &mut polled, now).await;
            let wait = next.map_or(60_000, |n| (n - now_ms()).clamp(0, 60_000));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(wait as u64)) => {}
                _ = app.routines_changed.notified() => {}
                _ = crate::stopped(&mut stopping) => return,
                _ = draining.wait_for(|d| *d) => return,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_could_not_start_is_tried_again_while_its_time_is_on() {
        let first = 1_000_000;
        assert_eq!(start_again(first, first, None), Some(first + START_AGAIN));
        assert_eq!(start_again(first, first + LATE_GRACE - START_AGAIN, None), Some(first + LATE_GRACE));
        assert_eq!(start_again(first, first + LATE_GRACE, None), None, "too late");
        assert_eq!(start_again(first, first, Some(first + START_AGAIN)), None, "the next time comes first");
    }

    #[test]
    fn a_held_back_time_is_looked_at_again_within_twelve_hours_and_before_the_next_time() {
        let m = 60_000;
        assert_eq!(look_again(None, 0, 0, None), None);
        assert_eq!(look_again(Some(10), 0, 0, None), Some(10 * m));
        assert_eq!(look_again(Some(180), 0, 540 * m, None), Some(720 * m));
        assert_eq!(look_again(Some(10), 0, 711 * m, None), None, "past twelve hours");
        assert_eq!(look_again(Some(10), 0, 0, Some(10 * m)), None, "the next time comes first");
        assert_eq!(look_again(Some(10), 0, 0, Some(11 * m)), Some(10 * m));
    }
}
