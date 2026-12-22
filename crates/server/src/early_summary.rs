//! Sums a long chat up while it rests, before the provider forgets it. A signed-in Claude account keeps what a chat
//! sent for an hour; a person who comes back later pays for all of it again with their first word, which for a long
//! chat is most of what a day in it costs. Shortly before the hour is over the chat is read once more, cheaply, and
//! goes on from a summary.
//!
//! Only a chat grown past half its context limit is worth it: a shorter one loses more to the summary than it saves,
//! and a person who set a high limit wants the details kept. One the provider keeps for five minutes is left alone,
//! as most pauses are longer than that.

use crate::App;
use crate::hub::ChatRow;
use engine::{Driver, End, Event, Notice};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::time::Instant;

/// How long a chat rests before it is summed up, leaving the summing up time to end within the provider's hour.
pub const AFTER: Duration = Duration::from_secs(50 * 60);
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
}

impl Resting {
    /// Follows whether the chat's own agent `works`, and tells when the chat is to be summed up, if it is.
    pub(crate) fn due(&mut self, app: &App, driver: &Driver, works: bool) -> Option<Instant> {
        if works {
            *self = Resting { works, since: None };
            return None;
        }
        if std::mem::take(&mut self.works) {
            self.since = Some((Instant::now(), crate::now_ms()));
        }
        driver.kept_an_hour()?;
        self.since.map(|(at, _)| at + after(app))
    }

    /// Sums the chat up now, once for each rest. What is written to it meanwhile waits for the end of it.
    pub(crate) async fn sum_up(&mut self, app: &App, chat: &ChatRow, driver: &mut Driver) {
        let Some((_, since)) = self.since.take() else { return };
        if crate::now_ms() - since > after(app).as_millis() as i64 + LATE || !worth_it(app, chat, driver).await {
            return;
        }
        let held = driver.kept_an_hour().unwrap_or(0);
        let mut stopping = app.stopping.subscribe();
        let done = tokio::select! {
            done = tokio::time::timeout(TAKES, turn(app, chat, driver)) => done.unwrap_or_else(|_| Err(anyhow::anyhow!("it took too long"))),
            _ = crate::stopped(&mut stopping) => Err(anyhow::anyhow!("the server is stopping")),
        };
        match done {
            Ok(()) => tracing::info!(chat = chat.id, held, left = driver.kept_an_hour(), "summed up a chat at rest"),
            Err(e) => {
                // The session is as it was; the next turn takes it up in a new process.
                tracing::warn!(chat = chat.id, held, "a chat at rest was not summed up: {e:#}");
                driver.close().await;
            }
        }
    }
}

fn after(app: &App) -> Duration {
    Duration::from_secs(app.runners.summary_after_secs.load(Ordering::Relaxed))
}

async fn worth_it(app: &App, chat: &ChatRow, driver: &Driver) -> bool {
    let (_, limit) = crate::usage::agent_cache(app).await;
    chat.bot.paused != Some(true)
        && !*app.draining.borrow()
        && !driver.works_in_background()
        && driver.kept_an_hour().is_some_and(|held| held >= limit / 2)
        && crate::turn_trouble::all_rest_until(&app.runners.resting, &chat.bot, crate::now_ms()).is_none()
        && matches!(crate::usage::reached(app, chat).await, Ok(None))
}

/// The turn that sums the chat up. It is no turn of the chat: it shows no answer, and only what it used and that it
/// was done are kept.
async fn turn(app: &App, chat: &ChatRow, driver: &mut Driver) -> anyhow::Result<()> {
    if !driver.sum_up().await? {
        return Ok(());
    }
    let id = format!("summary-{}", uuid::Uuid::now_v7());
    while let Some(event) = driver.next_event().await {
        match event {
            Event::Usage(usage) => crate::usage::record_in(app, chat, &id, &usage).await?,
            event @ (Event::Notice(Notice::Compacted) | Event::Plan(_)) => {
                crate::runner::apply(app, chat, event).await;
            }
            Event::Ended(End::Done) => return Ok(()),
            Event::Ended(End::Stopped) => anyhow::bail!("it was stopped"),
            Event::Ended(End::Failed(why)) => anyhow::bail!("{why}"),
            _ => {}
        }
    }
    anyhow::bail!("the agent went away")
}
