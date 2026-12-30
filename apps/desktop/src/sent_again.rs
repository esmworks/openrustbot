//! ↑ in the empty message box brings back what the person last wrote in the chat, and further presses what they wrote
//! before it; ↓ goes the other way, back to the empty box. So a message is sent once more, or a little changed, without
//! copying it out of the chat. The words come from the chat itself: nothing is kept for this, and they are there after
//! a restart and from the person's other devices.
//!
//! The arrows are the box's own as soon as the words are changed or the caret leaves their end, so a message brought
//! back is edited like any other.

use protocol::{Author, ChatMessage};
use rune::{Key, KeyEvent, Tx};

use crate::Host;

/// The words brought back into the box: of which chat, from which of its messages, and as they were put there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recalled {
    chat: String,
    message: String,
    words: String,
}

impl Host {
    /// The arrows in the message box; false leaves the key to the box.
    pub(crate) fn recall_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let older = match ev.key {
            Key::Up => true,
            Key::Down => false,
            _ => return false,
        };
        if ev.mods.shift || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || self.edit.is_secure() {
            return false;
        }
        let (Some(chat), Some(me)) = (self.chat.clone(), self.me.as_ref()) else { return false };
        let end = self.edit.text.len();
        let from = match &self.recalled {
            Some(r) if r.chat == chat && r.words == self.edit.text && self.edit.range() == (end, end) => Some(r.message.as_str()),
            _ if self.edit.text.is_empty() => None,
            _ => return false,
        };
        let next = step(self.store.messages(&chat), &me.id, from, older);
        match next {
            Some((message, words)) => {
                self.edit.replace_text(words.clone());
                self.edit.set_caret(words.len());
                self.recalled = Some(Recalled { chat, message, words });
            }
            // Past the newest the box is empty again; at the oldest it stays.
            None if !older && from.is_some() => {
                self.edit.replace_text(String::new());
                self.recalled = None;
            }
            None => return from.is_some(),
        }
        tx.instant();
        true
    }
}

/// The message of `me`'s before (`older`) or after `from`, or the newest without one: its id and its words. One with no
/// words, such as a file sent alone, is passed over, and so is one that says what stands in the box already.
fn step(messages: &[ChatMessage], me: &str, from: Option<&str>, older: bool) -> Option<(String, String)> {
    let mine: Vec<(&str, String)> = messages
        .iter()
        .filter(|m| m.event.is_none() && matches!(&m.author, Author::Person { id, .. } if id == me))
        .map(|m| (m.id.as_str(), crate::queued_bar::words_of(m).trim().to_owned()))
        .filter(|(_, words)| !words.is_empty())
        .collect();
    let at = from.and_then(|from| mine.iter().position(|(id, _)| *id == from));
    let shown = at.and_then(|at| mine.get(at)).map(|(_, words)| words.as_str());
    let other = |(_, words): &&(&str, String)| Some(words.as_str()) != shown;
    let found = match (at, older) {
        (Some(at), true) => mine.get(..at)?.iter().rev().find(other),
        (Some(at), false) => mine.get(at + 1..)?.iter().find(other),
        (None, true) => mine.last(),
        (None, false) => None,
    };
    found.map(|(id, words)| ((*id).to_owned(), words.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{MessageStatus, Part};

    fn said(id: &str, author: &str, words: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author: if author == "bot" { Author::Bot { id: "b".into(), name: "Ada".into() } } else { Author::Person { id: author.into(), name: author.into() } },
            parts: vec![Part::Text { text: words.into() }],
            created_at: 0,
            turn: None,
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    fn id(found: Option<(String, String)>) -> Option<String> {
        found.map(|(id, _)| id)
    }

    #[test]
    fn the_arrows_walk_the_persons_own_words_and_stop_at_either_end() {
        let chat = [said("1", "me", "first"), said("2", "bot", "answer"), said("3", "else", "theirs"), said("4", "me", "  "), said("5", "me", "second")];
        assert_eq!(step(&chat, "me", None, true), Some(("5".into(), "second".into())));
        assert_eq!(id(step(&chat, "me", Some("5"), true)), Some("1".into()), "the bot's, another person's and an empty one are passed over");
        assert_eq!(step(&chat, "me", Some("1"), true), None);
        assert_eq!(id(step(&chat, "me", Some("1"), false)), Some("5".into()));
        assert_eq!(step(&chat, "me", Some("5"), false), None, "past the newest is the empty box");
        assert_eq!(step(&chat, "me", None, false), None);
    }

    #[test]
    fn words_sent_twice_in_a_row_take_one_press() {
        let chat = [said("1", "me", "go on"), said("2", "me", "again"), said("3", "me", "again")];
        assert_eq!(id(step(&chat, "me", Some("3"), true)), Some("1".into()));
    }
}
