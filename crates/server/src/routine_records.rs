//! What a run keeps in the database as it goes: when each step started and how it ended, how the run ended, and
//! the rows read back for the run's list; and the result sent where the routine says once the run is over.

use crate::App;
use i18n::{Key, Text};
use crate::now_ms;
use protocol::{RoutineRun, RoutineSettings, RunOutcome, RunStatus, StepStatus};
use sqlx::Row;
use std::sync::Arc;
use std::time::Duration;
use crate::routine_walk::Walk;
use crate::routines::TEXT_MAX;

/// What a run's list shows of a step's output; the chat has all of it.
const OUTPUT_SHOWN: usize = 400;

/// Whether a run is still kept: a routine deleted while its run waited in a chat's queue takes the run with it.
pub(crate) async fn run_exists(app: &App, run: &str) -> bool {
    // A run that cannot be looked up is run: dropping a live one would leave it going for ever.
    sqlx::query_scalar::<_, i64>("SELECT 1 FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&app.hub.read).await.map_or(true, |r| r.is_some())
}

/// The start of a step's output, as a run's list shows it.
pub(crate) fn shown(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= OUTPUT_SHOWN {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(OUTPUT_SHOWN).collect();
    out.push('…');
    out
}

/// The columns `id, routine, slot, started_at, ended_at, status, reason, message` of `routine_runs`, and `outcome`,
/// `resume_at` and a column named `chat` when they are there, as a run without its steps.
pub(crate) fn run_of(r: &sqlx::sqlite::SqliteRow) -> RoutineRun {
    RoutineRun {
        id: r.get(0),
        routine: r.get(1),
        slot: r.get(2),
        started_at: r.get(3),
        ended_at: r.get(4),
        status: status_of(r.get(5)),
        reason: r.get(6),
        message: r.get(7),
        outcome: r.try_get::<Option<String>, _>(8).ok().flatten().map(|o| match o.as_str() {
            "ok" => RunOutcome::Ok,
            "quiet" => RunOutcome::Quiet,
            "failed" => RunOutcome::Failed,
            _ => RunOutcome::Unknown,
        }),
        steps: Vec::new(),
        resume_at: r.try_get::<Option<i64>, _>(9).ok().flatten(),
        chat: r.try_get::<Option<String>, _>("chat").ok().flatten(),
        repeats: r.try_get::<i64, _>("repeats").ok().filter(|n| *n > 1).map(|n| n as u32),
    }
}

fn status_of(s: &str) -> RunStatus {
    match s {
        "running" => RunStatus::Running,
        "waiting" => RunStatus::Waiting,
        "done" => RunStatus::Done,
        "stopped" => RunStatus::Stopped,
        "skipped" => RunStatus::Skipped,
        _ => RunStatus::Failed,
    }
}

pub(crate) fn status_name(s: RunStatus) -> &'static str {
    match s {
        RunStatus::Running => "running",
        RunStatus::Waiting => "waiting",
        RunStatus::Done => "done",
        RunStatus::Failed => "failed",
        RunStatus::Stopped => "stopped",
        RunStatus::Skipped => "skipped",
        RunStatus::Unknown => "failed",
    }
}

pub(crate) fn step_status_of(s: &str) -> StepStatus {
    match s {
        "running" => StepStatus::Running,
        "waiting" => StepStatus::Waiting,
        "done" => StepStatus::Done,
        "stopped" => StepStatus::Stopped,
        "skipped" => StepStatus::Skipped,
        _ => StepStatus::Failed,
    }
}

/// Keeps that `turn` was taken by the run `run`, so what the run cost can be read.
pub async fn turn_taken(app: &App, run: &str, turn: &str) {
    let saved = sqlx::query("INSERT OR IGNORE INTO routine_run_turns (run, turn) VALUES (?, ?)").bind(run).bind(turn).execute(&mut *app.hub.writer().await).await;
    if let Err(e) = saved {
        tracing::warn!(run, "cannot keep a run's turn: {e:#}");
    }
}

/// Marks the step at `position` as running and the run as at it.
pub(crate) async fn step_started(app: &App, run: &str, position: u32, step: Option<&str>) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    sqlx::query(
        "INSERT INTO routine_step_runs (run, position, step, status, started_at) VALUES (?, ?, ?, 'running', ?)
         ON CONFLICT (run, position) DO UPDATE SET status = 'running', output = NULL, reason = NULL, started_at = excluded.started_at, ended_at = NULL",
    )
    .bind(run)
    .bind(position as i64)
    .bind(step)
    .bind(now_ms())
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE routine_runs SET position = ? WHERE id = ?").bind(position as i64).bind(run).execute(&mut *conn).await?;
    Ok(())
}

pub(crate) async fn set_step(app: &App, run: &str, position: u32, status: StepStatus, output: Option<&str>, reason: Option<&str>) -> anyhow::Result<()> {
    let name = match status {
        StepStatus::Running => "running",
        StepStatus::Waiting => "waiting",
        StepStatus::Done => "done",
        StepStatus::Stopped => "stopped",
        StepStatus::Skipped => "skipped",
        StepStatus::Failed | StepStatus::Unknown => "failed",
    };
    let output: Option<String> = output.map(|o| o.chars().take(TEXT_MAX).collect());
    sqlx::query("UPDATE routine_step_runs SET status = ?, output = ?, reason = ?, ended_at = ? WHERE run = ? AND position = ?")
        .bind(name)
        .bind(output)
        .bind(reason)
        .bind(now_ms())
        .bind(run)
        .bind(position as i64)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

pub(crate) async fn skip_step(app: &App, w: &Walk, position: u32, reason: &str) -> anyhow::Result<()> {
    let now = now_ms();
    sqlx::query(
        "INSERT INTO routine_step_runs (run, position, step, status, reason, started_at, ended_at) VALUES (?, ?, ?, 'skipped', ?, ?, ?)
         ON CONFLICT (run, position) DO NOTHING",
    )
    .bind(&w.run)
    .bind(position as i64)
    .bind(w.steps.get(position as usize - 1).map(|s| s.id.clone()))
    .bind(reason)
    .bind(now)
    .bind(now)
    .execute(&mut *app.hub.writer().await)
    .await?;
    Ok(())
}

/// Ends a run, once: a run already ended stays as it ended.
pub(crate) async fn end_run(app: &App, run: &str, status: RunStatus, outcome: Option<RunOutcome>, reason: Option<&str>, message: Option<&str>) -> anyhow::Result<()> {
    // What waits in the routine's line starts once this run has ended.
    let lined: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_queue q JOIN routine_runs r ON r.routine = q.routine WHERE r.id = ?)")
        .bind(run)
        .fetch_one(&app.hub.read)
        .await
        .unwrap_or(false);
    let ended = end_run_now(app, run, status, outcome, reason, message).await;
    if lined {
        app.routines_changed.notify_one();
    }
    ended
}

async fn end_run_now(app: &App, run: &str, status: RunStatus, outcome: Option<RunOutcome>, reason: Option<&str>, message: Option<&str>) -> anyhow::Result<()> {
    let outcome = outcome.map(|o| match o {
        RunOutcome::Ok => "ok",
        RunOutcome::Quiet => "quiet",
        RunOutcome::Failed | RunOutcome::Unknown => "failed",
    });
    sqlx::query(
        "UPDATE routine_runs SET status = ?, outcome = ?, reason = ?, message = COALESCE(?, message), ended_at = ?, resume_at = NULL, held = NULL
         WHERE id = ? AND status IN ('running', 'waiting')",
    )
    .bind(status_name(status))
    .bind(outcome)
    .bind(reason)
    .bind(message)
    .bind(now_ms())
    .bind(run)
    .execute(&mut *app.hub.writer().await)
    .await?;
    if status == RunStatus::Done
        && let Ok(Some(routine)) = sqlx::query_scalar::<_, String>("SELECT routine FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&app.hub.read).await
    {
        crate::routine_retry::went_well(app, &routine).await;
    }
    // A step still marked running when its run ends failed with it.
    sqlx::query("UPDATE routine_step_runs SET status = 'failed', reason = COALESCE(reason, ?), ended_at = ? WHERE run = ? AND status IN ('running', 'waiting')")
        .bind(reason)
        .bind(now_ms())
        .bind(run)
        .execute(&mut *app.hub.writer().await)
        .await?;
    // A step's own model does not outlive its run.
    crate::routine_model::release(app, run).await;
    if outcome == Some("ok")
        && let Some(app) = app.runners.app()
    {
        let run = run.to_owned();
        tokio::spawn(async move { send_result(&app, &run).await });
    }
    Ok(())
}

/// Sends the answer of a run that went well to the channel its routine names, trying again a few times while the
/// chat app does not take it; a run's chat is told when it could not go.
pub(crate) async fn send_result(app: &Arc<App>, run: &str) {
    let row: Option<(String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT o.id, o.bot, o.settings, COALESCE(r.chat, o.chat), (SELECT output FROM routine_step_runs s WHERE s.run = r.id AND s.status = 'done'
         AND s.output IS NOT NULL ORDER BY s.position DESC LIMIT 1) FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ?",
    )
    .bind(run)
    .fetch_optional(&app.hub.read)
    .await
    .ok()
    .flatten();
    let Some((_, bot, settings, chat, Some(text))) = row else { return };
    let Some(place) = serde_json::from_str::<RoutineSettings>(&settings).ok().and_then(|s| s.send_to) else { return };
    let Some(kind) = crate::chatapp::Kind::parse(&place.app) else { return };
    let mut why = String::new();
    for wait in [0u64, 30, 120, 600] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let link = match crate::chatapp::load(app, &bot, kind).await {
            Ok(Some(link)) => link,
            _ => {
                why = format!("the bot is not connected to {}", kind.label());
                break;
            }
        };
        match crate::chatapp_out::say_in(app, &link, &place.channel, None, &text).await {
            Ok(()) => return,
            Err(crate::chatapp::CallError::Gone(e)) => {
                why = e;
                break;
            }
            Err(e) => why = e.to_string(),
        }
    }
    tracing::warn!(run, "cannot send a routine's answer to {}: {why}", kind.label());
    let owner: Option<String> = sqlx::query_scalar("SELECT owner FROM routines WHERE id = (SELECT routine FROM routine_runs WHERE id = ?)").bind(run).fetch_optional(&app.hub.read).await.ok().flatten();
    let locale = app.locale_of(owner.as_deref().unwrap_or_default());
    let words = Text::with(Key::RoutineNotSent, [("app", kind.label().to_owned()), ("why", why)]).render(locale);
    if let Err(e) = app.hub.add_system_message(&chat, &words).await {
        tracing::warn!(run, "cannot say a routine's answer was not sent: {e:#}");
    }
}
