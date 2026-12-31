//! A restart cuts a person's turn between two steps, and the next start goes on with it by itself.
//!
//! Once the server is told to stop it waits for the turns running to end (`wait_for_turns`), while people's new words
//! wait behind it. A turn a person's message started need not hold that up: once one of its steps has ended with no
//! other open and the agent's next words or thought have come before any step began, it is cut there, written down
//! here, and the drain no longer waits on it. No step was half run, so the next start goes on with it, once, as the
//! person's Continue would, carrying the ask-key mark of the words that started it. The person's Stop in between ends
//! it for good.
//!
//! Only engines that tell of a step before they run it are cut this way: there the server knows no step began after
//! the one that ended. Any other turn ends as before, by itself or cut when the wait is over, and the person
//! continues it.

use crate::App;
use crate::hub::ChatRow;
use engine::{Driver, End, Event};
use std::collections::HashSet;
use std::sync::Arc;

/// Engines that report a step as it begins, before it runs: Claude Code as the model starts writing the call, Codex as
/// the item starts. An agent over ACP may tell of a step only once it is over.
const TELLS_FIRST: &[&str] = &["claude", "codex", "script"];
/// A cut turn older than this is not gone on with: the person has moved on.
const KEPT_MS: i64 = 3_600_000;

/// Where a turn may be cut: its open steps as the engine tells them, and whether the agent went on to words or a
/// thought after its last step ended with none other open. Cut on those words, not on the step's end: an engine may
/// begin its next step at once, and its start may not be read yet.
#[derive(Default)]
pub struct Boundary {
    ended: bool,
    due: bool,
}

impl Boundary {
    /// Takes an event of the running turn, keeping `open` (the steps begun and not ended) with it.
    pub fn see(&mut self, event: Option<&Event>, open: &mut HashSet<String>) {
        match event {
            Some(Event::ToolStarted { id, .. }) => {
                open.insert(id.clone());
                self.ended = false;
            }
            Some(Event::ToolEnded { id, .. }) => self.ended = open.remove(id) && open.is_empty(),
            Some(Event::Text(_) | Event::Thought(_)) if self.ended => (self.ended, self.due) = (false, true),
            _ => {}
        }
    }

    /// Whether the turn just reached a place it may be cut; asked once for each.
    pub fn due(&mut self) -> bool {
        std::mem::take(&mut self.due)
    }
}

/// At a [`Boundary`] of the chat's running turn: cuts the turn there when the server is stopping and it may go on
/// after the start. True when it was cut, and its agent closed. Not when a step began that the runner has not read
/// yet: the agent may have gone on to it while the words before it were read.
///
/// The cut is written down unsettled, which the drain still waits on, and settled only once the agent is closed: a
/// drain that let the turn go as soon as it was written down could end, and the server stop, before the look for a
/// begun step, and the next start would go on with a turn whose step was cut half run.
pub async fn cut(app: &App, chat: &ChatRow, driver: &mut Driver) -> bool {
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
    let marks = app.runners.marks(&chat.id);
    let kept = sqlx::query(
        "INSERT INTO turns_to_resume (chat, turn, asked, shared, cut_at, settled) VALUES (?, ?, ?, ?, ?, 0)
         ON CONFLICT(chat) DO UPDATE SET turn = excluded.turn, asked = excluded.asked, shared = excluded.shared, cut_at = excluded.cut_at, settled = 0",
    )
    .bind(&chat.id)
    .bind(&turn)
    .bind(marks.asked)
    .bind(marks.shared)
    .bind(crate::now_ms())
    .execute(&mut *app.hub.writer().await)
    .await;
    if let Err(e) = kept {
        tracing::warn!(chat = chat.id, "cannot write down a turn to go on with after the restart: {e:#}");
        return false;
    }
    // Looked at last, right before the agent is closed, as writing waits for the database while the agent goes on.
    if driver.step_begun_unread().await {
        let _ = sqlx::query("DELETE FROM turns_to_resume WHERE chat = ? AND turn = ?").bind(&chat.id).bind(&turn).execute(&mut *app.hub.writer().await).await;
        return false;
    }
    driver.close().await;
    // Unsettled, the drain keeps waiting until the wait is over, and the person continues the turn after the start.
    let settled = sqlx::query("UPDATE turns_to_resume SET settled = 1 WHERE chat = ? AND turn = ?").bind(&chat.id).bind(&turn).execute(&mut *app.hub.writer().await).await;
    if let Err(e) = settled {
        tracing::warn!(chat = chat.id, "cannot settle a turn cut for the restart: {e:#}");
        return true;
    }
    tracing::info!(chat = chat.id, turn, "cut a turn between two steps; it goes on after the restart");
    true
}

/// The person stopped the chat's turn: one cut for the restart ends there, stopped, and does not go on after it.
pub async fn stopped(app: &App, chat: &str) {
    let cut: Option<String> = sqlx::query_scalar("DELETE FROM turns_to_resume WHERE chat = ? RETURNING turn").bind(chat).fetch_optional(&mut *app.hub.writer().await).await.ok().flatten();
    if cut.is_some()
        && app.hub.running_turn(chat).await.is_some()
        && let Err(e) = app.hub.end_turn(chat, &End::Stopped).await
    {
        tracing::warn!(chat, "cannot end a turn cut for the restart that the person stopped: {e:#}");
    }
}

/// The SQL condition that keeps a running turn the drain waits on: not one cut, and settled, to go on after the restart.
pub const WAITED_ON: &str = "id NOT IN (SELECT turn FROM turns_to_resume WHERE settled = 1)";

/// At start, once the turns the last run left are closed: goes on with each turn it cut, once. A turn is taken off the
/// list before it goes on, so a start that fails while going on does not go on with it again. Not where the person
/// wrote since (the start answers that instead), nor for a bot paused since, nor for a cut never settled: a step may
/// have begun after it. The chats whose turn goes on.
pub async fn resume(app: Arc<App>) -> HashSet<String> {
    let cut: Vec<(String, String, bool, bool, i64, bool)> = match sqlx::query_as("DELETE FROM turns_to_resume RETURNING chat, turn, asked, shared, cut_at, settled")
        .fetch_all(&mut *app.hub.writer().await)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!("cannot read the turns to go on with: {e:#}");
            return HashSet::new();
        }
    };
    let mut resumed = HashSet::new();
    for (id, turn, asked, shared, cut_at, settled) in cut {
        let Ok(Some(chat)) = app.hub.chat(&id).await else { continue };
        if !settled || crate::now_ms() - cut_at > KEPT_MS || chat.bot.paused == Some(true) || chat.guest.is_some() {
            continue;
        }
        if !matches!(app.hub.unanswered_since(&id, 0).await, Ok(w) if w.is_empty()) {
            continue;
        }
        app.runners.mark_last(&id, crate::turn_info::Marks { asked, shared });
        tracing::info!(chat = id, turn, "going on with a turn the restart cut");
        app.runners.send(&chat, crate::runner::Command::Continue).await;
        resumed.insert(id);
    }
    resumed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(id: &str) -> Event {
        Event::ToolStarted { id: id.into(), name: "Bash".into() }
    }

    fn ended(id: &str) -> Event {
        Event::ToolEnded { id: id.into(), failed: false }
    }

    #[test]
    fn a_boundary_is_words_after_the_last_open_step_ended_and_before_another_began() {
        let (mut b, mut open) = (Boundary::default(), HashSet::new());
        let mut see = |b: &mut Boundary, e: Event| b.see(Some(&e), &mut open);
        for e in [started("a"), started("b"), ended("a"), Event::Text("x".into())] {
            see(&mut b, e);
        }
        assert!(!b.due(), "a step is still open");
        for e in [ended("b"), started("c"), Event::Text("x".into())] {
            see(&mut b, e);
        }
        assert!(!b.due(), "the next step began before the words");
        for e in [ended("c"), Event::Thought("x".into())] {
            see(&mut b, e);
        }
        assert!(b.due());
        assert!(!b.due(), "once");
    }
}
