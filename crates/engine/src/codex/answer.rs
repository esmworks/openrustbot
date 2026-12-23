//! The words of a Codex turn as they stream in. When the connection drops in the middle of a message, Codex asks the
//! model again and the message comes anew, whole, as another item; the piece already shown would stay above it as a
//! second beginning. So the message being written is remembered until Codex says it is complete, and taken back when
//! Codex tries again.

use crate::Event;

#[derive(Default)]
pub(super) struct Answer {
    /// Whether the turn wrote text, and whether the next text starts a paragraph (it follows a tool or opens
    /// another message).
    wrote: bool,
    separate_next: bool,
    open: Option<Open>,
}

/// The message being written.
struct Open {
    item: String,
    /// What was shown of it, the paragraph break before it included.
    shown: String,
    wrote_before: bool,
}

impl Answer {
    /// What comes next is a paragraph of its own: a message after tools, or after another message.
    pub(super) fn separate(&mut self) {
        self.separate_next = true;
    }

    /// Whether a message is under way whose end Codex will tell.
    pub(super) fn being_written(&self) -> bool {
        self.open.as_ref().is_some_and(|o| !o.item.is_empty())
    }

    /// Whether more of `item` belongs to the message under way.
    pub(super) fn goes_on(&self, item: &str) -> bool {
        self.being_written() && self.open.as_ref().is_some_and(|o| o.item == item)
    }

    /// The text of message `item` goes on.
    pub(super) fn more(&mut self, item: &str, text: &str) -> Event {
        let text = if self.separate_next && self.wrote && !self.goes_on(item) { format!("\n\n{text}") } else { text.to_owned() };
        let open = match self.open.take() {
            Some(mut open) if open.item == item => {
                open.shown.push_str(&text);
                open
            }
            _ => Open { item: item.to_owned(), shown: text.clone(), wrote_before: self.wrote },
        };
        self.open = Some(open);
        self.separate_next = false;
        self.wrote = true;
        Event::Text(text)
    }

    /// The message is complete, so nothing takes it back any more.
    pub(super) fn complete(&mut self) {
        self.open = None;
    }

    /// The model is asked again: the message it was in the middle of comes anew.
    pub(super) fn cut(&mut self) -> Option<Event> {
        let open = self.open.take()?;
        self.wrote = open.wrote_before;
        self.separate_next = true;
        Some(Event::TakenBack(open.shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_cut_off_is_taken_back_and_a_complete_one_stays() {
        let mut a = Answer::default();
        assert_eq!(a.more("m1", "Looking."), Event::Text("Looking.".into()));
        a.complete();
        assert_eq!(a.cut(), None, "a complete message is not written again");
        a.separate();
        assert_eq!(a.more("m2", "The ans"), Event::Text("\n\nThe ans".into()));
        assert_eq!(a.more("m2", "wer is"), Event::Text("wer is".into()));
        assert_eq!(a.cut(), Some(Event::TakenBack("\n\nThe answer is".into())));
        assert_eq!(a.cut(), None);
        assert_eq!(a.more("m3", "The answer"), Event::Text("\n\nThe answer".into()), "it is a paragraph of its own again");

        let mut a = Answer::default();
        a.more("m1", "Hel");
        a.cut();
        assert_eq!(a.more("m2", "Hello"), Event::Text("Hello".into()), "the first words of the turn have none before them");
    }
}
