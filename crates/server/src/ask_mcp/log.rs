//! What was called with an ask key, for its person to look back at (`GET /api/ask-keys/{id}/calls`), and how often and
//! how long one key may call. A line names the tool, what it was about and how it went; the words sent and given back
//! are not written down.

use crate::App;
use crate::ask_api::ClientKey;
use protocol::{AskKeyCall, AskKeyCalls};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

const KEEP_MS: i64 = 30 * 86_400_000;
/// The most lines kept of one person's keys, and given at once of one key.
const KEEP: i64 = 2_000;
const SHOWN: i64 = 100;
/// Calls one key may make in a minute.
const PER_MINUTE: u32 = 120;
const MINUTE_MS: i64 = 60_000;
/// Calls of one key that may wait for work to end at the same time.
const WAITS: u32 = 8;

/// How a call went.
#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Ok,
    /// The call was let in and could not do what it asked.
    Error,
    /// The key does not open the tool, or called too often.
    Refused,
}

/// Writes one line. A failure is logged and never stops the call.
pub(crate) async fn record(app: &App, person: &str, key: &ClientKey, tool: &str, target: Option<&str>, outcome: Outcome) {
    let now = crate::now_ms();
    // A name the client made up is not kept longer than a tool's name is.
    let tool: String = tool.chars().take(40).collect();
    let outcome = match outcome {
        Outcome::Ok => "ok",
        Outcome::Error => "error",
        Outcome::Refused => "refused",
    };
    let mut w = app.hub.writer().await;
    let written = sqlx::query("INSERT INTO ask_key_calls (person, key, key_name, tool, target, outcome, at) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(person)
        .bind(&key.id)
        .bind(&key.name)
        .bind(tool)
        .bind(target)
        .bind(outcome)
        .bind(now)
        .execute(&mut *w)
        .await;
    if let Err(e) = written {
        return tracing::warn!("cannot write down a call made with an ask key: {e}");
    }
    let _ = sqlx::query(
        "DELETE FROM ask_key_calls WHERE person = ?1 AND (at < ?2 OR id <= (SELECT id FROM ask_key_calls WHERE person = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?3))",
    )
    .bind(person)
    .bind(now - KEEP_MS)
    .bind(KEEP)
    .execute(&mut *w)
    .await;
}

/// The latest calls made with a key of `person`, newest first; also of one deleted since.
pub(crate) async fn calls(app: &App, person: &str, key: &str) -> anyhow::Result<AskKeyCalls> {
    let rows: Vec<(String, Option<String>, String, i64)> =
        sqlx::query_as("SELECT tool, target, outcome, at FROM ask_key_calls WHERE person = ? AND key = ? ORDER BY id DESC LIMIT ?")
            .bind(person)
            .bind(key)
            .bind(SHOWN)
            .fetch_all(&app.hub.read)
            .await?;
    Ok(AskKeyCalls { calls: rows.into_iter().map(|(tool, target, outcome, at)| AskKeyCall { tool, target, outcome, at }).collect() })
}

/// The calls of each key in the minute that began at the time beside them.
static MADE: LazyLock<Mutex<HashMap<String, (i64, u32)>>> = LazyLock::new(Default::default);
/// The calls of each key that wait now.
static WAITING: LazyLock<Mutex<HashMap<String, u32>>> = LazyLock::new(Default::default);

fn open<T>(of: &'static Mutex<T>) -> MutexGuard<'static, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts a call of `key`; false when it made too many in the last minute.
pub(crate) fn may_call(key: &str) -> bool {
    let now = crate::now_ms();
    let mut made = open(&MADE);
    made.retain(|_, (since, _)| now - *since < MINUTE_MS);
    let (_, n) = made.entry(key.to_owned()).or_insert((now, 0));
    *n += 1;
    *n <= PER_MINUTE
}

/// A call that waits; let go of, it waits no more.
pub(crate) struct Waiting(String);

pub(crate) fn may_wait(key: &str) -> Option<Waiting> {
    let mut waiting = open(&WAITING);
    let n = waiting.entry(key.to_owned()).or_insert(0);
    if *n >= WAITS {
        return None;
    }
    *n += 1;
    Some(Waiting(key.to_owned()))
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut waiting = open(&WAITING);
        if let Some(n) = waiting.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                waiting.remove(&self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_calls_and_waits_only_so_often_at_once_and_other_keys_are_not_held_up_by_it() {
        assert!((0..PER_MINUTE).all(|_| may_call("log-a")));
        assert!(!may_call("log-a") && may_call("log-b"));
        let mut held: Vec<Waiting> = (0..WAITS).filter_map(|_| may_wait("log-a")).collect();
        assert!(held.len() == WAITS as usize && may_wait("log-a").is_none() && may_wait("log-b").is_some());
        held.pop();
        assert!(may_wait("log-a").is_some(), "one that ended makes room");
    }
}
