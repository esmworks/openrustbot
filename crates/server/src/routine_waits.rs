//! A run held at an approval or a wait step: the person's yes or no, a change they ask for before they approve,
//! and the end of a wait nobody answered or whose event did not come.

use crate::App;
use i18n::{Key, Text};
use crate::notes::Error;
use protocol::{Routine, RoutineStep, RunOutcome, RunStatus, StepKind, StepStatus};
use sqlx::Row;
use crate::routine_records::{end_run, set_step, step_started};
use crate::routine_scheduler::announce;
use crate::routine_start::run_words;
use crate::routine_walk::{Ended, Walk, fail_run, go_on, step_ended_or_fail, walk, went_back};
use crate::routines::{QUESTION_MAX, fill};

/// Ends the runs of a routine that wait for an approval or an event, as it was switched off or its last day passed: a
/// card answered later would start a step of a routine that no longer runs.
pub(crate) async fn end_held(app: &App, routine: &str, why: &str) {
    let held: Vec<String> = match sqlx::query_scalar("SELECT id FROM routine_runs WHERE routine = ? AND status = 'waiting'").bind(routine).fetch_all(&app.hub.read).await {
        Ok(held) => held,
        Err(e) => {
            tracing::error!(routine, "cannot read the runs a routine holds: {e:#}");
            return;
        }
    };
    for run in held {
        if let Err(e) = stop_waiting(app, &run, why).await {
            tracing::error!(routine, run, "cannot end a held run: {e:#}");
        }
    }
    if let Err(e) = sqlx::query("DELETE FROM routine_queue WHERE routine = ?").bind(routine).execute(&mut *app.hub.writer().await).await {
        tracing::error!(routine, "cannot drop the calls queued for a routine: {e:#}");
    }
}

/// The person's answer to the routine's run that waits: an approval goes on (`yes`) or is turned down, a wait goes
/// on now (`yes`) or the run stops.
pub async fn answer(app: &App, routine: &Routine, yes: bool) -> Result<(), Error> {
    let nothing = || Error::Refused(Key::RoutineNothingWaiting.into());
    let run: Option<String> = sqlx::query_scalar("SELECT id FROM routine_runs WHERE routine = ? AND status = 'waiting'")
        .bind(&routine.id)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let run = run.ok_or_else(nothing)?;
    let why = if yes { None } else { Some("Turned down.") };
    if !go_on_from_wait(app, &run, yes, why).await? {
        return Err(nothing());
    }
    Ok(())
}

/// Takes a waiting run back to running and goes on (`yes`) or turns it down with `why`. False when it no longer
/// waited: one statement takes it, so two answers, or an answer and the scheduler, cannot both go on.
async fn go_on_from_wait(app: &App, run: &str, yes: bool, why: Option<&str>) -> anyhow::Result<bool> {
    let taken = sqlx::query("UPDATE routine_runs SET status = 'running', resume_at = NULL WHERE id = ? AND status = 'waiting'")
        .bind(run)
        .execute(&mut *app.hub.writer().await)
        .await?;
    if taken.rows_affected() == 0 {
        return Ok(false);
    }
    let held: Option<String> = sqlx::query_scalar("SELECT held FROM routine_runs WHERE id = ?").bind(run).fetch_one(&app.hub.read).await?;
    let held = held.unwrap_or_default();
    if yes {
        step_ended_or_fail(app, run, Ended::Done(held, None)).await;
        return Ok(true);
    }
    let result: anyhow::Result<()> = async {
        let Some(w) = walk(app, run).await? else { return Ok(()) };
        let at = w.position;
        let why = why.unwrap_or("Stopped.");
        set_step(app, run, at, StepStatus::Stopped, None, Some(why)).await?;
        let step = (at > 0).then(|| w.steps.get(at as usize - 1)).flatten();
        match step.filter(|s| s.kind == StepKind::Approval).and_then(|s| s.on_reject.clone()) {
            Some(target) => go_on(app, &w, at, Some(target), format!("The person turned this down:\n{held}")).await,
            None => {
                end_run(app, run, RunStatus::Stopped, None, Some(why), None).await?;
                announce(app, &w.routine).await;
                Ok(())
            }
        }
    }
    .await;
    if let Err(e) = result {
        tracing::error!(run, "cannot end a routine run that waited: {e:#}");
        end_run(app, run, RunStatus::Failed, Some(RunOutcome::Failed), Some(&format!("{e:#}")), None).await?;
    }
    Ok(true)
}

/// How a step that waited in vain words why it stopped; the health of the routine counts these.
pub(crate) const UNANSWERED_WORDS: &str = "No answer came within";
pub(crate) const NOT_COME_WORDS: &str = "What the step waits for did not come within";

/// Goes on with the runs whose wait ended by `now`; an approval nobody answered stops. Gives when the next wait
/// ends.
pub(crate) async fn resume_waiting(app: &App, now: i64) -> anyhow::Result<Option<i64>> {
    crate::routine_wait_events::look_for_mail(app).await;
    let due = sqlx::query("SELECT id, steps, position FROM routine_runs WHERE status = 'waiting' AND resume_at <= ?")
        .bind(now)
        .fetch_all(&app.hub.read)
        .await?;
    for r in &due {
        let run: String = r.get(0);
        let steps: Vec<RoutineStep> = serde_json::from_str(r.get::<&str, _>(1)).unwrap_or_default();
        let at = r.get::<i64, _>(2) as usize;
        let step = at.checked_sub(1).and_then(|i| steps.get(i));
        let (yes, why) = match step {
            Some(s) if s.kind == StepKind::Approval => (false, format!("{UNANSWERED_WORDS} {} days.", s.days.unwrap_or(7))),
            Some(s) if s.on.is_some() => (false, format!("{NOT_COME_WORDS} {} days.", s.days.unwrap_or(7))),
            _ => (true, String::new()),
        };
        // An unanswered approval stops the run rather than taking the way a "no" would.
        if !yes {
            stop_waiting(app, &run, &why).await?;
            continue;
        }
        go_on_from_wait(app, &run, true, None).await?;
    }
    Ok(sqlx::query_scalar("SELECT MIN(resume_at) FROM routine_runs WHERE status = 'waiting'").fetch_one(&app.hub.read).await?)
}

/// Ends the run of `routine` that waits for an answer when the one due now would otherwise be left out for it and the
/// question would run out unanswered before `next`, the time after this one, anyway. A question asked for one day by a
/// daily routine runs out moments after the next day's time, so every other day was left out. One that may still be
/// answered at `next` keeps its place, and so does a wait for a time or an event.
pub(crate) async fn give_way(app: &App, routine: &str, next: Option<i64>) -> anyhow::Result<()> {
    let Some(next) = next else { return Ok(()) };
    let held = sqlx::query("SELECT id, steps, position FROM routine_runs WHERE routine = ? AND status = 'waiting' AND resume_at <= ?")
        .bind(routine)
        .bind(next)
        .fetch_optional(&app.hub.read)
        .await?;
    let Some(r) = held else { return Ok(()) };
    let steps: Vec<RoutineStep> = serde_json::from_str(r.get::<&str, _>(1)).unwrap_or_default();
    let at = r.get::<i64, _>(2) as usize;
    if at.checked_sub(1).and_then(|i| steps.get(i)).is_some_and(|s| s.kind == StepKind::Approval) {
        stop_waiting(app, r.get(0), &format!("{UNANSWERED_WORDS} the time to the next run.")).await?;
    }
    Ok(())
}

/// Stops a run that waits at a wait or approval step, without taking the way a "no" would. False when it no longer
/// waits.
pub async fn stop_waiting(app: &App, run: &str, why: &str) -> anyhow::Result<bool> {
    let taken = sqlx::query("UPDATE routine_runs SET status = 'running', resume_at = NULL WHERE id = ? AND status = 'waiting'")
        .bind(run)
        .execute(&mut *app.hub.writer().await)
        .await?;
    if taken.rows_affected() == 0 {
        return Ok(false);
    }
    let row = sqlx::query("SELECT routine, position FROM routine_runs WHERE id = ?").bind(run).fetch_one(&app.hub.read).await?;
    let (routine, at): (String, i64) = (row.get(0), row.get(1));
    set_step(app, run, at as u32, StepStatus::Stopped, None, Some(why)).await?;
    end_run(app, run, RunStatus::Stopped, None, Some(why), None).await?;
    announce(app, &routine).await;
    Ok(true)
}

/// The change the person asked for at an approval, taken once by the bot step that does its work again.
pub(crate) async fn take_change(app: &App, run: &str) -> anyhow::Result<Option<String>> {
    let mut conn = app.hub.writer().await;
    let change: Option<String> = sqlx::query_scalar("SELECT change FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&mut *conn).await?.flatten();
    if change.is_some() {
        sqlx::query("UPDATE routine_runs SET change = NULL WHERE id = ?").bind(run).execute(&mut *conn).await?;
    }
    Ok(change)
}

pub(crate) fn change_words(change: &str) -> String {
    format!(
        "The person read what you gave last time and asked for this change before they approve it (their own words):\n\
         <change>\n{}\n</change>\nDo the work again with it, and give the whole result, not only what changed.",
        crate::one_shot::data(change)
    )
}

/// Asks the bot step before the approval the run waits at to do its work again with the person's `change`; the
/// approval asks again once it is done. False when no run waits at an approval.
pub async fn ask_change(app: &App, routine: &Routine, change: &str) -> Result<(), Error> {
    let nothing = || Error::Refused(Key::RoutineNothingWaiting.into());
    let change = change.trim();
    if change.is_empty() || change.chars().count() > QUESTION_MAX {
        return Err(Error::Refused(Text::with(Key::RoutineChangeLength, [("max", QUESTION_MAX.to_string())])));
    }
    let row: Option<(String, String, i64)> = sqlx::query_as("SELECT id, steps, position FROM routine_runs WHERE routine = ? AND status = 'waiting'")
        .bind(&routine.id)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let (run, steps, position) = row.ok_or_else(nothing)?;
    let steps: Vec<RoutineStep> = serde_json::from_str(&steps).unwrap_or_default();
    let at = position as u32;
    if at == 0 || steps.get(at as usize - 1).is_none_or(|s| s.kind != StepKind::Approval) {
        return Err(nothing());
    }
    // The nearest bot step before it does the work again: one of its own, else the routine's prompt.
    let redo = (1..at).rev().find(|p| steps.get(*p as usize - 1).is_some_and(|s| s.kind == StepKind::Agent)).unwrap_or(0);
    let taken = sqlx::query("UPDATE routine_runs SET status = 'running', resume_at = NULL, change = ? WHERE id = ? AND status = 'waiting'")
        .bind(change)
        .bind(&run)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    if taken.rows_affected() == 0 {
        return Err(nothing());
    }
    let result: anyhow::Result<()> = async {
        set_step(app, &run, at, StepStatus::Done, None, Some("The person asked for a change.")).await?;
        if let Err(why) = went_back(app, &run, redo.max(1)).await? {
            end_run(app, &run, RunStatus::Failed, Some(RunOutcome::Failed), Some(&why), None).await?;
            return Ok(());
        }
        let Some(w) = walk(app, &run).await? else { return Ok(()) };
        if redo == 0 {
            redo_prompt(app, routine, &w).await
        } else {
            let input: Option<String> = sqlx::query_scalar(
                "SELECT output FROM routine_step_runs WHERE run = ? AND position < ? AND status = 'done' AND output IS NOT NULL ORDER BY position DESC LIMIT 1",
            )
            .bind(&run)
            .bind(i64::from(redo))
            .fetch_optional(&app.hub.read)
            .await?;
            go_on(app, &w, redo - 1, None, input.unwrap_or_default()).await
        }
    }
    .await;
    if let Err(e) = result {
        fail_run(app, &run, &e).await;
    }
    announce(app, &routine.id).await;
    Ok(())
}

/// Hands the routine's own prompt to its run again, with the change the person asked for.
async fn redo_prompt(app: &App, routine: &Routine, w: &Walk) -> anyhow::Result<()> {
    step_started(app, &w.run, 0, None).await?;
    let Some(chat) = app.hub.chat(&w.chat).await? else { anyhow::bail!("the routine's chat is gone") };
    let given: Option<String> = sqlx::query_scalar("SELECT given FROM routine_runs WHERE id = ?").bind(&w.run).fetch_one(&app.hub.read).await?;
    let filled = fill(&routine.prompt, &w.inputs);
    let mut prompt = run_words(app, routine, &filled, &w.run, given.as_deref(), chat.id != routine.chat).await?;
    if let Some(change) = take_change(app, &w.run).await? {
        prompt.push_str(&format!("\n\n{}", change_words(&change)));
    }
    app.runners.send(&chat, crate::runner::Command::Routine { prompt, run: w.run.clone() }).await;
    Ok(())
}
