//! A routine's runs as the apps list them, newest first, each with its steps.

use crate::App;
use crate::routines::{run_of, shown, step_status_of};
use protocol::{RoutineRun, StepRun};
use sqlx::Row;

/// The latest runs, newest first, each with its steps.
pub async fn runs(app: &App, routine: &str, limit: i64) -> anyhow::Result<Vec<RoutineRun>> {
    runs_where(app, routine, "1", limit).await
}

/// The run of the routine that goes or waits now, with its steps. The lines of times it skipped meanwhile are newer,
/// so the latest line alone is not it.
pub async fn going(app: &App, routine: &str) -> anyhow::Result<Option<RoutineRun>> {
    Ok(runs_where(app, routine, "status IN ('running', 'waiting')", 1).await?.into_iter().next())
}

/// One run of the routine, with its steps.
pub(crate) async fn one(app: &App, routine: &str, run: &str) -> anyhow::Result<Option<RoutineRun>> {
    let position: Option<i64> = sqlx::query_scalar("SELECT rowid FROM routine_runs WHERE id = ? AND routine = ?").bind(run).bind(routine).fetch_optional(&app.hub.read).await?;
    let Some(position) = position else { return Ok(None) };
    Ok(runs_where(app, routine, &format!("rowid = {position}"), 1).await?.into_iter().next())
}

/// The latest runs that `filter` (SQL over `routine_runs`) keeps, newest first, each with its steps.
pub(crate) async fn runs_where(app: &App, routine: &str, filter: &str, limit: i64) -> anyhow::Result<Vec<RoutineRun>> {
    let rows = sqlx::query(&format!(
        "SELECT id, routine, slot, started_at, ended_at, status, reason, message, outcome, resume_at,
                COALESCE(chat, (SELECT o.chat FROM routines o WHERE o.id = routine)) AS chat, repeats
         FROM routine_runs WHERE routine = ? AND {filter} ORDER BY started_at DESC, rowid DESC LIMIT ?",
    ))
    .bind(routine)
    .bind(limit)
    .fetch_all(&app.hub.read)
    .await?;
    let mut runs: Vec<RoutineRun> = rows.iter().map(run_of).collect();
    let ids = serde_json::to_string(&runs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>())?;
    let steps = sqlx::query(
        "SELECT run, position, step, status, output, reason, started_at, ended_at FROM routine_step_runs
         WHERE run IN (SELECT value FROM json_each(?)) ORDER BY run, position",
    )
    .bind(ids)
    .fetch_all(&app.hub.read)
    .await?;
    for r in &steps {
        let run: String = r.get(0);
        let output: Option<String> = r.get(4);
        let step = StepRun {
            position: r.get::<i64, _>(1) as u32,
            step: r.get(2),
            status: step_status_of(r.get(3)),
            output: output.map(|o| shown(&o)),
            reason: r.get(5),
            started_at: r.get(6),
            ended_at: r.get(7),
        };
        if let Some(found) = runs.iter_mut().find(|x| x.id == run) {
            found.steps.push(step);
        }
    }
    Ok(runs)
}
