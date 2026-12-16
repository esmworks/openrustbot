//! Whether an agent started for a routine's run asks Claude for its five-minute prompt cache.
//!
//! A signed-in Claude account writes its prompt cache for an hour, which costs more to write than the five-minute one.
//! A routine that runs once a day never reads it again: the hour is over long before its next run. So a process
//! started for a run on the clock asks for five minutes, which still covers the steps of the run itself, unless a run
//! of the same bot (the same instructions and tools) is due soon enough to read the longer one. Runs started by hand
//! or by outside words, and processes started for the person keep the hour: someone may well write again within it, to
//! the same process. A run in the person's main chat goes on in a session of its own (`routine_session`), which the
//! person does not write to, so it is asked for as a run in the routine's own chat is. A person writing in the routine's own chat while
//! its process is still open gets a new one with the hour (`Claude::set_person`).

use crate::App;

/// A next run this far off, or more, finds the hour-long cache gone: it lasts an hour from the end of a run, and a run
/// takes a while.
const SHORT_CACHE_GAP_MS: i64 = 90 * 60_000;

/// Whether the process starting for `chat` of `bot`, or for `run` in a session of its own, is for a run on the clock
/// whose bot runs nothing soon after.
pub(crate) async fn short(app: &App, chat: &str, bot: &str, run: Option<&str>) -> bool {
    match read(app, chat, bot, run).await {
        Ok(short) => short,
        // Not knowing keeps the hour: it costs a little more, and nothing else.
        Err(e) => {
            tracing::warn!(chat, "cannot read whether a routine runs soon: {e:#}");
            false
        }
    }
}

async fn read(app: &App, chat: &str, bot: &str, run: Option<&str>) -> anyhow::Result<bool> {
    // The chat's own process is a run's only in the routine's own chat: in the main chat the person writes next.
    let running: Option<(String, i64)> = sqlx::query_as(
        "SELECT r.routine, r.slot FROM routine_runs r JOIN routines t ON t.id = r.routine
         WHERE (r.id = ?2 OR (?2 IS NULL AND r.chat = ?1 AND t.chat = r.chat)) AND r.status = 'running' AND r.slot IS NOT NULL AND r.outside = 0 LIMIT 1",
    )
    .bind(chat)
    .bind(run)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some((running, slot)) = running else { return Ok(false) };
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM routines WHERE bot = ? AND enabled = 1").bind(bot).fetch_all(&app.hub.read).await?;
    let mut next = Vec::new();
    for id in ids {
        let Some((_, routine)) = crate::routines::get(app, &id).await? else { continue };
        // The running one's next time is set only after its run has started; until then it is the time just due.
        let at = match routine.next_run_at {
            Some(at) if id == running && at <= slot => crate::routines::next_after(&routine, slot),
            at => at,
        };
        next.extend(at);
    }
    Ok(far(crate::now_ms(), next.into_iter().min()))
}

/// Whether nothing is due, or the soonest is at least the gap away.
fn far(now: i64, soonest: Option<i64>) -> bool {
    soonest.is_none_or(|at| at - now >= SHORT_CACHE_GAP_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_next_run_far_off_or_none_gets_the_short_cache() {
        let now = 1_000_000_000;
        assert!(far(now, None));
        assert!(far(now, Some(now + 24 * 3_600_000)));
        assert!(far(now, Some(now + SHORT_CACHE_GAP_MS)));
        assert!(!far(now, Some(now + 60 * 60_000)), "an hourly routine reads the hour-long cache");
        assert!(!far(now, Some(now - 1)), "one overdue runs at once");
    }
}
