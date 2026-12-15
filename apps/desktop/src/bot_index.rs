//! Each bot's chats in the order the list shows them, and the card each chat waits on, worked out from the store once
//! for each change of it.
//!
//! The list asks for a bot's chats and the question it waits on for every row, every section a bot may go in, the
//! pinned faces and the shortcuts, each time the window is drawn. Worked out on each ask, that filtered and sorted all
//! chats and went through every card for every chat: bots × chats × cards, many times a frame.

use std::cell::RefCell;
use std::collections::HashMap;

use client::ChatStore;
use protocol::Chat;

#[derive(Default)]
pub(crate) struct BotIndex {
    /// What it was worked out from: the store's `changes` then.
    at: Option<u64>,
    /// By bot: the places in the store's chats of the bot's own chats, the one with the latest word first.
    chats: HashMap<String, Vec<usize>>,
    /// By chat: a card it waits on.
    waiting: HashMap<String, String>,
}

impl BotIndex {
    fn build(store: &ChatStore) -> Self {
        let mut chats: HashMap<String, Vec<usize>> = HashMap::new();
        // A meeting's chat is where the bot wrote its minutes; it lives on the meetings page, not in the bot's row. A
        // thread's chat is shown as a line in the chat it came from.
        for (i, c) in store.chats().iter().enumerate() {
            if c.meeting.is_none() && c.thread_of.is_none() && c.group.is_none() {
                chats.entry(c.bot.clone()).or_default().push(i);
            }
        }
        let at = |i: &usize| store.chats().get(*i).and_then(|c| store.messages(&c.id).last()).map_or(0, |m| m.created_at);
        for list in chats.values_mut() {
            list.sort_by_key(|i| std::cmp::Reverse(at(i)));
        }
        let mut waiting = HashMap::new();
        for card in store.waiting_cards() {
            waiting.entry(card.chat.clone()).or_insert_with(|| card.id.clone());
        }
        Self { at: Some(store.changes()), chats, waiting }
    }
}

/// The index as of the store's last change, kept until it changes again.
#[derive(Default)]
pub(crate) struct Kept(RefCell<BotIndex>);

impl Kept {
    fn fresh(&self, store: &ChatStore) {
        if self.0.borrow().at != Some(store.changes()) {
            *self.0.borrow_mut() = BotIndex::build(store);
        }
    }

    /// The bot's chats, the one with the latest word first.
    pub(crate) fn chats_of<'a>(&self, store: &'a ChatStore, bot: &str) -> Vec<&'a Chat> {
        self.fresh(store);
        let index = self.0.borrow();
        index.chats.get(bot).map(|list| list.iter().filter_map(|i| store.chats().get(*i)).collect()).unwrap_or_default()
    }

    /// A card `chat` waits on, as `ChatStore::waiting_card` finds one.
    pub(crate) fn waiting_card<'a>(&self, store: &'a ChatStore, chat: &str) -> Option<&'a protocol::Card> {
        self.fresh(store);
        let index = self.0.borrow();
        index.waiting.get(chat).and_then(|id| store.card(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    fn chat(id: &str, bot: &str) -> Chat {
        Chat { id: id.into(), bot: bot.into(), ..Default::default() }
    }

    fn message(id: &str, chat: &str, at: i64) -> protocol::ChatMessage {
        protocol::ChatMessage {
            id: id.into(),
            chat: chat.into(),
            author: protocol::Author::Person { id: "me".into(), name: "Ben".into() },
            parts: vec![],
            created_at: at,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn a_bots_chats_come_latest_first_and_follow_the_store() {
        let mut store = ChatStore::default();
        store.set_catalog(vec![], vec![], vec![chat("old", "b"), chat("new", "b"), chat("other", "c")]);
        store.sent(message("m1", "old", 1));
        store.sent(message("m2", "new", 2));
        let kept = Kept::default();
        let ids = |kept: &Kept, store: &ChatStore| kept.chats_of(store, "b").iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&kept, &store), ["new", "old"]);
        // A later word in the other chat moves it up as soon as the store has it.
        store.sent(message("m3", "old", 3));
        assert_eq!(ids(&kept, &store), ["old", "new"]);
        // A running turn's news leaves it as it was.
        store.apply(ServerMsg::Delta { chat: "new".into(), turn: "t".into(), text: "x".into() });
        assert_eq!(ids(&kept, &store), ["old", "new"]);
        assert!(kept.chats_of(&store, "nobody").is_empty());
    }
}
