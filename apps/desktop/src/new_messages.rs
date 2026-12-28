//! Where a chat opens when bots wrote in it since the person last read it: on the first of those messages, with a line
//! over it, rather than at the end, where a long answer would have to be scrolled back to its start. The chat already
//! on screen does the same when the window comes back to the front, as nothing in it was read meanwhile.

use protocol::{Author, ChatMessage};
use rune::Tx;

use crate::{Host, panels};

/// The line's id in the transcript, and the key the timeline gives its row.
pub(crate) const LINE: &str = "first-new";
const LINE_ROW: &str = "n-first-new";
/// How far under the chat's top the line lands: the end of what was read before stays in sight over it.
const ROOM: f32 = 96.0;

#[derive(Default)]
pub(crate) struct NewMessages {
    /// A chat and its first new message, as it was when the person came to it: the line over it stays while they read
    /// on, and replies written meanwhile come under it.
    line: Option<(String, String)>,
    /// The row the open chat is to be scrolled to, once it is drawn.
    land: Option<String>,
    /// The chat on screen when the window left the front, and the time of its last message then.
    left: Option<(String, i64)>,
    /// The window has been in front. Started at sign-in it waits hidden, so it comes to the front without having left.
    been_front: bool,
}

impl NewMessages {
    /// The message of `chat` the line stands over.
    pub(crate) fn over(&self, chat: &str) -> Option<&str> {
        self.line.as_ref().filter(|(c, _)| c == chat).map(|(_, m)| m.as_str())
    }

    /// Puts the line over `new`, the place of the first new message in `messages`. A chat that starts with it is new
    /// as a whole: it has no line and opens at its top.
    fn place(&mut self, chat: &str, messages: &[ChatMessage], new: Option<usize>) {
        let first = new.and_then(|at| messages.get(at));
        self.line = first.filter(|_| new != Some(0)).map(|m| (chat.to_owned(), m.id.clone()));
        self.land = first.map(|m| if new == Some(0) { format!("n-day-{}", m.id) } else { LINE_ROW.to_owned() });
    }
}

/// The first bot message written after `since` and after the last words of the person `me`: who answered from another
/// device has read what came before.
fn first_new(messages: &[ChatMessage], me: Option<&str>, since: i64) -> Option<usize> {
    let own = |m: &ChatMessage| matches!(&m.author, Author::Person { id, .. } if Some(id.as_str()) == me);
    let from = messages.iter().rposition(own).map_or(0, |at| at + 1);
    let new = |m: &ChatMessage| m.event.is_none() && matches!(m.author, Author::Bot { .. }) && m.created_at > since;
    messages.iter().enumerate().skip(from).find(|(_, m)| new(m)).map(|(at, _)| at)
}

impl Host {
    /// The person comes onto `chat`: what came since they last read it is new, by the rule the list's dot follows.
    pub(crate) fn place_new(&mut self, chat: &str) {
        let since = self.reads.seen.get(chat).copied().unwrap_or(self.started_ms).max(self.started_ms);
        let messages = self.store.messages(chat);
        let new = first_new(messages, self.me.as_ref().map(|m| m.id.as_str()), since);
        self.new_messages.place(chat, messages, new);
    }

    /// The window left the front: what its chat gets from now on is not seen as it comes.
    pub(crate) fn left_window(&mut self) {
        self.new_messages.left = self.entered.clone().map(|chat| {
            let last = self.store.messages(&chat).last().map_or(0, |m| m.created_at);
            (chat, last)
        });
    }

    /// The window is in front again, on the same chat: it goes to what came meanwhile. Someone reading further up
    /// stays there, and keeps the line they have not read past.
    pub(crate) fn back_in_window(&mut self) {
        use session_view::TimelineHost as _;
        let first = !std::mem::replace(&mut self.new_messages.been_front, true);
        let hidden_since_start = self.entered.clone().filter(|_| first).map(|chat| (chat, self.started_ms));
        let Some((chat, last)) = self.new_messages.left.take().or(hidden_since_start) else { return };
        if self.screen != panels::Screen::Chat || self.chat.as_ref() != Some(&chat) || self.entered.as_ref() != Some(&chat) {
            return;
        }
        let messages = self.store.messages(&chat);
        let Some(new) = first_new(messages, self.me.as_ref().map(|m| m.id.as_str()), last) else { return };
        let at_end = self.ends().at_end(&chat);
        if !at_end && self.new_messages.over(&chat).is_some() {
            return;
        }
        self.new_messages.place(&chat, messages, Some(new));
        if !at_end {
            self.new_messages.land = None;
        }
        self.rebuild();
    }

    /// Scrolls the chat just opened to its first new message, in the frame that first draws it. A line near the end
    /// lands as far up as the messages under it reach, so the chat still follows its end.
    pub(crate) fn land_on_new(&mut self, tx: &mut Tx) -> bool {
        let Some(row) = self.new_messages.land.take() else { return false };
        if self.screen != panels::Screen::Chat {
            return false;
        }
        tx.scroll_key_to(row, ROOM);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: &str, author: Author, created_at: i64) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author,
            parts: vec![],
            created_at,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    fn bot() -> Author {
        Author::Bot { id: "b".into(), name: "Claude".into() }
    }

    fn person(id: &str) -> Author {
        Author::Person { id: id.into(), name: "Ben".into() }
    }

    #[test]
    fn the_first_new_message_is_a_bots_after_what_was_read_and_after_the_persons_own_last_words() {
        let messages = [said("a", person("me"), 1), said("b", bot(), 2), said("c", bot(), 3), said("d", bot(), 4)];
        assert_eq!(first_new(&messages, Some("me"), 2), Some(2));
        assert_eq!(first_new(&messages, Some("me"), 4), None, "all read");
        let answered = [said("a", bot(), 3), said("b", person("me"), 4), said("c", bot(), 5)];
        assert_eq!(first_new(&answered, Some("me"), 1), Some(2), "answered from another device");
        assert_eq!(first_new(&answered[..2], Some("me"), 1), None);
        assert_eq!(first_new(&answered, Some("other"), 1), Some(0), "someone else's words read nothing for me");
    }

    #[test]
    fn a_chat_opens_on_the_line_or_at_its_top_when_all_of_it_is_new() {
        let messages = [said("a", bot(), 1), said("b", bot(), 2)];
        let mut new = NewMessages::default();
        new.place("c", &messages, Some(1));
        assert_eq!((new.over("c"), new.over("other"), new.land.as_deref()), (Some("b"), None, Some(LINE_ROW)));
        new.place("c", &messages, Some(0));
        assert_eq!((new.over("c"), new.land.as_deref()), (None, Some("n-day-a")));
        new.place("c", &messages, None);
        assert_eq!((new.over("c"), new.land.as_deref()), (None, None), "nothing new: it opens at its end");
    }
}
