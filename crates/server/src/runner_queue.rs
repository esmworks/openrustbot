//! What waits for a chat's next turn, in the order it is taken up: people's messages, and the work that came meanwhile.

use crate::runner::{CONTINUE_PROMPT, Origin};
use std::collections::VecDeque;

#[derive(Debug)]
pub(crate) struct Queued {
    pub text: String,
    pub origin: Origin,
    /// The saved person's message it came from, where it is one.
    pub message: Option<String>,
}

impl Queued {
    /// Whether it is what a person wrote, rather than their tap on Continue.
    fn written(&self) -> bool {
        matches!(self.origin, Origin::Person) && self.text != CONTINUE_PROMPT
    }
}

#[derive(Debug, Default)]
pub(crate) struct Queue(VecDeque<Queued>);

impl Queue {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn push(&mut self, text: String, origin: Origin) {
        self.0.push_back(Queued { text, origin, message: None });
    }

    /// A person's message, saved as `message`.
    pub fn push_said(&mut self, text: String, message: String) {
        self.0.push_back(Queued { text, origin: Origin::Person, message: Some(message) });
    }

    pub fn push_first(&mut self, text: String, origin: Origin) {
        self.0.push_front(Queued { text, origin, message: None });
    }

    /// The next turn to start: the first, or while the server waits to stop, the first question from another bot, which
    /// a running turn waits on; the rest wait for the next start.
    pub fn next_turn(&mut self, draining: bool) -> Option<Queued> {
        let at = if draining { self.0.iter().position(|q| matches!(q.origin, Origin::Bot(_)))? } else { 0 };
        self.0.remove(at)
    }

    /// The routine's run that comes first now.
    pub fn next_run(&self) -> Option<&str> {
        self.0.front().and_then(|q| if let Origin::Routine(run) = &q.origin { Some(run.as_str()) } else { None })
    }

    /// What a person wrote, when that comes first now.
    pub fn next_written(&mut self) -> Option<Queued> {
        self.0.pop_front_if(|q| q.written())
    }

    /// Takes the saved message out; whether it was here.
    pub fn take_back(&mut self, message: &str) -> bool {
        let at = self.position(message);
        at.and_then(|at| self.0.remove(at)).is_some()
    }

    fn position(&self, message: &str) -> Option<usize> {
        self.0.iter().position(|q| q.message.as_deref() == Some(message))
    }

    pub fn holds(&self, message: &str) -> bool {
        self.position(message).is_some()
    }

    /// The saved messages here, in order.
    pub fn messages(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|q| q.message.as_deref())
    }

    /// Puts `message` before the work that waits, after `unread`, which was sent into the running turn before it, and
    /// with what people wrote before it: one turn answers them, in the order they were written.
    pub fn bring_forward(&mut self, message: &str, unread: Vec<(String, String)>) {
        let upto = self.position(message).map_or(0, |at| at + 1);
        let later = self.0.split_off(upto);
        let (written, work): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.0).into_iter().partition(Queued::written);
        self.0 = unread.into_iter().map(|(message, text)| Queued { text, origin: Origin::Person, message: Some(message) }).collect();
        self.0.extend(written);
        self.0.extend(work);
        self.0.extend(later);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Budget, FromBot, Reply};

    #[test]
    fn a_server_waiting_to_stop_starts_only_a_bots_question() {
        let bot = Origin::Bot(Box::new(FromBot { bot: protocol::Bot::default(), chat: "c".into(), depth: 1, budget: Budget::default(), reply: Reply::None, owed: vec![], marks: Default::default() }));
        let mut queue = Queue::default();
        queue.push_said("hi".into(), "m1".into());
        queue.push("ask".into(), bot);
        queue.push("run".into(), Origin::Routine("r".into()));
        let next = queue.next_turn(true).unwrap();
        assert_eq!((next.text.as_str(), next.message, matches!(next.origin, Origin::Bot(_))), ("ask", None, true));
        assert!(queue.next_turn(true).is_none(), "a person's words wait for the next start");
        let next = queue.next_turn(false).unwrap();
        assert_eq!((next.text.as_str(), next.message.as_deref()), ("hi", Some("m1")));
        assert!(!queue.is_empty());
    }

    #[test]
    fn a_message_brought_forward_passes_the_work_and_keeps_the_order_people_wrote_in() {
        let mut queue = Queue::default();
        queue.push(CONTINUE_PROMPT.into(), Origin::Person);
        queue.push_said("one".into(), "m1".into());
        queue.push("run".into(), Origin::Routine("r".into()));
        queue.push_said("two".into(), "m2".into());
        queue.push_said("three".into(), "m3".into());
        queue.bring_forward("m2", vec![("m0".into(), "zero".into())]);
        let order: Vec<String> = std::iter::from_fn(|| queue.next_turn(false)).map(|q| q.text).collect();
        assert_eq!(order, ["zero", "one", "two", CONTINUE_PROMPT, "run", "three"]);
    }

    #[test]
    fn what_people_wrote_is_read_together_up_to_other_work() {
        let mut queue = Queue::default();
        queue.push_said("one".into(), "m1".into());
        queue.push_said("two".into(), "m2".into());
        queue.push("run".into(), Origin::Routine("r".into()));
        assert!(queue.take_back("m1") && !queue.take_back("m1"));
        assert_eq!(queue.next_written().and_then(|q| q.message).as_deref(), Some("m2"));
        assert!(queue.next_written().is_none());
    }
}
