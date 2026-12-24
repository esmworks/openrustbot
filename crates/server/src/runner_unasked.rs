//! A turn the agent starts on its own while the chat is idle: work it left running in the background ended, and it
//! answers about it. The answer is shown in the chat as a turn of its own, as a colleague comes back to say their
//! build finished; until now it was read as the start of the person's next turn and dropped.

use crate::App;
use crate::hub::ChatRow;
use engine::{Driver, Event};

/// What the agent gave while the runner waited on it.
pub(crate) enum Next {
    /// An event of the running turn.
    Event(Option<Event>),
    /// No turn ran, and the agent started answering on its own.
    Unasked,
    /// No turn ran, and work in the background began or ended.
    Background,
}

/// Waits on the running turn's next event, or, while no turn runs, on the agent starting one by itself.
pub(crate) async fn next(driver: &mut Driver, running: bool) -> Next {
    if running {
        Next::Event(driver.next_event().await)
    } else {
        match driver.unasked().await {
            engine::Woke::Answer => Next::Unasked,
            engine::Woke::Background => Next::Background,
        }
    }
}

/// Opens the chat's turn for the answer the driver took up; false, with the answer let go of, when the turn cannot
/// be opened. Nothing was asked, so nothing is sent again if it fails.
pub(crate) async fn open(app: &App, chat: &ChatRow, driver: &mut Driver) -> bool {
    // A limit holds every turn back; the agent's own words are let go of, as before.
    match crate::usage::reached(app, chat).await {
        Ok(Some(_)) => {
            tracing::info!(chat = chat.id, "the agent answered on its own past a spending limit; not shown");
            driver.abandon_unasked();
            return false;
        }
        Ok(None) => {}
        Err(e) => tracing::error!(chat = chat.id, "cannot check the spending limits: {e:#}"),
    }
    if let Err(e) = app.hub.start_turn(chat, &[]).await {
        tracing::error!(chat = chat.id, "cannot open a turn for what the agent said on its own: {e:#}");
        driver.abandon_unasked();
        return false;
    }
    driver.set_person(false);
    app.runners.begin(&chat.id, crate::turn_info::TurnInfo::unasked(app.runners.last_marks(&chat.id)));
    tracing::info!(chat = chat.id, "the agent answers on its own; shown as a turn");
    true
}
