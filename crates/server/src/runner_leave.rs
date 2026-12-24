//! Ends the runner of a chat nobody uses. A server gets a chat for each thread, task and routine, and one more each
//! time a person opens one, and a runner that stayed after its agent closed would keep its memory until the server
//! stopped. Nothing is lost with it: what a new runner needs is in the database, as after a restart, and a runner that
//! holds more than that stays.

use crate::runner::{Command, Runners};
use engine::Driver;
use tokio::sync::mpsc::UnboundedReceiver;

/// Whether the agent's session exists and the server has to know so to open it again, for a session it has not saved
/// as started: Claude refuses to start one that is there. The other agents find theirs by themselves.
pub(crate) fn only_here(driver: &Driver) -> bool {
    matches!(driver, Driver::Claude(_)) && driver.session_started()
}

impl Runners {
    /// Takes the chat's runner, whose commands come from `rx`, out of the map, unless a command waits for it. Commands
    /// are sent under the map's lock, so none can come between the look and the leaving; the next one starts a runner.
    pub(crate) async fn leave(&self, chat: &str, rx: &mut UnboundedReceiver<Command>) -> bool {
        let mut map = self.map.lock().await;
        if !rx.is_empty() {
            return false;
        }
        rx.close();
        // The chat's entry is another runner's when this one is being closed while the chat got a new one.
        if map.get(chat).is_some_and(|(tx, _)| tx.is_closed()) {
            map.remove(chat);
        }
        drop(map);
        self.forget_last_turn(chat);
        tracing::debug!(chat, "a chat at rest let its runner go");
        true
    }

    /// Whether a runner is kept for the chat.
    #[doc(hidden)]
    pub async fn has_runner(&self, chat: &str) -> bool {
        self.map.lock().await.contains_key(chat)
    }

    /// Forgets a chat that was deleted.
    pub(crate) fn forget(&self, chat: &str) {
        self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat);
        self.asked_held.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat);
    }

    /// Lets go of what the chat's last turn left for work that came after it: with the agent closed, none is left. Its
    /// marks stay, as a person may still have the turn continued.
    fn forget_last_turn(&self, chat: &str) {
        let mut last = self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.get(chat).is_some_and(|t| t.marks == crate::turn_info::Marks::default()) {
            last.remove(chat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    async fn with_runner(runners: &Runners, chat: &str) -> mpsc::UnboundedReceiver<Command> {
        let (tx, rx) = mpsc::unbounded_channel();
        runners.map.lock().await.insert(chat.into(), (tx, tokio::spawn(std::future::pending())));
        rx
    }

    #[tokio::test]
    async fn a_runner_a_command_waits_for_does_not_leave() {
        let runners = Runners::new(std::sync::Weak::new());
        let mut rx = with_runner(&runners, "a").await;
        runners.tell("a", Command::Continue).await;
        assert!(!runners.leave("a", &mut rx).await);
        assert!(matches!(rx.recv().await, Some(Command::Continue)), "the command is still there to be taken");
        assert!(runners.leave("a", &mut rx).await);
        assert!(!runners.has_runner("a").await);
    }

    #[tokio::test]
    async fn a_runner_that_leaves_late_does_not_take_the_chats_new_one_with_it() {
        let runners = Runners::new(std::sync::Weak::new());
        let mut old = with_runner(&runners, "a").await;
        let mut new = with_runner(&runners, "a").await;
        assert!(runners.leave("a", &mut old).await);
        assert!(runners.has_runner("a").await);
        runners.tell("a", Command::Stop).await;
        assert!(matches!(new.recv().await, Some(Command::Stop)));
    }

    #[tokio::test]
    async fn a_chats_last_turn_is_forgotten_with_its_runner_but_not_its_marks() {
        let runners = Runners::new(std::sync::Weak::new());
        for (chat, asked) in [("plain", false), ("asked", true)] {
            runners.begin(chat, crate::turn_info::TurnInfo::unasked(crate::turn_info::Marks { asked, shared: false }));
            let mut rx = with_runner(&runners, chat).await;
            assert!(runners.leave(chat, &mut rx).await);
        }
        let last = runners.last_turns.lock().unwrap();
        assert!(!last.contains_key("plain"));
        assert!(last.contains_key("asked"));
    }
}
