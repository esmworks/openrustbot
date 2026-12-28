//! Sums a long chat up while it rests, before the provider forgets it. A signed-in Claude account keeps what a chat
//! sent for an hour; a person who comes back later pays for all of it again with their first word, which for a long
//! chat is most of what a day in it costs. Shortly before the hour is over the chat is read once more, cheaply, and
//! goes on from a summary.
//!
//! Only a chat grown past half its context limit is worth it: a shorter one loses more to the summary than it saves,
//! and a person who set a high limit wants the details kept. One the provider keeps for five minutes is left alone,
//! as most pauses are longer than that.
//!
//! A chat that is nearly full is summed up for the wait, not the price: the agent does it by itself once there is no room
//! left, in the middle of a turn someone waits for, and that takes it a minute or two. One that fills most of its window
//! by the time it rests would come to that within a turn or two, so it is done after a few minutes' rest, before the
//! person is back. For Codex, which tells no hour, this is the only reason.
//!
//! A chat being summed up answers nobody, so the summing up gives way to whatever comes: a person who writes in that
//! moment would wait minutes for a saving they did not ask for.

use crate::App;
use crate::hub::ChatRow;
use crate::runner::Command;
use engine::{Driver, End, Event, Held, Notice};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

/// How long a chat rests before it is summed up, leaving the summing up time to end within the provider's hour.
pub const AFTER: Duration = Duration::from_secs(50 * 60);
/// How long a nearly full chat rests first: a person still writing back and forth keeps the whole of it.
pub const AFTER_FULL: Duration = Duration::from_secs(5 * 60);
/// By the clock on the wall, how much later it is still worth it. A computer that slept meanwhile wakes with the timer
/// where it was, and the provider's hour gone.
const LATE: i64 = 7 * 60 * 1000;
/// How long the summing up may take.
const TAKES: Duration = Duration::from_secs(5 * 60);

/// Since when the chat's own agent rests.
#[derive(Default)]
pub(crate) struct Resting {
    works: bool,
    since: Option<(Instant, i64)>,
    /// How long it is to have rested before the next try, once one found that the chat could not be summed up then.
    next: Option<Duration>,
    /// What came while the chat was summed up, for the runner to take before anything else.
    came: Option<Command>,
}

impl Resting {
    /// Follows whether the chat's own agent `works`, and tells when the chat is to be summed up, if it is.
    pub(crate) fn due(&mut self, app: &App, driver: &Driver, works: bool) -> Option<Instant> {
        if works {
            (self.works, self.since, self.next) = (works, None, None);
            return None;
        }
        if std::mem::take(&mut self.works) {
            self.since = Some((Instant::now(), crate::now_ms()));
        }
        let held = driver.held()?;
        self.since.map(|(at, _)| at + self.next.unwrap_or_else(|| after(app, held)))
    }

    /// Whether a command that came while the chat was summed up is still to be taken.
    pub(crate) fn has_command(&self) -> bool {
        self.came.is_some()
    }

    /// The next command for the chat's runner.
    pub(crate) async fn next(&mut self, rx: &mut UnboundedReceiver<Command>) -> Option<Command> {
        match self.came.take() {
            Some(came) => Some(came),
            None => rx.recv().await,
        }
    }

    /// Sums the chat up now on the account `on`, once for each rest; where it cannot be done yet, it is tried again
    /// ([`next_try`]). A command that comes meanwhile ends it, and is the next one the
    /// runner takes.
    pub(crate) async fn sum_up(&mut self, app: &App, chat: &ChatRow, driver: &mut Driver, on: Option<&str>, rx: &mut UnboundedReceiver<Command>) {
        let (Some((at, since)), Some(held)) = (self.since.take(), driver.held()) else { return };
        // Past the provider's hour nothing is saved any more; a full thread is as full later.
        let late = !held.nearly_full() && crate::now_ms() - since > after(app, held).as_millis() as i64 + LATE;
        if late {
            return;
        }
        if !worth_it(app, chat, driver, held).await {
            self.next = next_try(at.elapsed(), held, hour(app));
            self.since = self.next.map(|_| (at, since));
            return;
        }
        let held = held.tokens();
        let mut stopping = app.stopping.subscribe();
        let done = tokio::select! {
            done = tokio::time::timeout(TAKES, turn(app, chat, driver, on, rx)) => done.unwrap_or_else(|_| Err(anyhow::anyhow!("it took too long"))),
            _ = crate::stopped(&mut stopping) => Err(anyhow::anyhow!("the server is stopping")),
        };
        match done {
            Ok(Some(came)) => {
                tracing::info!(chat = chat.id, held, "summing up a chat at rest gave way to what came");
                self.came = Some(came);
                leave(app, chat, driver).await;
            }
            Ok(None) => tracing::info!(chat = chat.id, held, left = driver.held().map(Held::tokens), "summed up a chat at rest"),
            Err(e) => {
                tracing::warn!(chat = chat.id, held, "a chat at rest was not summed up: {e:#}");
                leave(app, chat, driver).await;
            }
        }
    }
}

/// Lets go of a summing up that did not come to its end; the session is as it was, for the next turn.
async fn leave(app: &App, chat: &ChatRow, driver: &mut Driver) {
    if let Some(used) = driver.leave_summary().await
        && let Err(e) = crate::usage::record_in(app, chat, &summary_id(), &used).await
    {
        tracing::warn!(chat = chat.id, "cannot keep what a summary used: {e:#}");
    }
}

fn summary_id() -> String {
    format!("summary-{}", uuid::Uuid::now_v7())
}

fn hour(app: &App) -> Duration {
    Duration::from_secs(app.runners.summary_after_secs.load(Ordering::Relaxed))
}

fn after(app: &App, held: Held) -> Duration {
    rests(held, hour(app))
}

/// How long a chat that holds as much rests first, where one the provider keeps for an hour rests for `hour`.
fn rests(held: Held, hour: Duration) -> Duration {
    match held {
        Held::ForAnHour { .. } if !held.nearly_full() => hour,
        Held::ForAnHour { .. } | Held::Of { .. } => hour.min(AFTER_FULL),
    }
}

/// How long a chat that has `rested` and could not be summed up is to have rested before the next try, if there is one.
/// A few minutes in, what stands in the way often passes (an account at its limit, work left running), so a nearly full
/// chat is looked at again every few minutes, for the last time when any other would be.
fn next_try(rested: Duration, held: Held, hour: Duration) -> Option<Duration> {
    held.nearly_full().then(|| (rested + AFTER_FULL).min(hour)).filter(|next| *next > rested)
}

/// Whether so much is held that summing it up now saves a cost or a wait later, and the chat's account can take it.
async fn worth_it(app: &App, chat: &ChatRow, driver: &Driver, held: Held) -> bool {
    let now = crate::now_ms();
    let enough = match held {
        Held::ForAnHour { tokens, .. } => {
            tokens >= crate::usage::agent_cache(app).await.1 / 2 && crate::turn_trouble::all_rest_until(&app.runners.resting, &chat.engine, &chat.bot, chat.bot.model.as_deref(), now).is_none()
        }
        Held::Of { .. } => held.nearly_full() && crate::plan_gate::held_until(app, chat, now).await.is_none(),
    };
    enough
        && chat.bot.paused != Some(true)
        && !*app.draining.borrow()
        && !driver.works_in_background()
        && matches!(crate::usage::reached(app, chat).await, Ok(None))
}

/// The turn that sums the chat up. It is no turn of the chat: it shows no answer, and only what it used and that it
/// was done are kept. A command that came before it ended.
async fn turn(app: &App, chat: &ChatRow, driver: &mut Driver, on: Option<&str>, rx: &mut UnboundedReceiver<Command>) -> anyhow::Result<Option<Command>> {
    if !driver.sum_up().await? {
        return Ok(None);
    }
    let id = summary_id();
    loop {
        let event = tokio::select! {
            event = driver.next_event() => event,
            came = rx.recv() => match came {
                // Nothing waits to be taken back: the chat is summed up only when all that was written is answered.
                Some(Command::Unqueue { done, .. }) => {
                    let _ = done.send(false);
                    continue;
                }
                came => return Ok(Some(came.unwrap_or(Command::Close))),
            },
        };
        let Some(event) = event else { anyhow::bail!("the agent went away") };
        match event {
            Event::Usage(usage) => crate::usage::record_in(app, chat, &id, &usage).await?,
            event @ Event::Plan(_) => crate::plan::heard(app, chat, on, &event).await,
            event @ Event::Notice(Notice::Compacted) => {
                crate::runner::apply(app, chat, event).await;
            }
            Event::Ended(End::Done) => return Ok(None),
            Event::Ended(End::Stopped) => anyhow::bail!("it was stopped"),
            Event::Ended(End::Failed(why)) => anyhow::bail!("{why}"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nearly_full_chat_rests_minutes_and_one_with_room_left_the_providers_hour() {
        let window = 200_000;
        assert_eq!(rests(Held::ForAnHour { tokens: 149_999, window }, AFTER), AFTER);
        assert_eq!(rests(Held::ForAnHour { tokens: 156_000, window }, AFTER), AFTER_FULL);
        assert_eq!(rests(Held::ForAnHour { tokens: 156_000, window: 1_000_000 }, AFTER), AFTER);
        assert_eq!(rests(Held::Of { tokens: 10, window }, AFTER), AFTER_FULL);
    }

    #[test]
    fn a_nearly_full_chat_that_could_not_be_summed_up_is_tried_again_until_the_hour() {
        let full = Held::ForAnHour { tokens: 156_000, window: 200_000 };
        let minutes = |n: u64| Duration::from_secs(n * 60);
        assert_eq!(next_try(minutes(5), full, AFTER), Some(minutes(10)));
        assert_eq!(next_try(minutes(47), full, AFTER), Some(AFTER));
        assert_eq!(next_try(AFTER, full, AFTER), None);
        assert_eq!(next_try(AFTER, Held::ForAnHour { tokens: 120_000, window: 200_000 }, AFTER), None);
        assert_eq!(next_try(minutes(5), Held::Of { tokens: 10, window: 200_000 }, AFTER), None);
    }
}
