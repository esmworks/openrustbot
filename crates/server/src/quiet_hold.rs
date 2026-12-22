//! A routine run's answer that is only [`QUIET`] has nothing to report, and the run takes it out of the chat. While it
//! streams in, the apps would show it first: the start of each piece of text is held back here while it may still be
//! that word, and goes out once it cannot be, or with whatever the bot does next.

use crate::routines::QUIET;
use engine::{End, Event};

/// What a routine's turn holds back. A new one holds from the turn's first words.
pub(crate) struct QuietHold {
    /// Whether the text coming in starts a piece, whose first words are held.
    holding: bool,
    held: String,
}

impl Default for QuietHold {
    fn default() -> Self {
        QuietHold { holding: true, held: String::new() }
    }
}

/// What to do with an event of a routine's turn.
#[derive(Debug, PartialEq)]
pub(crate) enum Pass {
    /// Held back for now.
    Hold,
    /// Text held back that goes out first, shown or, when the turn ends quietly with it, kept unshown; then the event.
    Go { held: Option<(String, bool)>, event: Event },
}

impl QuietHold {
    pub(crate) fn pass(&mut self, event: Event) -> Pass {
        match event {
            Event::Text(t) if self.holding => {
                self.held.push_str(&t);
                if QUIET.starts_with(self.held.trim()) || self.held.trim() == QUIET {
                    return Pass::Hold;
                }
                self.holding = false;
                Pass::Go { held: None, event: Event::Text(std::mem::take(&mut self.held)) }
            }
            event @ Event::Text(_) => Pass::Go { held: None, event },
            // Words taken back before they went out are only forgotten here. What comes in their place is a new
            // beginning, which may be the quiet word again.
            Event::TakenBack(t) if self.holding => {
                self.held.truncate(self.held.strip_suffix(t.as_str()).map_or(self.held.len(), str::len));
                Pass::Hold
            }
            event @ Event::TakenBack(_) => {
                self.holding = true;
                Pass::Go { held: None, event }
            }
            // What the engine tells of the turn apart from its parts (its usage just before the end, a notice) leaves
            // the words held as they are.
            event @ (Event::Usage(_) | Event::Spent(_) | Event::Plan(_) | Event::Trouble(_) | Event::Notice(_)) => Pass::Go { held: None, event },
            event => {
                // What follows the bot's next step starts a piece of its own.
                self.holding = true;
                let held = std::mem::take(&mut self.held);
                let quiet = matches!(event, Event::Ended(End::Done)) && held.trim() == QUIET;
                Pass::Go { held: (!held.is_empty()).then_some((held, !quiet)), event }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Event {
        Event::Text(t.into())
    }

    #[test]
    fn a_quiet_answer_is_never_shown_and_others_are_shown_once_they_cannot_be_quiet() {
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO_")), Pass::Hold);
        assert_eq!(h.pass(text("REPLY\n")), Pass::Hold);
        // Its usage comes just before the end, and does not let it out.
        let used = Event::Usage(engine::Usage::default());
        assert_eq!(h.pass(used.clone()), Pass::Go { held: None, event: used });
        assert_eq!(h.pass(Event::Ended(End::Done)), Pass::Go { held: Some(("NO_REPLY\n".into(), false)), event: Event::Ended(End::Done) });

        assert_eq!(QuietHold::default().pass(text("No")), Pass::Go { held: None, event: text("No") });
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO")), Pass::Hold);
        assert_eq!(h.pass(text("NE found")), Pass::Go { held: None, event: text("NONE found") });
        assert_eq!(h.pass(text(" today")), Pass::Go { held: None, event: text(" today") });

        // Words taken back are forgotten while held, and taken out once shown; the message comes anew either way.
        let back = |t: &str| Event::TakenBack(t.into());
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO_RE")), Pass::Hold);
        assert_eq!(h.pass(back("NO_RE")), Pass::Hold);
        assert_eq!(h.pass(text("Two mails")), Pass::Go { held: None, event: text("Two mails") });
        assert_eq!(h.pass(back("Two mails")), Pass::Go { held: None, event: back("Two mails") });
        assert_eq!(h.pass(text("NO_REPLY")), Pass::Hold);
        let mut h = QuietHold::default();
        h.pass(text("NONE found"));

        // After a step, the next words are held again; a stopped turn shows what was held.
        let step = Event::ToolEnded { id: "t".into(), failed: false };
        assert_eq!(h.pass(step.clone()), Pass::Go { held: None, event: step });
        assert_eq!(h.pass(text("NO_REPLY")), Pass::Hold);
        assert_eq!(h.pass(Event::Ended(End::Stopped)), Pass::Go { held: Some(("NO_REPLY".into(), true)), event: Event::Ended(End::Stopped) });
    }
}
