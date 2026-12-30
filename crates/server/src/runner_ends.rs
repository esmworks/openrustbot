//! How a turn's end is saved, and saved again while the database refuses it; the goal the person set (`person_goal`)
//! goes on or ends with it.

use crate::App;
use engine::End;
use std::sync::Arc;

/// Ends the chat's running turn with `end`: its message, or none when there was no turn or its end could not be saved,
/// which is then tried again ([`save_ends_later`]).
pub(crate) async fn end_turn(app: &App, chat: &str, end: &End) -> Option<protocol::ChatMessage> {
    let goal = crate::person_goal::at_end(app, chat, end).await;
    let message = app.hub.end_turn(chat, end).await.unwrap_or_else(|e| {
        tracing::error!(chat, "cannot save the end of a turn: {e:#}");
        save_ends_later(app);
        None
    });
    crate::person_goal::ended(app, chat, goal).await;
    message
}

/// Tries again, for a while, to save the ends of turns the database refused (a full disk), so the chats stop showing
/// them as running once it takes writes again; a restart closes what is still left. The server is not kept for it.
pub(crate) fn save_ends_later(app: &App) {
    let Some(app) = app.runners.app().map(|a| Arc::downgrade(&a)) else { return };
    tokio::spawn(async move {
        for _ in 0..120 {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let Some(app) = app.upgrade() else { return };
            if app.hub.save_unsaved_ends().await {
                return;
            }
        }
    });
}
