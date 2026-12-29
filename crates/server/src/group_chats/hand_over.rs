//! Bots of a group chat handing the word to each other: a bot an answer names with `@Name` answers next. Each person's
//! message lets them do so [`MAX_HOPS`] times, all the bots together, so they can discuss something at length without
//! a person writing "go on", and a talk that finds no end does not spend its owner's money without one.

use super::go_on::{self, Times};
use super::{Ask, Turn, bots_of, enqueue, scan, tell, text_of};
use crate::App;
use crate::hub::ChatRow;
use protocol::ChatMessage;
use std::collections::VecDeque;

/// Hand-overs after one person's message, all the bots together: ten answers each for two bots.
pub const MAX_HOPS: u32 = 20;
/// Hand-overs after what a bot wrote unasked: no person waits for that talk.
pub(super) const UNASKED_HOPS: u32 = 3;
/// Bots a single answer may hand over to.
const HANDOVERS_PER_ANSWER: usize = 2;

/// After a bot's answer: the bots it names answer next, unless the run of turns has no hand-over left. Then the chat is
/// told, once for a run, and the bot kept from answering is given back: the next message that names no one is for it.
pub(super) async fn after(app: &App, room: &ChatRow, done: &Turn, answer: &ChatMessage, queue: &mut VecDeque<Turn>) -> Option<String> {
    let (named, everyone) = handed_to(&text_of(answer), &bots_of(app, &room.id).await, &done.bot);
    for bot in named {
        if app.hub.use_of(&done.author, &bot).is_none() {
            continue;
        }
        // A bot already waiting to answer reads this answer then, and now has to answer.
        if let Some(waiting) = queue.iter_mut().find(|t| t.bot == bot && (t.again.is_none() || t.chain == done.chain)) {
            waiting.ask = Ask::Named;
            continue;
        }
        if done.hops.next().is_none() {
            if done.hops.to_tell() {
                tell(app, room, i18n::Text::with(i18n::Key::GroupHandOversSpent, [("max", done.hops.most().to_string())])).await;
            }
            return Some(bot);
        }
        if !done.went_on.hands_over() {
            go_on::tell_left(app, room, done).await;
            return Some(bot);
        }
        let ask = if everyone { Ask::Everyone } else { Ask::Named };
        let turn = Turn {
            bot,
            message: answer.clone(),
            hops: done.hops.clone(),
            chain: done.chain.clone(),
            author: done.author.clone(),
            ask,
            renewed: false,
            again: None,
            went_on: done.went_on.clone(),
            budget: done.budget.clone(),
        };
        if !enqueue(app, room, queue, turn).await {
            return None;
        }
    }
    None
}

/// The hand-overs a person's message lets the bots make.
pub(super) fn hops() -> Times {
    Times::of(MAX_HOPS)
}

/// The bots an answer of bot `from` hands over to, and whether it asked every bot: those it names, or the others for
/// `@everyone`, at most [`HANDOVERS_PER_ANSWER`] either way. `@everyone` hands over as naming the others would, so to
/// no more of them: an answer that only quotes a person's `@everyone` does not set every bot of the chat going.
fn handed_to(text: &str, bots: &[(String, String)], from: &str) -> (Vec<String>, bool) {
    let (named, everyone) = scan(text, bots);
    let named = if everyone { bots.iter().map(|(id, _)| id.clone()).collect() } else { named };
    (named.into_iter().filter(|b| b != from).take(HANDOVERS_PER_ANSWER).collect(), everyone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_hands_over_to_two_bots_at_most_even_for_everyone() {
        let b: Vec<(String, String)> = ["Ada", "Kodcu", "Işık", "Deniz"].iter().enumerate().map(|(i, n)| (format!("b{i}"), (*n).to_owned())).collect();
        assert_eq!(handed_to("@herkes bakın", &b, "b0"), (vec!["b1".to_owned(), "b2".to_owned()], true));
        assert_eq!(handed_to("@Deniz @Işık @Kodcu", &b, "b0"), (vec!["b3".to_owned(), "b2".to_owned()], false));
        assert_eq!(handed_to("@Ada kendine", &b, "b0"), (vec![], false));
    }

    #[test]
    fn the_bots_are_told_how_often_they_may_hand_over() {
        assert!(super::super::RULES.contains(&format!("after {MAX_HOPS} following")));
    }
}
