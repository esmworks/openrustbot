//! A restart cuts a person's turn between two steps, and the next start goes on with it by itself.
//!
//! Once the server is told to stop it waits for the turns running to end (`wait_for_turns`), while people's new words
//! wait behind it. A turn a person's message started need not hold that up: right after one of its steps ends, with no
//! other open, it is cut there, written down here, and the drain no longer waits on it. No step was half run, so the
//! next start goes on with it, once, as the person's Continue would, carrying the ask-key mark of the words that
//! started it.
//!
//! Only engines that tell of a step before they run it are cut this way: there the server knows no step began after
//! the one that ended. Any other turn ends as before, by itself or cut when the wait is over, and the person
//! continues it.

use crate::App;
use crate::hub::ChatRow;
use std::sync::{Arc, PoisonError};

/// Engines that report a step as it begins, before it runs: Claude Code as the model starts writing the call, Codex as
/// the item starts. An agent over ACP may tell of a step only once it is over.
const TELLS_FIRST: &[&str] = &["claude", "codex", "script"];
/// A cut turn older than this is not gone on with: the person has moved on.
const KEPT_MS: i64 = 3_600_000;

/// Right after a step of the chat's running turn ended with no other open: cuts the turn there when the server is
/// stopping and it may go on after the start. True when it was cut; the runner then closes its agent.
pub async fn cut(app: &App, chat: &ChatRow) -> bool {
    if !*app.draining.borrow()
        || !app.runners.started_by_person(&chat.id)
        || chat.guest.is_some()
        || chat.group
        || !TELLS_FIRST.contains(&chat.engine.as_str())
        || !matches!(crate::routine_trials::look_of_chat(app, &chat.id).await, Ok(None))
        || crate::routine_outside::holds(app, &chat.id).await
    {
        return false;
    }
    let Some(turn) = app.hub.running_turn(&chat.id).await else { return false };
    if let Err(e) = app.hub.save_live(&chat.id).await {
        tracing::warn!(chat = chat.id, "cannot save a turn to cut for the restart: {e:#}");
        return false;
    }
    let kept = sqlx::query(
        "INSERT INTO turns_to_resume (chat, turn, asked, cut_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(chat) DO UPDATE SET turn = excluded.turn, asked = excluded.asked, cut_at = excluded.cut_at",
    )
    .bind(&chat.id)
    .bind(&turn)
    .bind(app.runners.asked(&chat.id))
    .bind(crate::now_ms())
    .execute(&mut *app.hub.writer().await)
    .await;
    if let Err(e) = kept {
        tracing::warn!(chat = chat.id, "cannot write down a turn to go on with after the restart: {e:#}");
        return false;
    }
    tracing::info!(chat = chat.id, turn, "cut a turn between two steps; it goes on after the restart");
    true
}

/// The SQL condition that keeps a running turn the drain waits on: not one cut to go on after the restart.
pub const WAITED_ON: &str = "id NOT IN (SELECT turn FROM turns_to_resume)";

/// At start, once the turns the last run left are closed: goes on with each turn it cut, once. A turn is taken off the
/// list before it goes on, so a start that fails while going on does not go on with it again. Not where the person
/// wrote since (the start answers that instead), nor for a bot paused since.
pub async fn resume(app: Arc<App>) {
    let cut: Vec<(String, String, bool, i64)> = match sqlx::query_as("DELETE FROM turns_to_resume RETURNING chat, turn, asked, cut_at")
        .fetch_all(&mut *app.hub.writer().await)
        .await
    {
        Ok(rows) => rows,
        Err(e) => return tracing::error!("cannot read the turns to go on with: {e:#}"),
    };
    for (id, turn, asked, cut_at) in cut {
        let Ok(Some(chat)) = app.hub.chat(&id).await else { continue };
        if crate::now_ms() - cut_at > KEPT_MS || chat.bot.paused == Some(true) || chat.guest.is_some() {
            continue;
        }
        if !matches!(app.hub.unanswered_since(&id, 0).await, Ok(w) if w.is_empty()) {
            continue;
        }
        if asked {
            app.runners.last_asked.lock().unwrap_or_else(PoisonError::into_inner).insert(id.clone());
        }
        tracing::info!(chat = id, turn, "going on with a turn the restart cut");
        app.runners.send(&chat, crate::runner::Command::Continue).await;
    }
}
