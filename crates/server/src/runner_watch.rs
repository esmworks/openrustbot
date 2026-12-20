//! What keeps a chat's runner from being left stuck or heavy: a turn that sends nothing for long is stopped, a runner
//! that failed has its turn ended, words a stopped server left unanswered are answered when it starts, and agents
//! left open without a turn are kept to a number.

use crate::App;
use crate::runner::{Command, Runners};
use engine::End;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Agents open without a turn, at most: each holds a few hundred megabytes, and a server with many bots would keep
/// one per chat talked in during the idle time.
pub(crate) const IDLE_OPEN_MAX: usize = 6;

/// How long a turn may send nothing before it is stopped: long past a slow answer, short of a turn left hung all
/// night.
pub(crate) const STALL: Duration = Duration::from_secs(15 * 60);

impl Runners {
    /// Notes whether `chat`'s agent is open with no turn; when a turn starts, closes the agent idle longest past the
    /// limit.
    pub(crate) async fn note_idle(&self, chat: &str, idle_open: bool) {
        let release = {
            let mut idle = self.idle.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if idle_open {
                idle.entry(chat.to_owned()).or_insert_with(std::time::Instant::now);
                None
            } else {
                idle.remove(chat);
                let max = self.idle_open_max.load(std::sync::atomic::Ordering::Relaxed);
                (idle.len() > max).then(|| idle.iter().min_by_key(|(_, since)| **since).map(|(c, _)| c.clone())).flatten()
            }
        };
        if let Some(oldest) = release {
            self.idle.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&oldest);
            if let Some((tx, task)) = self.map.lock().await.get(&oldest)
                && !task.is_finished()
            {
                let _ = tx.send(Command::Release);
            }
        }
    }

}

/// How far back words a stopped server left unanswered are still answered when it starts again; older ones would
/// come as a surprise.
const UNANSWERED_FOR: i64 = 24 * 60 * 60 * 1000;

/// Gives each chat what people wrote in it that the server had not answered when it stopped: the words waited behind
/// a turn, and live only in the runner's queue. A paused bot keeps its words until it is resumed.
pub(crate) async fn answer_left_unanswered(app: Arc<App>) {
    let since = crate::now_ms() - UNANSWERED_FOR;
    let chats: Vec<String> = match sqlx::query_scalar(
        "SELECT c.id FROM chats c WHERE c.group_chat = 0 AND EXISTS (
           SELECT 1 FROM messages m WHERE m.chat = c.id AND m.author_kind = 'person' AND m.created_at >= ?
             AND m.created_at > COALESCE((SELECT MAX(created_at) FROM messages WHERE chat = c.id AND author_kind = 'bot' AND status != 'interrupted'), 0))",
    )
    .bind(since)
    .fetch_all(&app.hub.read)
    .await
    {
        Ok(chats) => chats,
        Err(e) => return tracing::error!("cannot find the words left unanswered: {e:#}"),
    };
    for id in chats {
        let Ok(Some(chat)) = app.hub.chat(&id).await else { continue };
        if chat.bot.paused == Some(true) {
            continue;
        }
        tracing::info!(chat = id, "answering what was written before the server stopped");
        if let Err(e) = crate::bot_chats_follow::hand_held_words(&app, &chat, since).await {
            tracing::error!(chat = id, "cannot hand over the words left unanswered: {e:#}");
        }
    }
}

/// Runs a chat's runner, and ends the turn it ran if it panicked: the turn would show as running until the server
/// started again, and the next message starts a runner anew.
pub(crate) async fn supervised(app: Arc<App>, chat: String, run: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {
    let Err(e) = tokio::spawn(run).await else { return };
    if !e.is_panic() {
        return;
    }
    tracing::error!(chat, "a chat's runner failed: {e}");
    app.runners.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&chat);
    if app.hub.running_turn(&chat).await.is_some()
        && let Err(e) = app.hub.end_turn(&chat, &End::Failed("Something went wrong in the server, and the turn was stopped.".into())).await
    {
        tracing::error!(chat, "cannot end the turn of a runner that failed: {e:#}");
        crate::runner::save_ends_later(&app);
    }
}

/// How long a turn may send nothing: longer while a tool call is open, since a command or a page may take a while.
pub(crate) fn stall_limit(app: &App, tool_open: bool) -> Duration {
    let base = Duration::from_secs(app.runners.stall_secs.load(std::sync::atomic::Ordering::Relaxed));
    if tool_open { base * 4 } else { base }
}

/// `limit` in words for the person.
pub(crate) fn how_long(limit: Duration) -> String {
    match limit.as_secs() {
        s if s >= 120 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

/// Whether the chat's turn waits on the person (a card to answer) or on another bot's answer.
pub(crate) async fn waits_on_someone(app: &App, chat: &str) -> bool {
    if app.runners.waits.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(chat) {
        return true;
    }
    if crate::second_yes::waits(chat) {
        return true;
    }
    let pending: Result<Option<i64>, _> = sqlx::query_scalar("SELECT 1 FROM cards WHERE chat = ? AND state = 'pending' LIMIT 1").bind(chat).fetch_optional(&app.hub.read).await;
    // When it cannot be told, the turn is given the benefit of the doubt.
    pending.map_or(true, |p| p.is_some())
}

/// How many times in a row the same step may fail before the turn is stopped: an agent retrying an unchanged call
/// rarely gets another answer, and each try spends the person's tokens.
pub(crate) const FAILURE_STOP: u32 = 5;

/// The same tool call failing back to back, counted across a turn. A step that works, or another step, starts the
/// count again. Only a call started after the last counted failure had ended counts again: calls the agent sent
/// together, before it could read any of their answers, are one try, not a retry of each other.
#[derive(Default)]
pub(crate) struct FailStreak {
    /// Each running call's step and how many calls had failed when it started.
    open: HashMap<String, (String, u64)>,
    last: Option<String>,
    count: u32,
    /// Calls that have failed so far in the turn.
    failed: u64,
    /// `failed` when the last counted failure ended; a call started before then was sent alongside it.
    counted_at: u64,
}

impl FailStreak {
    /// Notes an event; gives the step that has now failed `FAILURE_STOP` times in a row.
    pub(crate) fn see(&mut self, event: &engine::Event) -> Option<String> {
        use engine::Event;
        match event {
            Event::ToolStarted { id, name } => {
                self.open.insert(id.clone(), (name.clone(), self.failed));
            }
            Event::ToolTitled { id, title } => {
                if let Some((name, _)) = self.open.get_mut(id) {
                    *name = format!("{} {title}", name.split_once(' ').map_or(name.as_str(), |(n, _)| n));
                }
            }
            Event::ToolEnded { id, failed } => {
                let (step, started_at) = self.open.remove(id)?;
                if !failed {
                    (self.last, self.count) = (None, 0);
                    return None;
                }
                self.failed += 1;
                let same = self.last.as_deref() == Some(step.as_str());
                if same && started_at < self.counted_at {
                    return None;
                }
                self.count = if same { self.count + 1 } else { 1 };
                self.last = Some(step.clone());
                self.counted_at = self.failed;
                if self.count == FAILURE_STOP {
                    return Some(step);
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_step_failing_again_and_again_is_named_once_at_the_limit() {
        use engine::Event;
        let mut streak = FailStreak::default();
        let mut run = |id: &str, title: &str, failed: bool| {
            streak.see(&Event::ToolStarted { id: id.into(), name: "Bash".into() });
            streak.see(&Event::ToolTitled { id: id.into(), title: title.into() });
            streak.see(&Event::ToolEnded { id: id.into(), failed })
        };
        for i in 0..4 {
            assert_eq!(run(&format!("a{i}"), "make test", true), None);
        }
        // Another step in between starts the count again.
        assert_eq!(run("b", "make lint", true), None);
        for i in 0..4 {
            assert_eq!(run(&format!("c{i}"), "make test", true), None);
        }
        assert_eq!(run("c4", "make test", true).as_deref(), Some("Bash make test"));
        assert_eq!(run("c5", "make test", true), None);
        assert_eq!(run("d", "make test", false), None);
    }

    #[test]
    fn calls_sent_together_fail_as_one_try() {
        use engine::Event;
        let mut streak = FailStreak::default();
        let start = |streak: &mut FailStreak, id: &str| streak.see(&Event::ToolStarted { id: id.into(), name: "query".into() });
        let end = |streak: &mut FailStreak, id: &str| streak.see(&Event::ToolEnded { id: id.into(), failed: true });
        // Six calls sent at once, each with the same wrong filter: the agent has read none of the answers yet.
        for i in 0..6 {
            start(&mut streak, &format!("a{i}"));
        }
        for i in 0..6 {
            assert_eq!(end(&mut streak, &format!("a{i}")), None);
        }
        // Tries made after reading the failures count, one each.
        for i in 0..3 {
            start(&mut streak, &format!("b{i}"));
            assert_eq!(end(&mut streak, &format!("b{i}")), None);
        }
        start(&mut streak, "b3");
        assert_eq!(end(&mut streak, "b3").as_deref(), Some("query"));
    }

    #[tokio::test]
    async fn past_the_limit_the_agent_idle_longest_is_closed() {
        let runners = Runners::new(std::sync::Weak::new());
        runners.idle_open_max.store(1, std::sync::atomic::Ordering::Relaxed);
        runners.note_idle("a", true).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        runners.note_idle("b", true).await;
        // Two idle are past one: the next turn to start closes the older.
        runners.note_idle("c", false).await;
        let idle: Vec<String> = runners.idle.lock().unwrap().keys().cloned().collect();
        assert_eq!(idle, vec!["b".to_owned()]);
    }
}
