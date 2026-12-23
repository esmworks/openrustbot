//! The person's leave for a bot on a server elsewhere to use this Mac's screen. On this Mac's own server a card in the
//! chat asks; elsewhere whoever runs the server could answer such a card, so this app asks in a box of its own and takes
//! no step before the person's yes. The yes is for the work at hand: it ends with the bot's turn, when the person
//! stops the bot, when the window leaves the server, and after half an hour whatever the server says of the turn.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use protocol::computer::MacStep;
use rune::{col, row, spacer};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::text::t;
use crate::{Host, ui};

/// How long a step waits for the person; the server waits a little longer, so the bot hears that nobody answered.
const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// The longest a yes holds.
const LASTS: Duration = Duration::from_secs(30 * 60);
/// How long a bot told no, or not answered, is not asked about again, so a server cannot press the person with boxes.
const NOT_AGAIN: Duration = Duration::from_secs(60);

const NO: &str = "The person did not let you use their screen. Do not ask again in this turn; go on without it.";
const NOBODY: &str = "Nobody at the person's computer answered whether you may use its screen. Go on without it, or tell them to be at it.";
const LOOK_FIRST: &str = "The person has just let you use their screen. It may have changed meanwhile, so this step was not taken: look at it first.";

#[derive(Default)]
struct Asked {
    /// The bots the person said yes to, and until when that holds.
    given: HashMap<String, Instant>,
    /// The bots told no, and until when they are not asked about.
    refused: HashMap<String, Instant>,
    /// The bots waiting for the person, the first one shown.
    waiting: VecDeque<String>,
    /// The window left the server: nothing is asked any more.
    closed: bool,
}

/// Shared by the window, which asks, and the thread that takes the server's steps, which waits.
#[derive(Default)]
struct Shared {
    asked: Mutex<Asked>,
    told: Condvar,
}

impl Shared {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The window's side; the steps still waiting are refused when it goes.
#[derive(Default)]
pub(crate) struct Leaves(Arc<Shared>);

impl Drop for Leaves {
    fn drop(&mut self) {
        self.close(true);
    }
}

impl Leaves {
    pub(crate) fn asker(&self) -> Asker {
        Asker(self.0.clone())
    }

    /// The bot asked about now.
    pub(crate) fn asking(&self) -> Option<String> {
        self.0.asked().waiting.front().cloned()
    }

    pub(crate) fn given(&self, bot: &str) -> bool {
        self.0.asked().given.get(bot).is_some_and(|until| Instant::now() < *until)
    }

    fn answer(&self, bot: &str, yes: bool) {
        let mut asked = self.0.asked();
        // An answer to a box whose step went away meanwhile gives nothing.
        let waited = asked.waiting.iter().any(|b| b == bot);
        asked.waiting.retain(|b| b != bot);
        if yes && waited {
            asked.given.insert(bot.to_owned(), Instant::now() + LASTS);
        } else {
            asked.refused.insert(bot.to_owned(), Instant::now() + NOT_AGAIN);
        }
        self.0.told.notify_all();
    }

    /// The bot asks again the next time.
    pub(crate) fn take_back(&self, bot: &str) {
        self.0.asked().given.remove(bot);
    }

    /// Takes every yes back and refuses what waits; with `for_good`, whatever still comes too.
    pub(crate) fn close(&self, for_good: bool) {
        *self.0.asked() = Asked { closed: for_good, ..Asked::default() };
        self.0.told.notify_all();
    }
}

/// The side of the thread that takes the steps.
#[derive(Clone)]
pub(crate) struct Asker(Arc<Shared>);

impl Asker {
    /// Waits until the bot may take `step`, calling `ask` when the person has to be asked, and says why when it may not.
    pub(crate) fn wait(&self, bot: &str, step: &MacStep, ask: impl Fn()) -> Result<(), String> {
        self.wait_for(bot, step, ask, ANSWER_WAIT)
    }

    fn wait_for(&self, bot: &str, step: &MacStep, ask: impl Fn(), patience: Duration) -> Result<(), String> {
        let now = Instant::now();
        let holds = |until: Option<&Instant>| until.is_some_and(|until| now < *until);
        let mut asked = self.0.asked();
        if holds(asked.given.get(bot)) {
            return Ok(());
        }
        if asked.closed || holds(asked.refused.get(bot)) {
            return Err(NO.into());
        }
        asked.given.remove(bot);
        if !asked.waiting.iter().any(|b| b == bot) {
            asked.waiting.push_back(bot.to_owned());
        }
        drop(asked);
        ask();
        let waits = |asked: &mut Asked| asked.waiting.iter().any(|b| b == bot);
        let (mut asked, late) = self.0.told.wait_timeout_while(self.0.asked(), patience, waits).unwrap_or_else(PoisonError::into_inner);
        if late.timed_out() && waits(&mut asked) {
            asked.waiting.retain(|b| b != bot);
            asked.refused.insert(bot.to_owned(), Instant::now() + NOT_AGAIN);
            drop(asked);
            // The box goes from the window.
            ask();
            return Err(NOBODY.into());
        }
        match (asked.given.contains_key(bot), step) {
            (true, MacStep::Look) => Ok(()),
            (true, _) => Err(LOOK_FIRST.into()),
            (false, _) => Err(NO.into()),
        }
    }
}

impl Host {
    fn screen_answered(&mut self, bot: &str, yes: bool) {
        self.this_mac.leaves.answer(bot, yes);
        if yes {
            self.screen_used(bot);
        }
    }
}

/// The box that asks the person, over whatever the window shows.
pub(crate) fn dialog(s: &Host, p: &Pal) {
    let Some(id) = s.this_mac.leaves.asking() else { return };
    // Only the person's own bots are offered the screen, so one not among them has nothing to ask.
    let Some(bot) = s.own_bots().into_iter().find(|b| b.id == id).map(|b| b.name.clone()) else { return };
    let (no, not, yes) = (id.clone(), id.clone(), id);
    let footer = row()
        .key("screen-leave-actions")
        .w_full()
        .gap(8.0)
        .child(spacer())
        .child(button(p, "screen-leave-no", t!("screen_leave_no"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.screen_answered(&not, false)))
        .child(button(p, "screen-leave-yes", t!("screen_leave_yes"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.screen_answered(&yes, true)));
    let dialog = Dialog::new("screen-leave", t!("screen_leave_title", bot = bot))
        .open(true)
        .fit()
        .width(440.0)
        .close_button(false)
        .description(t!("screen_leave_words", server = s.server_name(&s.open)))
        .on_close(move |s: &mut Host| s.screen_answered(&no, false))
        .child(col().key("screen-leave-body").w_full().px(20.0).pb(20.0).child(footer));
    ui::mount(p, |k, layer| dialog.build(k, layer));
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLICK: MacStep = MacStep::Type { text: String::new() };

    /// Waits for `step` on a thread of its own while the person answers `yes`, or says nothing.
    fn asked(leaves: &Leaves, step: MacStep, answer: Option<bool>) -> Result<(), String> {
        let asker = leaves.asker();
        let (tx, rx) = std::sync::mpsc::channel();
        let step = std::thread::spawn(move || asker.wait_for("bot", &step, || tx.send(()).unwrap(), Duration::from_millis(if answer.is_some() { 10_000 } else { 50 })));
        if let Some(yes) = answer {
            rx.recv().unwrap();
            assert_eq!(leaves.asking().as_deref(), Some("bot"));
            leaves.answer("bot", yes);
        }
        step.join().unwrap()
    }

    #[test]
    fn a_step_waits_for_the_persons_yes_which_holds_until_it_is_taken_back() {
        let leaves = Leaves::default();
        assert_eq!(asked(&leaves, MacStep::Look, Some(true)), Ok(()));
        assert!(leaves.given("bot") && leaves.asking().is_none());
        let never = || panic!("not asked again");
        assert_eq!(leaves.asker().wait("bot", &CLICK, never), Ok(()));
        leaves.take_back("bot");
        assert_eq!(asked(&leaves, CLICK, Some(true)), Err(LOOK_FIRST.into()), "the screen changed while it waited");
        assert_eq!(leaves.asker().wait("bot", &CLICK, never), Ok(()));
    }

    #[test]
    fn a_no_and_no_answer_refuse_the_step_and_are_not_asked_again_at_once() {
        let leaves = Leaves::default();
        assert_eq!(asked(&leaves, MacStep::Look, Some(false)), Err(NO.into()));
        assert_eq!(leaves.asker().wait("bot", &MacStep::Look, || panic!("not asked again")), Err(NO.into()));
        let leaves = Leaves::default();
        assert_eq!(asked(&leaves, MacStep::Look, None), Err(NOBODY.into()));
        assert!(leaves.asking().is_none(), "the box goes");
        leaves.answer("bot", true);
        assert!(!leaves.given("bot"), "a yes that comes too late gives nothing");
    }

    #[test]
    fn leaving_the_server_refuses_what_waits_and_what_still_comes() {
        let leaves = Leaves::default();
        let asker = leaves.asker();
        let (tx, rx) = std::sync::mpsc::channel();
        let step = std::thread::spawn({
            let asker = asker.clone();
            move || asker.wait("bot", &MacStep::Look, || tx.send(()).unwrap())
        });
        rx.recv().unwrap();
        drop(leaves);
        assert_eq!(step.join().unwrap(), Err(NO.into()));
        assert_eq!(asker.wait("bot", &MacStep::Look, || panic!("nothing is asked")), Err(NO.into()));
    }
}
