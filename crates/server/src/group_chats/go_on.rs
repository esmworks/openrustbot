//! A bot whose work in a group chat is not finished as its turn ends goes on with it by itself. A model likes to end
//! its turn after one part of a long work, to report it; in a chat of its own a bot has a goal for that (`turn_goal`),
//! but a group chat's bots have none of the server's tools, so there a person had to write "go on" after every part.
//!
//! The bot says so itself: [`MORE`] as the last word of its answer, which nobody sees. Then it gets another turn for
//! the same message, at most [`MOST`] times, so work without an end does not spend its owner's money without one; the
//! chat is told when that is why it stopped. What a person writes goes first, and Stop ends it: the turns it would
//! have started are not started.

use super::{Ask, Turn, asks};
use crate::App;
use crate::hub::ChatRow;
use crate::quiet_hold::{Pass, QuietHold, is_word};
use engine::{End, Event};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// What a bot writes last when work it can do is left.
pub(super) const MORE: &str = "MORE_TO_DO";
/// Turns the bots go on by themselves after one message, all of them together.
pub const MOST: u32 = 10;

/// How many of them a run of turns took, shared by its turns: a bot handed the work does not begin the count again.
#[derive(Debug, Clone, Default)]
pub(super) struct Times(Arc<AtomicU32>);

impl Times {
    /// The next time, when one is left.
    fn next(&self) -> Option<u32> {
        self.0.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < MOST).then_some(n + 1)).ok().map(|n| n + 1)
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
    /// Whether the turn ended well with work left.
    pub(super) more: bool,
}

impl Default for Tail {
    fn default() -> Self {
        Tail { hold: QuietHold::of(MORE), more: false }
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
        // Before another step the word says nothing: the bot goes on in this turn.
        let said = held.as_ref().is_some_and(|(text, _)| is_word(text, MORE));
        self.more |= said && matches!(event, Event::Ended(End::Done));
        Some((held.map(|(text, _)| text).filter(|_| !said), event))
    }
}

/// What the bot is asked in a turn it goes on in.
pub(super) fn asked(times: u32, from: &str, said: &str) -> String {
    format!(
        "You ended your last turn with {MORE}, so you go on by yourself now (time {times} of at most {MOST}). Go on from where you stopped, without doing anything twice, until what {from} asked is done. {from} wrote: {said}"
    )
}

/// After an answer that left work: the turn that goes on with it, unless someone wrote meanwhile, whose message goes
/// first, or the answer asks something, which waits for them.
pub(super) async fn after(app: &App, room: &ChatRow, done: &Turn, answer: &str, queue: &mut VecDeque<Turn>) {
    if asks(answer) || queue.iter().any(|t| t.chain != done.chain) {
        return;
    }
    // A server about to stop loses what waits in the queue, so the chat is told instead.
    let draining = *app.draining.borrow();
    let Some(times) = (if draining { None } else { done.went_on.next() }) else {
        let bot = app.hub.bot(&done.bot).await.ok().flatten().map(|(_, b)| b.name.trim().to_owned()).unwrap_or_default();
        let note = if draining {
            i18n::Text::with(i18n::Key::GroupBotCutOff, [("bot", bot)])
        } else {
            i18n::Text::with(i18n::Key::GroupBotWorkLeft, [("bot", bot), ("max", MOST.to_string())])
        };
        if let Err(e) = app.hub.add_system_message(&room.id, &note.render(app.locale_of(&room.owner))).await {
            tracing::error!(chat = room.id, "cannot say that a bot stopped with work left: {e:#}");
        }
        return;
    };
    tracing::info!(chat = room.id, bot = done.bot, times, "a bot goes on with work it left");
    queue.push_back(Turn {
        bot: done.bot.clone(),
        message: done.message.clone(),
        depth: done.depth,
        chain: done.chain.clone(),
        author: done.author.clone(),
        ask: Ask::Named,
        renewed: false,
        again: Some(times),
        went_on: done.went_on.clone(),
        budget: done.budget.clone(),
    });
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
    }

    #[test]
    fn the_rules_name_the_word() {
        assert!(RULES.contains(MORE) && REMINDER.contains(MORE));
    }
}
