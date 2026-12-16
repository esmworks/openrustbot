//! A person's turn that ends because the agent took as many steps as one turn may goes on by itself in the next
//! turn, instead of waiting for the person to send "continue": long work (a refactor, a long page of forms) would
//! otherwise stop halfway while nobody looks. A bot goes on so at most [`PER_HOUR`] times an hour, so a task that
//! never ends cannot spend its owner's turns without end; past that the turn ends as before and asks the person.
//! Only the step limit goes on: a usage limit, a refused step or a stop end the turn as they did.

use crate::App;
use crate::hub::ChatRow;
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Turns a bot goes on with by itself in an hour.
pub const PER_HOUR: usize = 5;
const HOUR: Duration = Duration::from_secs(3600);

/// What the turn that ran out of steps says, when the next one goes on with it.
pub const GOING_ON: &str = "The agent took as many steps as it may in one turn, so it goes on in the next turn by itself.";

/// When each bot went on by itself lately.
static WENT_ON: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> = LazyLock::new(Default::default);

/// Whether `bot` may go on by itself now; counts it when it may.
pub fn may_go_on(bot: &str) -> bool {
    counted(&mut WENT_ON.lock().unwrap_or_else(PoisonError::into_inner), bot, Instant::now())
}

fn counted(map: &mut HashMap<String, VecDeque<Instant>>, bot: &str, now: Instant) -> bool {
    let times = map.entry(bot.to_owned()).or_default();
    while times.front().is_some_and(|t| now.duration_since(*t) >= HOUR) {
        times.pop_front();
    }
    if times.len() >= PER_HOUR {
        return false;
    }
    times.push_back(now);
    true
}

/// Whether the turn that ended with `why` goes on by itself: it ran out of steps, a person's message started it, the
/// server is not closing, and its bot has not gone on too often this hour.
pub fn goes_on(app: &App, row: &ChatRow, chat: &str, why: &str) -> bool {
    // While the server drains for a restart a person's turn does not start, so one that went on would only be lost:
    // the turn ends as before and asks the person.
    why == engine::OUT_OF_STEPS
        && row.guest.is_none()
        && !*app.draining.borrow()
        && app.runners.started_by_person(chat)
        && app.runners.app().is_some()
        && may_go_on(&row.bot.id)
}

/// Starts the turn that goes on, once the one that ran out of steps has ended.
pub fn go_on(app: &App, row: &ChatRow) {
    let Some(app) = app.runners.app() else { return };
    let row = row.clone();
    tokio::spawn(async move {
        tracing::info!(chat = row.id, bot = row.bot.id, "the turn ran out of steps; the next goes on by itself");
        app.runners.send(&row, crate::runner::Command::GoOn).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_goes_on_five_times_an_hour_and_again_once_an_hour_passed() {
        let mut map = HashMap::new();
        let start = Instant::now();
        for _ in 0..PER_HOUR {
            assert!(counted(&mut map, "b", start));
        }
        assert!(!counted(&mut map, "b", start + Duration::from_secs(60)), "a sixth in the hour");
        assert!(counted(&mut map, "other", start), "each bot counts its own");
        assert!(counted(&mut map, "b", start + HOUR), "the first has left the hour");
    }
}
