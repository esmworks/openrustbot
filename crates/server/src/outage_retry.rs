//! A person's turn that failed because the AI provider was out of reach or overloaded, before it did anything, is
//! tried again by itself: after 2, 15, 30 and 60 minutes, then every hour, for up to a day from the first failure. A
//! turn that took a step is never run again, as the step would happen twice (`turn_trouble`); nor is one the person
//! stopped, one the agent began on its own, or one started by words sent with an ask key.
//!
//! The try again sends the person's words again, as their own turn. It is dropped once the person
//! writes again, as their new message is a turn of its own. The tries are kept (`outage_retries`, one a chat) and are
//! taken up again after a restart.

use crate::App;
use crate::hub::ChatRow;
use crate::runner::Command;
use crate::turn_trouble::Attempt;
use engine::trouble::Kind;
use std::sync::Arc;
use std::time::Duration;

/// Minutes before each try again; past the last, every hour.
const AFTER: [i64; 4] = [2, 15, 30, 60];
/// How long after the first failure tries go on.
const FOR: i64 = 24 * 3_600_000;

/// Whether a failure of this kind passes on its own.
fn passes(kind: Kind) -> bool {
    matches!(kind, Kind::Network | Kind::Overloaded)
}

/// Minutes before the `attempt`th try again (from 0).
fn minutes_before(attempt: i64) -> i64 {
    usize::try_from(attempt).ok().and_then(|n| AFTER.get(n)).copied().unwrap_or(60)
}

/// Keeps a try again of the failed turn, when it may run again; the minutes until it, to tell the person.
pub(crate) async fn schedule(app: &App, chat: &ChatRow, a: &Attempt, kind: Kind) -> Option<i64> {
    if !passes(kind) || !a.person || a.acted || a.stopped || a.unasked || a.plain.is_empty() {
        return None;
    }
    match keep(app, chat, a).await {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!(chat = chat.id, "cannot keep a try again of a failed turn: {e:#}");
            None
        }
    }
}

async fn keep(app: &App, chat: &ChatRow, a: &Attempt) -> anyhow::Result<Option<i64>> {
    let Some((message, nonce)) = last_person_message(app, &chat.id).await? else { return Ok(None) };
    // A message the person wrote after the failed turn began, and that it did not take in, waits for a turn of its
    // own; the failed words kept under its id would be sent again after it was answered.
    if a.message.as_ref().is_some_and(|m| *m != message) {
        return Ok(None);
    }
    if nonce.as_deref().is_some_and(crate::asked_words::sent_by_key) {
        return Ok(None);
    }
    let now = crate::now_ms();
    let before: Option<(String, i64, i64)> = sqlx::query_as("SELECT message, attempt, first_at FROM outage_retries WHERE chat = ?").bind(&chat.id).fetch_optional(&app.hub.read).await?;
    let (attempt, first) = match before {
        Some((m, attempt, first)) if m == message => (attempt + 1, first),
        _ => (0, now),
    };
    let minutes = minutes_before(attempt);
    let at = now + minutes * 60_000;
    let mut w = app.hub.writer().await;
    if at - first > FOR {
        sqlx::query("DELETE FROM outage_retries WHERE chat = ?").bind(&chat.id).execute(&mut *w).await?;
        return Ok(None);
    }
    sqlx::query(
        "INSERT INTO outage_retries (chat, message, sent, attempt, first_at, next_at) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(chat) DO UPDATE SET message = excluded.message, sent = excluded.sent, attempt = excluded.attempt,
           first_at = excluded.first_at, next_at = excluded.next_at",
    )
    .bind(&chat.id)
    .bind(&message)
    .bind(&a.plain)
    .bind(attempt)
    .bind(first)
    .bind(at)
    .execute(&mut *w)
    .await?;
    drop(w);
    if let Some(app) = app.runners.app() {
        tokio::spawn(fire(app, chat.id.clone(), at));
    }
    Ok(Some(minutes))
}

/// The chat's newest message of the person's, and its nonce.
async fn last_person_message(app: &App, chat: &str) -> anyhow::Result<Option<(String, Option<String>)>> {
    Ok(sqlx::query_as("SELECT id, client_nonce FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at DESC, rowid DESC LIMIT 1")
        .bind(chat)
        .fetch_optional(&app.hub.read)
        .await?)
}

/// Runs the kept try again of `chat` at `at`, unless a newer one replaced it or the person wrote since.
async fn fire(app: Arc<App>, chat: String, at: i64) {
    let wait = u64::try_from(at - crate::now_ms()).unwrap_or(0);
    tokio::time::sleep(Duration::from_millis(wait)).await;
    if let Err(e) = try_again(&app, &chat, at).await {
        tracing::warn!(chat, "cannot try a failed turn again: {e:#}");
    }
}

async fn try_again(app: &App, chat: &str, at: i64) -> anyhow::Result<()> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT message, sent FROM outage_retries WHERE chat = ? AND next_at = ?").bind(chat).bind(at).fetch_optional(&app.hub.read).await?;
    let Some((message, sent)) = row else { return Ok(()) };
    let newest = last_person_message(app, chat).await?.map(|(id, _)| id);
    let Some(row) = app.hub.chat(chat).await? else { return Ok(()) };
    let mut w = app.hub.writer().await;
    // Once the person wrote again the try is theirs to make; a paused bot's words wait for it to go on, which hands
    // them over by itself.
    if newest.as_deref() != Some(message.as_str()) || row.bot.paused == Some(true) {
        sqlx::query("DELETE FROM outage_retries WHERE chat = ?").bind(chat).execute(&mut *w).await?;
        return Ok(());
    }
    // Taken before it is sent, so a restart does not send it again; the row stays, with no time, so a try that fails
    // the same way counts on from it.
    let taken = sqlx::query("UPDATE outage_retries SET next_at = 0 WHERE chat = ? AND next_at = ?").bind(chat).bind(at).execute(&mut *w).await?;
    drop(w);
    if taken.rows_affected() == 0 {
        return Ok(());
    }
    app.runners.send(&row, Command::Said { text: sent, message, steer: false }).await;
    Ok(())
}

/// Takes up the tries kept over a restart, each at its time.
pub async fn rearm(app: Arc<App>) {
    let rows: Vec<(String, i64)> = match sqlx::query_as("SELECT chat, next_at FROM outage_retries WHERE next_at > 0").fetch_all(&app.hub.read).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!("cannot read the kept tries of failed turns: {e:#}");
            return;
        }
    };
    for (chat, at) in rows {
        tokio::spawn(fire(app.clone(), chat, at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tries_come_after_two_fifteen_thirty_minutes_then_every_hour() {
        let got: Vec<i64> = (0..6).map(minutes_before).collect();
        assert_eq!(got, [2, 15, 30, 60, 60, 60]);
        assert!(passes(Kind::Network) && passes(Kind::Overloaded) && !passes(Kind::Limit) && !passes(Kind::Auth));
    }
}
