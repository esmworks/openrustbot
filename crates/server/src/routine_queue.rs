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

/// What became of an item given with its key.
pub(crate) enum Pushed {
    /// It waits, under this number.
    Waits(i64),
    /// Its key came before.
    Before,
    Full,
}

/// Puts `given` in the routine's line under a trigger's `key`, both or neither, unless the key came before. The
/// routine's pre-check has not looked at it yet.
pub(crate) async fn push_once(app: &App, routine: &str, key: &str, given: &str) -> anyhow::Result<Pushed> {
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let now = crate::now_ms();
    let first = sqlx::query("INSERT OR IGNORE INTO routine_events (routine, key, at) VALUES (?, ?, ?)").bind(routine).bind(key).bind(now).execute(&mut *tx).await?;
    if first.rows_affected() == 0 {
        return Ok(Pushed::Before);
    }
    let item: Option<i64> = sqlx::query_scalar(
        "INSERT INTO routine_queue (routine, given, at, unchecked) SELECT ?1, ?2, ?3, 1 WHERE (SELECT COUNT(*) FROM routine_queue WHERE routine = ?1) < ?4 RETURNING id",
    )
    .bind(routine)
    .bind(given)
    .bind(now)
    .bind(QUEUE_MAX)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(item) = item else { return Ok(Pushed::Full) };
    tx.commit().await?;
    Ok(Pushed::Waits(item))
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
        next(app, &STARTING.lock().await, &routine).await;
    }
}

/// Held while the front of a line is started, so whoever puts an item there and starts it can tell that its run is
/// that item's, and not one the schedule's beat started in between.
pub(crate) static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The items a pre-check looks at now.
static LOOKED_AT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<i64>>> = std::sync::LazyLock::new(Default::default);

fn looked_at() -> std::sync::MutexGuard<'static, std::collections::HashSet<i64>> {
    LOOKED_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts the oldest item in the routine's line, when the routine is free: which one, and its run.
pub(crate) async fn next(app: &App, _starting: &tokio::sync::MutexGuard<'_, ()>, routine: &str) -> Option<(i64, String)> {
    let item: Option<(i64, String, bool)> =
        sqlx::query_as("SELECT id, given, unchecked FROM routine_queue WHERE routine = ? ORDER BY id LIMIT 1").bind(routine).fetch_optional(&app.hub.read).await.ok().flatten();
    let (id, given, unchecked) = item?;
    let started = match crate::routines::get(app, routine).await {
        Ok(Some((_, r))) if r.enabled && unchecked && r.settings.gate && !given.trim().is_empty() && app.runners.app().is_some() => {
            look(app, r, id, given);
            return None;
        }
        // A routine turned off or a bot paused meanwhile lets its line go: nobody wants those runs now.
        Ok(Some((owner, r))) if r.enabled => crate::routines::run_queued(app, &owner, &r, Some(id), given).await,
        Ok(_) => Ok(Queued::Gone),
        Err(e) => Err(e),
    };
    match started {
        // It left the line as the run was recorded.
        Ok(Queued::Run(run)) => Some((id, run)),
        Ok(Queued::Gone) => {
            drop_item(app, id).await;
            None
        }
        // Busy again: the item stays first in line.
        Ok(Queued::Busy) => None,
        Err(e) => {
            tracing::error!(routine, "an item in a routine's line did not start: {e:#}");
            None
        }
    }
}

/// How starting an item from the line went.
pub(crate) enum Queued {
    Run(String),
    /// Nothing is to run for it.
    Gone,
    Busy,
}

async fn drop_item(app: &App, id: i64) {
    if let Err(e) = sqlx::query("DELETE FROM routine_queue WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await {
        tracing::error!("cannot take an item out of a routine's line: {e:#}");
    }
}

/// Has the routine's pre-check look at an item, apart from the schedule's beat, as a model is asked. The item stays
/// in the line meanwhile, so a restart only has it looked at again.
fn look(app: &App, routine: protocol::Routine, id: i64, given: String) {
    let Some(app) = app.runners.app() else { return };
    if !looked_at().insert(id) {
        return;
    }
    tokio::spawn(async move {
        let settled = async {
            if let Some(why) = crate::routine_gate::skipped(&app, &routine, &given).await {
                drop_item(&app, id).await;
                crate::routine_scheduler::record_skip(&app, &routine.id, crate::now_ms(), &why).await?;
                crate::routine_scheduler::announce(&app, &routine.id).await;
            } else {
                sqlx::query("UPDATE routine_queue SET unchecked = 0 WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await?;
            }
            anyhow::Ok(())
        };
        if let Err(e) = settled.await {
            tracing::error!(routine = routine.id, "an item a pre-check looked at was not settled: {e:#}");
        }
        looked_at().remove(&id);
        app.routines_changed.notify_one();
    });
}
