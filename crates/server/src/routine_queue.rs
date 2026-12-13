//! What reaches a routine while its previous run still goes is kept in line instead of being turned away: a call to
//! its address whose sender does not send it again would otherwise be lost. Each starts a run of its own once the
//! routine is free, oldest first.

use crate::App;

/// The most items a routine keeps waiting; past it a call is turned away, so a flood cannot pile up runs.
pub const QUEUE_MAX: i64 = 20;

/// Puts `given` in the routine's line; false when the line is full.
pub async fn push(app: &App, routine: &str, given: &str) -> anyhow::Result<bool> {
    let mut conn = app.hub.writer().await;
    let done = sqlx::query("INSERT INTO routine_queue (routine, given, at) SELECT ?1, ?2, ?3 WHERE (SELECT COUNT(*) FROM routine_queue WHERE routine = ?1) < ?4")
        .bind(routine)
        .bind(given)
        .bind(crate::now_ms())
        .bind(QUEUE_MAX)
        .execute(&mut *conn)
        .await?;
    drop(conn);
    // The scheduler starts it once the run before it ends.
    app.routines_changed.notify_one();
    Ok(done.rows_affected() > 0)
}

/// How many items wait in the routine's line.
pub async fn waiting(app: &App, routine: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM routine_queue WHERE routine = ?").bind(routine).fetch_one(&app.hub.read).await.unwrap_or(0)
}

/// Starts the oldest waiting item of each routine that is free now.
pub async fn due(app: &App) {
    let free: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT q.routine FROM routine_queue q WHERE NOT EXISTS (SELECT 1 FROM routine_runs r WHERE r.routine = q.routine AND r.status IN ('running', 'waiting'))",
    )
    .fetch_all(&app.hub.read)
    .await
    .unwrap_or_default();
    for routine in free {
        let item: Option<(i64, String)> =
            sqlx::query_as("SELECT id, given FROM routine_queue WHERE routine = ? ORDER BY id LIMIT 1").bind(&routine).fetch_optional(&app.hub.read).await.ok().flatten();
        let Some((id, given)) = item else { continue };
        let started = match crate::routines::get(app, &routine).await {
            // A routine turned off or a bot paused meanwhile lets its line go: nobody wants those runs now.
            Ok(Some((owner, r))) if r.enabled => crate::routines::run_queued(app, &owner, &r, given).await,
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        };
        match started {
            Ok(true) => {
                if let Err(e) = sqlx::query("DELETE FROM routine_queue WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await {
                    tracing::error!(routine, "cannot take a started item out of a routine's line: {e:#}");
                }
            }
            // Busy again: the item stays first in line.
            Ok(false) => {}
            Err(e) => tracing::error!(routine, "an item in a routine's line did not start: {e:#}"),
        }
    }
}
