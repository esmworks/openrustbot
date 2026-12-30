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

/// How long an agent stays open without a turn while the computer runs low on memory: long enough for a person to read
/// an answer and write the next message, since starting the agent again takes work of its own.
pub(crate) const LOW_MEMORY_IDLE: Duration = Duration::from_secs(2 * 60);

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
            self.release(&oldest).await;
        }
    }

    /// Closes the agents open without a turn for `unused` or longer.
    pub(crate) async fn close_idle(&self, unused: Duration) {
        let left: Vec<String> = {
            let idle = self.idle.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            idle.iter().filter(|(_, since)| since.elapsed() >= unused).map(|(chat, _)| chat.clone()).collect()
        };
        for chat in left {
            self.release(&chat).await;
        }
    }

    /// Asks `chat`'s runner to close its agent; one that started a turn meanwhile keeps it.
    async fn release(&self, chat: &str) {
        self.idle.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat);
        if let Some((tx, task)) = self.map.lock().await.get(chat)
            && !task.is_finished()
        {
            let _ = tx.send(Command::Release);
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
    let ended = tokio::spawn(run).await;
    app.waiting_messages.over(&app, &chat);
    app.long_calls.turn_ended(&chat);
    let Err(e) = ended else { return };
    if !e.is_panic() {
        return;
    }
    tracing::error!(chat, "a chat's runner failed: {e}");
    app.runners.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&chat);
    if app.hub.running_turn(&chat).await.is_some()
        && let Err(e) = app.hub.end_turn(&chat, &End::Failed("Something went wrong in the server, and the turn was stopped.".into())).await
    {
        tracing::error!(chat, "cannot end the turn of a runner that failed: {e:#}");
        crate::runner_ends::save_ends_later(&app);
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

/// How many times in a row the same step may fail with the same input before the turn is stopped: an agent retrying an
/// unchanged call rarely gets another answer, and each try spends the person's tokens.
pub(crate) const FAILURE_STOP: u32 = 5;

/// How many times in a row the same step may fail whatever its input: an agent that changes what it asks is reading the
/// errors and may yet get there, so it is given longer, but not for ever when the tool itself does not work.
pub(crate) const FAILURE_STOP_CHANGED: u32 = 12;

/// How many failures in a row of the same step earn the agent a word to try another way, before the stop: by then it
/// has seen the same answer more than once, and a nudge spends less than two more tries.
pub(crate) const FAILURE_HINT: u32 = 3;

/// How much of a step's error is carried into the hint and the stop: its end, where a command says what went wrong,
/// is kept, and the rest left in the step itself, so a long log does not fill the message.
const ERROR_KEPT: usize = 300;

/// The same tool call failing back to back, counted across a turn. A step that works, or another step, starts the
/// count again. Only a call started after the last counted failure had ended counts again: calls the agent sent
/// together, before it could read any of their answers, are one try, not a retry of each other.
#[derive(Default)]
pub(crate) struct FailStreak {
    open: HashMap<String, OpenCall>,
    last: Option<String>,
    count: u32,
    /// What the last counted failure was asked, and how many in a row were asked the same. An input the engine does
    /// not tell reads the same as another it does not tell.
    last_asked: Option<u64>,
    unchanged: u32,
    /// Calls that have failed so far in the turn.
    failed: u64,
    /// `failed` when the last counted failure ended; a call started before then was sent alongside it.
    counted_at: u64,
    /// What each running call's engine said went wrong, told just before it ends; not every engine tells it.
    errors: HashMap<String, String>,
    /// The end of what the last counted failure said went wrong, scrubbed of secrets.
    last_error: Option<String>,
    /// The same call working again and again.
    repeats: crate::repeat_watch::Repeats,
}

/// A running call.
struct OpenCall {
    step: String,
    /// How many calls had failed when it started.
    started_at: u64,
    /// The digest of its input, when the engine tells it.
    asked: Option<u64>,
}

/// What the run of failures, or of the same call working again and again, calls for now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Streak {
    /// Tell the agent this way does not work, with the text to send into its turn.
    Hint(String),
    /// Stop the turn, with why, to end it with.
    Stop(String),
}

impl FailStreak {
    /// Notes an event; gives the hint when the same step has failed `FAILURE_HINT` times in a row, and the stop when
    /// it has failed `FAILURE_STOP` times with the same input or `FAILURE_STOP_CHANGED` times with any.
    pub(crate) fn see(&mut self, event: &engine::Event) -> Option<Streak> {
        use engine::Event;
        match event {
            Event::ToolStarted { id, name } => {
                self.repeats.started(id, name);
                self.open.insert(id.clone(), OpenCall { step: name.clone(), started_at: self.failed, asked: None });
            }
            Event::ToolAsked { id, digest, .. } => {
                self.repeats.asked(id, *digest);
                if let Some(call) = self.open.get_mut(id) {
                    call.asked = Some(*digest);
                }
            }
            Event::ToolError { id, error } => {
                self.errors.insert(id.clone(), error.clone());
            }
            Event::ToolTitled { id, title } => {
                if let Some(OpenCall { step, .. }) = self.open.get_mut(id) {
                    *step = format!("{} {title}", step.split_once(' ').map_or(step.as_str(), |(n, _)| n));
                }
            }
            Event::ToolEnded { id, failed } => {
                let error = self.errors.remove(id);
                let again = self.repeats.ended(id, *failed);
                let OpenCall { step, started_at, asked } = self.open.remove(id)?;
                if !failed {
                    (self.last, self.count, self.last_error) = (None, 0, None);
                    return again.map(Streak::Hint);
                }
                self.failed += 1;
                let same = self.last.as_deref() == Some(step.as_str());
                if same && started_at < self.counted_at {
                    return None;
                }
                self.count = if same { self.count + 1 } else { 1 };
                self.unchanged = if same && self.last_asked == asked { self.unchanged + 1 } else { 1 };
                self.last_asked = asked;
                self.last = Some(step.clone());
                self.counted_at = self.failed;
                self.last_error = error.as_deref().map(shortened).filter(|e| !e.is_empty());
                let said = self.last_error.as_deref().map(|e| format!(" The last error was:\n{e}")).unwrap_or_default();
                if self.count == FAILURE_HINT {
                    return Some(Streak::Hint(format!(
                        "The same step ({step}) has failed {FAILURE_HINT} times in a row, and trying it again unchanged is unlikely to work: this way does not work, so try another way or another tool.{said}"
                    )));
                }
                if self.unchanged == FAILURE_STOP || self.count == FAILURE_STOP_CHANGED {
                    return Some(Streak::Stop(format!(
                        "The same step ({step}) failed {} times in a row, so the turn was stopped. Say what to do differently to carry on.{said}",
                        self.count
                    )));
                }
            }
            _ => {}
        }
        None
    }
}

/// Does what `streak` calls for in `chat`'s running turn; gives why the turn is stopped, to end it with, when it is.
/// The hint is taken up when the step the agent is on ends; an agent that cannot take words mid-turn goes on to the
/// stop as before.
pub(crate) async fn act_on(chat: &str, driver: &mut engine::Driver, streak: Option<Streak>) -> Option<String> {
    match streak? {
        Streak::Hint(hint) => {
            let told = driver.steer(&hint);
            tracing::info!(chat, told, "the same step keeps failing or repeating; the agent is told so");
            None
        }
        Streak::Stop(why) => {
            tracing::warn!(chat, "the same step kept failing; stopping the turn");
            if let Err(e) = driver.stop().await {
                tracing::warn!(chat, "stop failed: {e:#}");
            }
            Some(why)
        }
    }
}

/// The end of `error`, at most `ERROR_KEPT` characters, with secrets taken out first so a cut cannot leave half of one.
fn shortened(error: &str) -> String {
    let error = crate::canary::scrub(error);
    let error = error.trim();
    let count = error.chars().count();
    if count <= ERROR_KEPT {
        return error.to_owned();
    }
    let tail: String = error.chars().skip(count - ERROR_KEPT).collect();
    format!("…{}", tail.trim_start())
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
            streak.see(&Event::ToolEnded { id: id.into(), failed }).filter(|s| matches!(s, Streak::Stop(_)))
        };
        for i in 0..4 {
            assert_eq!(run(&format!("a{i}"), "make test", true), None);
        }
        // Another step in between starts the count again.
        assert_eq!(run("b", "make lint", true), None);
        for i in 0..4 {
            assert_eq!(run(&format!("c{i}"), "make test", true), None);
        }
        assert!(matches!(run("c4", "make test", true), Some(Streak::Stop(why)) if why.contains("(Bash make test) failed 5 times")));
        assert_eq!(run("c5", "make test", true), None);
        assert_eq!(run("d", "make test", false), None);
    }

    #[test]
    fn calls_sent_together_fail_as_one_try() {
        use engine::Event;
        let mut streak = FailStreak::default();
        let start = |streak: &mut FailStreak, id: &str| streak.see(&Event::ToolStarted { id: id.into(), name: "query".into() });
        let end = |streak: &mut FailStreak, id: &str| streak.see(&Event::ToolEnded { id: id.into(), failed: true }).filter(|s| matches!(s, Streak::Stop(_)));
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
        assert!(matches!(end(&mut streak, "b3"), Some(Streak::Stop(why)) if why.contains("(query)")));
    }

    /// The number of the failing `run_tool` call, of `calls` made one after another, that stops the turn. Each call
    /// is the tool it runs and the digest of what it asks.
    fn stopped_at(calls: impl IntoIterator<Item = (&'static str, u64)>) -> Option<usize> {
        use engine::Event;
        let mut streak = FailStreak::default();
        calls.into_iter().position(|(runs, digest)| {
            let id = "a".to_owned();
            streak.see(&Event::ToolStarted { id: id.clone(), name: "mcp__crm__run_tool".into() });
            streak.see(&Event::ToolTitled { id: id.clone(), title: runs.into() });
            streak.see(&Event::ToolAsked { id: id.clone(), digest, command: None });
            matches!(streak.see(&Event::ToolEnded { id, failed: true }), Some(Streak::Stop(_)))
        }).map(|at| at + 1)
    }

    #[test]
    fn an_agent_that_changes_what_it_asks_is_given_longer_than_one_that_does_not() {
        assert_eq!(stopped_at((0..20).map(|_| ("searchQuotes", 1))), Some(5));
        assert_eq!(stopped_at((0..20).map(|i| ("searchQuotes", i))), Some(12));
        // Two inputs tried in turn are no way out of the limit.
        assert_eq!(stopped_at((0..20).map(|i| ("searchQuotes", i % 2))), Some(12));
    }

    #[test]
    fn different_tools_run_by_name_are_different_steps() {
        assert_eq!(stopped_at((0..20).map(|i| (if i % 2 == 0 { "searchQuotes" } else { "searchOrders" }, i))), None);
    }

    /// Runs one failing `make test` call through `streak`, saying `error` before it ends when there is one.
    fn fail(streak: &mut FailStreak, id: &str, error: Option<&str>) -> Option<Streak> {
        use engine::Event;
        streak.see(&Event::ToolStarted { id: id.into(), name: "Bash".into() });
        streak.see(&Event::ToolTitled { id: id.into(), title: "make test".into() });
        if let Some(error) = error {
            streak.see(&Event::ToolError { id: id.into(), error: error.into() });
        }
        streak.see(&Event::ToolEnded { id: id.into(), failed: true })
    }

    #[test]
    fn before_the_stop_the_agent_is_told_once_to_try_another_way_with_the_last_error() {
        let mut streak = FailStreak::default();
        let error = Some("make: *** [test] Error 1");
        assert_eq!(fail(&mut streak, "a0", error), None);
        assert_eq!(fail(&mut streak, "a1", error), None);
        let Some(Streak::Hint(hint)) = fail(&mut streak, "a2", error) else { panic!("no hint at the third failure") };
        assert!(hint.contains("(Bash make test) has failed 3 times in a row"), "{hint}");
        assert!(hint.contains("try another way or another tool"), "{hint}");
        assert!(hint.ends_with("The last error was:\nmake: *** [test] Error 1"), "{hint}");
        assert_eq!(fail(&mut streak, "a3", error), None);
        let Some(Streak::Stop(why)) = fail(&mut streak, "a4", error) else { panic!("no stop at the fifth failure") };
        assert!(why.contains("failed 5 times in a row") && why.ends_with("The last error was:\nmake: *** [test] Error 1"), "{why}");
    }

    #[test]
    fn a_step_with_no_error_told_is_stopped_without_one() {
        let mut streak = FailStreak::default();
        for i in 0..2 {
            fail(&mut streak, &format!("a{i}"), None);
        }
        let Some(Streak::Hint(hint)) = fail(&mut streak, "a2", None) else { panic!("no hint") };
        assert!(!hint.contains("The last error was"), "{hint}");
        fail(&mut streak, "a3", None);
        let Some(Streak::Stop(why)) = fail(&mut streak, "a4", None) else { panic!("no stop") };
        assert!(why.ends_with("Say what to do differently to carry on."), "{why}");
    }

    #[test]
    fn a_long_error_is_cut_to_its_end() {
        let mut streak = FailStreak::default();
        let long = format!("{}\nerror: the real reason", "noise line\n".repeat(200));
        for i in 0..4 {
            fail(&mut streak, &format!("a{i}"), Some(&long));
        }
        let Some(Streak::Stop(why)) = fail(&mut streak, "a4", Some(&long)) else { panic!("no stop") };
        let (_, said) = why.split_once("The last error was:\n").expect("the error is told");
        assert!(said.starts_with('…') && said.ends_with("error: the real reason"), "{said}");
        assert!(said.chars().count() <= ERROR_KEPT + 1, "{}", said.chars().count());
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

    #[tokio::test]
    async fn short_of_memory_only_the_agents_left_alone_long_enough_are_closed() {
        let runners = Runners::new(std::sync::Weak::new());
        runners.note_idle("read", true).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        runners.note_idle("just answered", true).await;
        runners.close_idle(Duration::from_millis(50)).await;
        let idle: Vec<String> = runners.idle.lock().unwrap().keys().cloned().collect();
        assert_eq!(idle, vec!["just answered".to_owned()]);
    }
}
