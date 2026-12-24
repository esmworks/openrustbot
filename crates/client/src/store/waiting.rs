//! The people's messages a chat's bot has yet to read, as the server tells them.

use super::ChatStore;
use protocol::WaitingMessage;

/// What waits in one chat.
#[derive(Debug, Default)]
pub(super) struct Waiting {
    messages: Vec<WaitingMessage>,
    other_work: bool,
}

impl ChatStore {
    /// How `message` waits for the chat's bot to read it; none for one it has read.
    pub fn waiting(&self, chat: &str, message: &str) -> Option<&WaitingMessage> {
        self.waiting.get(chat)?.messages.iter().find(|m| m.id == message)
    }

    /// Whether the turn the chat's messages wait behind does work of its own, such as a routine's run, rather than
    /// answer a person.
    pub fn waits_behind_other_work(&self, chat: &str) -> bool {
        self.waiting.get(chat).is_some_and(|w| w.other_work)
    }

    pub(super) fn set_waiting(&mut self, chat: String, messages: Vec<WaitingMessage>, other_work: bool) {
        if messages.is_empty() {
            self.waiting.remove(&chat);
        } else {
            self.waiting.insert(chat, Waiting { messages, other_work });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    #[test]
    fn what_waits_is_replaced_whole_and_forgotten_when_the_feed_connects_again() {
        let mut s = ChatStore::default();
        let waits = |id: &str, in_turn| WaitingMessage { id: id.into(), in_turn };
        s.apply(ServerMsg::Waiting { chat: "c".into(), messages: vec![waits("a", true), waits("b", false)], other_work: false });
        assert_eq!((s.waiting("c", "a"), s.waiting("another", "a")), (Some(&waits("a", true)), None));
        s.apply(ServerMsg::Waiting { chat: "c".into(), messages: vec![waits("b", false)], other_work: true });
        assert!(s.waiting("c", "a").is_none(), "the bot has read it");
        assert!(s.waiting("c", "b").is_some() && s.waits_behind_other_work("c"));
        s.apply(ServerMsg::Hello { rev: 0, min_app: String::new(), server_version: Default::default() });
        assert!(s.waiting("c", "b").is_none() && !s.waits_behind_other_work("c"));
    }
}
