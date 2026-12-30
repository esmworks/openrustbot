//! The words of a running turn that are not shown as the bot writes them: an answer of only the quiet word, which the
//! turn's end takes out (`quiet_hold`), and a routine's advice, written for the server to read (`routine_advice`).

use crate::App;
use crate::hub::ChatRow;
use crate::quiet_hold::{Pass, QuietHold};
use crate::routine_advice::AdviceHold;
use crate::runner::{Origin, apply};
use engine::Event;

/// What one turn holds back; the next has one of its own.
#[derive(Default)]
pub(crate) struct HeldWords {
    quiet: QuietHold,
    advice: Option<AdviceHold>,
}

impl HeldWords {
    pub(crate) async fn of(app: &App, answering: &Origin) -> Self {
        let advice = if let Origin::Trial(trial) = answering { AdviceHold::of(app, trial).await } else { None };
        HeldWords { quiet: QuietHold::default(), advice }
    }

    /// The turn failed and runs again.
    pub(crate) fn again(&mut self) {
        if let Some(advice) = &mut self.advice {
            advice.again();
        }
    }

    /// Takes an event of the turn, which `row` runs in `chat`; none while it is held. Words let go are applied first.
    pub(crate) async fn pass(&mut self, app: &App, chat: &ChatRow, row: &ChatRow, answering: &Origin, event: Event) -> Option<Event> {
        if let Some(advice) = &mut self.advice {
            let (words, event) = advice.pass(app, chat, event).await;
            if let Some(words) = words {
                apply(app, row, Event::Text(words)).await;
            }
            return event;
        }
        let person_turn = matches!(answering, Origin::Person);
        self.quiet.reacted |= person_turn && matches!(&event, Event::ToolStarted { name, .. } if crate::reactions::is_react(name));
        if !crate::quiet_hold::may_stay_quiet(answering) && !self.quiet.reacted {
            return Some(event);
        }
        let Pass::Go { held, event } = self.quiet.pass(event) else { return None };
        match held {
            Some((text, true)) => {
                apply(app, row, Event::Text(text)).await;
            }
            Some((text, false)) if person_turn => crate::reactions::end_quietly(app, &chat.id, &text).await,
            Some((text, false)) => crate::quiet_hold::end_quietly(app, &chat.id, &text, matches!(answering, Origin::Routine(_))).await,
            None => {}
        }
        Some(event)
    }
}
