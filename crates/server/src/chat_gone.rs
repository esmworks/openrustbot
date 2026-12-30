//! What the server keeps in memory about a chat goes with the chat. Each of these is small, but a server makes and
//! deletes chats for as long as it runs, and nothing else would take out what is kept under the id of one that is gone.

use crate::App;
use std::sync::PoisonError;

/// Forgets `chat`, which was deleted and whose runner is closed.
pub(crate) fn forget(app: &App, chat: &str) {
    app.runners.forget(chat);
    app.long_calls.turn_ended(chat);
    app.hub.set_card_place(chat, None);
    crate::push::chat_gone(app, chat);
    app.chatapps.reacted.lock().unwrap_or_else(PoisonError::into_inner).remove(chat);
    crate::beside_chat::chat_gone(chat);
    crate::site_connections::chat_gone(chat);
    crate::turn_goal::chat_gone(chat);
    app.goals.forget(chat);
}
