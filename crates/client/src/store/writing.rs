//! What a running turn is at beside its parts, as the server tells it: the file the model writes, and that the bot sums
//! the conversation up.

use super::{ChatStore, LiveTurn};
use protocol::ToolStatus;

/// A file as far as it is written.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Writing {
    /// The call that writes it.
    pub step: String,
    pub path: String,
    pub lines: u32,
    /// The last lines.
    pub text: String,
}

impl ChatStore {
    /// The file the running turn of `chat` is writing.
    pub fn writing(&self, chat: &str) -> Option<&Writing> {
        self.live(chat)?.writing.as_ref()
    }

    pub(super) fn set_writing(&mut self, chat: &str, turn: &str, writing: Writing) {
        if let Some(live) = self.live.get_mut(chat).filter(|l| l.turn == turn) {
            live.writing = Some(writing);
        }
    }

    pub(super) fn set_summing_up(&mut self, chat: &str, turn: &str, on: bool) {
        if let Some(live) = self.live.get_mut(chat).filter(|l| l.turn == turn) {
            live.summing_up = on;
        }
    }
}

impl LiveTurn {
    /// A call changed: the file goes from sight once its own call ended or the bot went on to another.
    pub(super) fn step_changed(&mut self, step: &str, status: ToolStatus) {
        if self.writing.as_ref().is_some_and(|w| w.step != step || status != ToolStatus::Running) {
            self.writing = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    #[test]
    fn a_file_shows_while_its_step_runs_and_only_in_the_turn_that_writes_it() {
        let mut s = ChatStore::default();
        let tool = |id: &str, status| ServerMsg::Tool { chat: "c".into(), turn: "t".into(), id: id.into(), name: "Write".into(), status, title: None, error: None };
        let writing = |turn: &str, lines| ServerMsg::Writing { chat: "c".into(), turn: turn.into(), id: "x".into(), path: "a.txt".into(), lines, text: "one".into() };
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        s.apply(tool("x", ToolStatus::Running));
        s.apply(writing("before", 9));
        assert_eq!(s.writing("c"), None);
        s.apply(writing("t", 1));
        s.apply(writing("t", 2));
        assert_eq!(s.writing("c").map(|w| w.lines), Some(2));
        s.apply(tool("x", ToolStatus::Completed));
        assert_eq!(s.writing("c"), None);
        // One whose end is not told goes once the bot takes another step.
        s.apply(writing("t", 3));
        s.apply(tool("y", ToolStatus::Running));
        assert_eq!(s.writing("c"), None);
    }

    #[test]
    fn a_turn_sums_up_until_that_is_over_or_the_bot_goes_on() {
        let mut s = ChatStore::default();
        let summing = |turn: &str, on| ServerMsg::SummingUp { chat: "c".into(), turn: turn.into(), on };
        let now = |s: &ChatStore| s.live("c").unwrap().summing_up;
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        s.apply(summing("before", true));
        assert!(!now(&s));
        s.apply(summing("t", true));
        assert!(now(&s));
        s.apply(summing("t", false));
        assert!(!now(&s));
        // A step begun before that ends meanwhile leaves it as it is; a new one ends it.
        let tool = |id: &str, status| ServerMsg::Tool { chat: "c".into(), turn: "t".into(), id: id.into(), name: "bash".into(), status, title: None, error: None };
        s.apply(tool("x", ToolStatus::Running));
        s.apply(summing("t", true));
        s.apply(tool("x", ToolStatus::Completed));
        assert!(now(&s));
        s.apply(tool("y", ToolStatus::Running));
        assert!(!now(&s));
        // One whose end is not told is over once the bot writes.
        s.apply(summing("t", true));
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "Hi".into() });
        assert!(!now(&s));
    }
}
