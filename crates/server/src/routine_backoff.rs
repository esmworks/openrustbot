//! A routine that keeps failing tries less often instead of turning itself off. A routine turned off by its failures
//! stayed off after what broke it was mended (a sign-in, a site, a key) until its person noticed, and a person who
//! does not look at it every day never did. So after [`FIRST_AFTER`] failed runs in a row its times are kept, but one
//! comes only once an hour has passed since the last failure, and after [`HOURLY_UNTIL`] once four hours have: each
//! time left out is a skipped line in its history with the reason. A run that goes well, by its time or by hand,
//! ends the wait. The person is told once a week in its chat (`routine_health::tell_if_failing`).

use crate::App;

/// Failed runs in a row after which a routine's times are spaced out.
pub const FIRST_AFTER: usize = 3;
/// Failed runs in a row after which the space grows from an hour to four.
pub const HOURLY_UNTIL: usize = 6;
const HOUR: i64 = 3_600_000;

/// How long after its last failure a routine that failed `in_a_row` times waits before its next time runs.
pub fn wait_after(in_a_row: usize) -> Option<i64> {
    match in_a_row {
        n if n < FIRST_AFTER => None,
        n if n < HOURLY_UNTIL => Some(HOUR),
        _ => Some(4 * HOUR),
    }
}

/// The reason `routine`'s time at `now` is left out, while it waits after its failures; `None` when it runs.
pub async fn held(app: &App, routine: &str, now: i64) -> Option<String> {
    // A run the server's restart cut off says nothing of the routine, so it counts neither way; nor does one that failed
    // on a usage limit, a sign-in or the provider (`routine_retry::after_failure`).
    let latest: Vec<(Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT r.outcome, r.ended_at FROM routine_runs r WHERE r.routine = ? AND r.status NOT IN ('skipped', 'running', 'waiting')
         AND r.ended_at IS NOT NULL AND COALESCE(r.reason, '') != ?
         AND NOT EXISTS (SELECT 1 FROM routine_events e WHERE e.routine = r.routine AND e.key = ? || r.id)
         ORDER BY r.started_at DESC, r.rowid DESC LIMIT ?",
    )
    .bind(routine)
    .bind(crate::routines::SERVER_STOPPED)
    .bind(crate::routine_retry::PASSING_PREFIX)
    .bind(HOURLY_UNTIL as i64)
    .fetch_all(&app.hub.read)
    .await
    .map_err(|e| tracing::warn!(routine, "cannot read whether a routine keeps failing: {e:#}"))
    .ok()?;
    let in_a_row = latest.iter().take_while(|(o, _)| o.as_deref() == Some("failed")).count();
    let wait = wait_after(in_a_row)?;
    let last = latest.first().and_then(|(_, ended)| *ended)?;
    (now - last < wait).then(|| reason(in_a_row, wait))
}

fn reason(in_a_row: usize, wait: i64) -> String {
    let more = if in_a_row >= HOURLY_UNTIL { " or more" } else { "" };
    let space = if wait >= 4 * HOUR { "once every four hours" } else { "once an hour" };
    format!("It failed {in_a_row}{more} times in a row, so it runs at most {space} until a run goes well. A run by hand tries at once.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_space_grows_with_the_failures_and_none_is_kept_before_the_third() {
        assert_eq!(wait_after(0), None);
        assert_eq!(wait_after(FIRST_AFTER - 1), None);
        assert_eq!(wait_after(FIRST_AFTER), Some(HOUR));
        assert_eq!(wait_after(HOURLY_UNTIL - 1), Some(HOUR));
        assert_eq!(wait_after(HOURLY_UNTIL), Some(4 * HOUR));
        assert_eq!(wait_after(50), Some(4 * HOUR));
    }

    #[test]
    fn the_reason_names_the_space() {
        assert!(reason(3, HOUR).contains("It failed 3 times in a row, so it runs at most once an hour"));
        assert!(reason(6, 4 * HOUR).contains("It failed 6 or more times in a row, so it runs at most once every four hours"));
    }
}
