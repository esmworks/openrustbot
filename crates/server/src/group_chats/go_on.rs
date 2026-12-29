//! A bot whose work in a group chat is not finished as its turn ends goes on with it by itself. A model likes to end
//! its turn after one part of a long work, to report it; in a chat of its own a bot has a goal for that (`turn_goal`),
//! but a group chat's bots have none of the server's tools, so there a person had to write "go on" after every part.
//!
//! The bot says so itself: [`MORE`] as the last word of its answer, which nobody sees. Then it gets another turn for
//! the same message, at most [`MOST`] times, so work without an end does not spend its owner's money without one; the
//! chat is told when that is why it stopped. What a person writes goes first, and Stop ends it: the turns it would
//! have started are not started.

use super::{Ask, Turn, asks, words_of};
use crate::App;
use crate::hub::ChatRow;
use crate::quiet_hold::{Pass, QuietHold, is_word};
use engine::{End, Event};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// What a bot writes last when work it can do is left.
pub(super) const MORE: &str = "MORE_TO_DO";
/// Turns the bots go on by themselves after one message, all of them together, with those they hand over to from then
/// on: each turn gone on with could hand over anew, and the limit on hand-overs in a row would not see it.
pub const MOST: u32 = 30;

/// How many times a run of turns did something it may do only so often, shared by its turns: a bot handed the work does
/// not begin the count again.
#[derive(Debug, Clone)]
pub(super) struct Times {
    taken: Arc<AtomicU32>,
    most: u32,
}

/// The times the bots of a run go on by themselves.
impl Default for Times {
    fn default() -> Self {
        Times::of(MOST)
    }
}

impl Times {
    pub(super) fn of(most: u32) -> Self {
        Times { taken: Arc::default(), most }
    }

    pub(super) fn most(&self) -> u32 {
        self.most
    }

    /// The next time, when one is left.
    pub(super) fn next(&self) -> Option<u32> {
        self.taken.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < self.most).then_some(n + 1)).ok().map(|n| n + 1)
    }

    /// Whether a bot may hand over: freely until one of the run went on by itself, then as one of the times.
    pub(super) fn hands_over(&self) -> bool {
        self.taken.load(Ordering::Relaxed) == 0 || self.next().is_some()
    }

    /// Whether none is left and the chat was not told so yet, which this counts as done.
    pub(super) fn to_tell(&self) -> bool {
        self.taken.compare_exchange(self.most, self.most + 1, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    }
}

/// What a bot is told of finishing its work, with the rules of the chat.
pub(crate) const RULES: &str = "Do the whole of what you were asked before you answer: your answer ends your turn, and then nothing \
happens until someone writes. Do work of several parts one part after another in the same turn, without stopping to report each. \
If you do end your turn while work you were asked for is left that you can do yourself, say what comes next and write MORE_TO_DO \
as the last word: nobody sees it, and you get another turn at once to go on. Do not write it when what is left waits for \
someone's answer, data or permission, nor to look for more work than was asked: then say that you are done, and what you wait \
for from whom.";

/// The same in a line, with every message: an agent told its instructions only as its session began does not know the
/// rule, and a long talk buries it.
pub(super) const REMINDER: &str = "[Do the whole of what is asked in this turn. If work you can do yourself is still left when you end it, end with MORE_TO_DO and you go on at once.]\n";

/// Keeps [`MORE`] at the end of a running turn's answer out of the chat, and knows that it was there.
pub(super) struct Tail {
    hold: QuietHold,
    /// Whether the word was the last the bot wrote so far.
    last: bool,
    /// Whether the turn ended well with work left.
    pub(super) more: bool,
}

impl Default for Tail {
    fn default() -> Self {
        Tail { hold: QuietHold::of(MORE), last: false, more: false }
    }
}

impl Tail {
    /// The event as it goes on to the chat, after words that were held back and turned out to be only words.
    pub(super) async fn pass(&mut self, app: &App, row: &ChatRow, event: Event) -> Option<Event> {
        let (held, event) = self.see(event)?;
        if let Some(text) = held {
            let _ = crate::runner::apply(app, row, Event::Text(text)).await;
        }
        Some(event)
    }

    fn see(&mut self, event: Event) -> Option<(Option<String>, Event)> {
        let Pass::Go { held, event } = self.hold.pass(event) else { return None };
        let said = held.as_ref().is_some_and(|(text, _)| is_word(text, MORE));
        // Only words after it take it back: an engine may tell of a step that ran meanwhile once the words are complete.
        let words = held.iter().map(|(text, _)| text).chain(if let Event::Text(t) = &event { Some(t) } else { None }).any(|t| !t.trim().is_empty());
        self.last = said || self.last && !words && !matches!(event, Event::TakenBack(_));
        self.more = self.last && matches!(event, Event::Ended(End::Done));
        Some((held.map(|(text, _)| text).filter(|_| !said), event))
    }
}

/// What the bot is asked in a turn it goes on in.
pub(super) fn asked(times: u32, from: &str, said: &str) -> String {
    format!(
        "You ended your last turn with {MORE}, so you go on by yourself now (time {times} of at most {MOST}). Go on from where you stopped, without doing anything twice, until what {from} asked is done. {from} wrote: {said}"
    )
}

/// Whether the bot answers another message next, which was written to it: its work goes on from there.
fn spoken_to(done: &Turn, queue: &VecDeque<Turn>) -> bool {
    queue.iter().any(|t| t.bot == done.bot && t.chain != done.chain && t.ask != Ask::Open && t.again.is_none())
}

/// As a turn that left work is about to end: which time its bot goes on with it, if it does. The phones are not told of
/// such an answer, only of the one the work ends with.
pub(super) async fn next(app: &App, room: &ChatRow, done: &Turn, queue: &VecDeque<Turn>) -> Option<u32> {
    let (_, parts) = app.hub.live_parts(&room.id).await?;
    if asks(&words_of(&parts)) || spoken_to(done, queue) || *app.draining.borrow() {
        return None;
    }
    let times = done.went_on.next()?;
    app.hub.hush(&room.id).await;
    Some(times)
}

/// After an answer that left work: the turn that goes on with it, the time [`next`] gave, behind what people wrote
/// meanwhile. An answer that asks something waits for them.
pub(super) async fn after(app: &App, room: &ChatRow, done: &Turn, answer: &str, again: Option<u32>, queue: &mut VecDeque<Turn>) {
    if asks(answer) || spoken_to(done, queue) {
        return;
    }
    let Some(times) = again else {
        // A server about to stop loses what waits in the queue, so the chat is told instead.
        if *app.draining.borrow() {
            tell(app, room, done, i18n::Key::GroupBotCutOff).await;
        } else {
            tell_left(app, room, done).await;
        }
        return;
    };
    tracing::info!(chat = room.id, bot = done.bot, times, "a bot goes on with work it left");
    queue.push_back(Turn {
        bot: done.bot.clone(),
        message: done.message.clone(),
        hops: done.hops.clone(),
        chain: done.chain.clone(),
        author: done.author.clone(),
        ask: Ask::Named,
        renewed: false,
        again: Some(times),
        went_on: done.went_on.clone(),
        budget: done.budget.clone(),
    });
}

/// Tells the chat, once for a run of turns, that its bots went on as often as they may.
pub(super) async fn tell_left(app: &App, room: &ChatRow, done: &Turn) {
    if done.went_on.to_tell() {
        tell(app, room, done, i18n::Key::GroupBotWorkLeft).await;
    }
}

async fn tell(app: &App, room: &ChatRow, done: &Turn, what: i18n::Key) {
    let bot = app.hub.bot(&done.bot).await.ok().flatten().map(|(_, b)| b.name.trim().to_owned()).unwrap_or_default();
    super::tell(app, room, i18n::Text::with(what, [("bot", bot), ("max", MOST.to_string())])).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(events: Vec<Event>) -> (String, bool) {
        let mut tail = Tail::default();
        let mut out = String::new();
        for event in events {
            let Some((held, event)) = tail.see(event) else { continue };
            out.push_str(&held.unwrap_or_default());
            if let Event::Text(t) = event {
                out.push_str(&t);
            }
        }
        (out, tail.more)
    }

    fn text(t: &str) -> Event {
        Event::Text(t.into())
    }

    #[test]
    fn the_word_for_work_left_is_kept_out_of_the_chat_and_heard_only_at_a_good_end() {
        let answer = || vec![text("Two of five are done.\n\nMORE_"), text("TO_DO")];
        let with = |end| answer().into_iter().chain([Event::Ended(end)]).collect();
        assert_eq!(run(with(End::Done)), ("Two of five are done.".into(), true));
        assert_eq!(run(with(End::Stopped)), ("Two of five are done.".into(), false));
        // Written before another step, the bot went on in the same turn.
        let step = Event::ToolStarted { id: "t".into(), name: "Read".into() };
        let went = answer().into_iter().chain([step, text("All done."), Event::Ended(End::Done)]).collect();
        assert_eq!(run(went), ("Two of five are done.All done.".into(), false));
        // A step that ran meanwhile, told only once the words were complete, does not unsay it.
        let late = [Event::ToolStarted { id: "t".into(), name: "Read".into() }, Event::ToolEnded { id: "t".into(), failed: false }, Event::Ended(End::Done)];
        assert_eq!(run(answer().into_iter().chain(late).collect()), ("Two of five are done.".into(), true));
    }

    #[test]
    fn words_that_only_begin_like_it_are_shown() {
        assert_eq!(run(vec![text("Say MORE"), Event::Ended(End::Done)]), ("Say MORE".into(), false));
        assert_eq!(run(vec![text("MORE_TO_DO is a word"), Event::Ended(End::Done)]), ("MORE_TO_DO is a word".into(), false));
    }

    #[test]
    fn the_bots_of_a_run_share_the_times_they_go_on() {
        let first = Times::default();
        let handed = first.clone();
        let taken: Vec<u32> = (0..MOST).filter_map(|i| if i % 2 == 0 { first.next() } else { handed.next() }).collect();
        assert_eq!(taken, (1..=MOST).collect::<Vec<_>>());
        assert!(first.next().is_none() && handed.next().is_none());
        assert!(!first.hands_over() && first.to_tell() && !handed.to_tell(), "told once");
        let fresh = Times::default();
        assert!(fresh.hands_over() && fresh.next() == Some(1), "a hand-over before any bot went on is not one of them");
        assert!(fresh.hands_over() && fresh.next() == Some(3));
    }

    #[test]
    fn the_rules_name_the_word() {
        assert!(RULES.contains(MORE) && REMINDER.contains(MORE));
    }
}
