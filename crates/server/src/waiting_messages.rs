//! The people's messages a chat's bot has yet to read, as the apps show them, and reading one now. An app cannot tell by
//! itself: words written while the bot answers go into that answer, read as soon as the step it is on ends, and only
//! where they cannot (a routine's run goes on, or the agent takes none mid-turn) do they wait for a turn of their own.
//! Guessed from the order of the messages, words the bot had long read showed as waiting. Kept in memory alone, like the
//! work left running (`left_running`), since the runner's queue is.

use crate::hub::ChatRow;
use crate::runner::Origin;
use crate::runner_queue::Queue;
use crate::{App, runner_command::Command};
use engine::Driver;
use protocol::{ServerMsg, WaitingMessage};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, Default, PartialEq)]
struct Waiting {
    messages: Vec<WaitingMessage>,
    other_work: bool,
}

impl Waiting {
    fn of(self, chat: &str) -> ServerMsg {
        ServerMsg::Waiting { chat: chat.to_owned(), messages: self.messages, other_work: self.other_work }
    }
}

#[derive(Default)]
pub struct WaitingMessages(Mutex<HashMap<String, Waiting>>);

impl WaitingMessages {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every chat with messages waiting, for an app that just connected.
    pub fn all(&self) -> Vec<ServerMsg> {
        self.lock().iter().map(|(chat, w)| w.clone().of(chat)).collect()
    }

    pub(crate) fn any(&self, chat: &str) -> bool {
        self.lock().contains_key(chat)
    }

    /// Takes what waits in `chat` now, behind a turn for `answering`, and tells the apps when it changed.
    pub(crate) fn told(&self, app: &App, chat: &str, queue: &Queue, driver: &Driver, answering: &Origin) {
        let unread = driver.unread().into_iter().map(|id| WaitingMessage { id: id.to_owned(), in_turn: true });
        let messages: Vec<_> = unread.chain(queue.messages().map(|id| WaitingMessage { id: id.to_owned(), in_turn: false })).collect();
        let other_work = !messages.is_empty() && !matches!(answering, Origin::Person | Origin::Reaction);
        self.now(app, chat, Waiting { messages, other_work });
    }

    /// The chat's runner ended, and what it held with it.
    pub(crate) fn over(&self, app: &App, chat: &str) {
        self.now(app, chat, Waiting::default());
    }

    fn now(&self, app: &App, chat: &str, now: Waiting) {
        {
            let mut chats = self.lock();
            if chats.get(chat).map_or(now.messages.is_empty(), |was| *was == now) {
                return;
            }
            if now.messages.is_empty() {
                chats.remove(chat);
            } else {
                chats.insert(chat.to_owned(), now.clone());
            }
        }
        app.hub.announce(now.of(chat));
    }
}

impl crate::runner::Runners {
    /// Has the bot read a saved message now: the running turn stops, and the next one answers it. One the bot has read
    /// meanwhile is as the person wanted it, and changes nothing.
    pub async fn send_now(&self, chat: &str, message: &str) {
        self.tell(chat, Command::SendNow(message.to_owned())).await;
    }
}

/// Puts a message the bot has yet to read before all else that waits; false when it has read it.
pub(crate) fn bring_forward(queue: &mut Queue, driver: &mut Driver, message: &str) -> bool {
    if !queue.holds(message) && !driver.unread().contains(&message) {
        return false;
    }
    queue.bring_forward(message, driver.take_unread());
    true
}

/// Stops the chat's turn, and what it waits on the person for.
pub(crate) async fn stop_turn(app: &App, chat: &ChatRow, driver: &mut Driver, running: bool) {
    crate::restart_turns::stopped(app, &chat.id).await;
    // The agent is refused what it waits to be allowed, so it is not left waiting on a card.
    crate::cards::skip_approvals(app, &chat.id).await;
    crate::second_yes::stop_chat(app, &chat.id).await;
    if running && let Err(e) = driver.stop().await {
        tracing::warn!(chat = chat.id, "stop failed: {e:#}");
    }
}
