//! Where a card shows when a bot asks the person something while it answers another bot. It answers in the chat in
//! which the two bots talk, which the person does not read, so the card shows instead where the work began: the chat
//! the asking bot wrote from, as the person's own chat with it or the one its routine runs in. Down a chain of bots
//! asking bots, every card goes where the first one's went.

use crate::App;
use crate::hub::{ChatRow, Hub};

impl Hub {
    /// Has the cards of `chat`'s running turn show in `place`, or with `None` in `chat` itself again.
    pub fn set_card_place(&self, chat: &str, place: Option<String>) {
        let mut places = self.card_places.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match place.filter(|p| p != chat) {
            Some(place) => places.insert(chat.to_owned(), place),
            None => places.remove(chat),
        };
    }

    /// Where the cards of `chat`'s running turn show, when somewhere else.
    pub fn card_place(&self, chat: &str) -> Option<String> {
        self.card_places.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).cloned()
    }
}

/// Settles where the cards of a turn in `chat` show, which another bot started from `asking` when there is one: where
/// the person reads.
pub async fn settle(app: &App, chat: &ChatRow, asking: Option<&str>) {
    let place = match asking {
        Some(asking) => find(app, chat, asking).await,
        None => crate::group_chats::desks::read_in(app, &chat.id).await,
    };
    app.hub.set_card_place(&chat.id, place);
}

/// Settles where the cards of a turn in `chat` that no bot asked for show (the agent answering on its own, when its
/// background work is done): in a chat between bots, the main chat of the bot that writes to it, as for a turn asked
/// from a chat between bots that has ended; at a desk, its group chat. Without this its card would show where the
/// person does not read.
pub async fn settle_unasked(app: &App, chat: &ChatRow) {
    let place = match writer_of(app, &chat.id).await {
        Some(from) => main_chat(app, &chat.owner, &from).await,
        None => crate::group_chats::desks::read_in(app, &chat.id).await,
    };
    app.hub.set_card_place(&chat.id, place);
}

/// Where the cards of a turn in `chat` that another bot started from `asking` show, or `None` for `chat` itself: a
/// chat that is not one between two bots is read by the person already.
pub async fn find(app: &App, chat: &ChatRow, asking: &str) -> Option<String> {
    // A bot working for a group chat at its desk (`group_chats::desks`), which the person does not read either.
    if let Some(room) = crate::group_chats::desks::read_in(app, &chat.id).await {
        return Some(room);
    }
    if !between_bots(app, &chat.id).await {
        return None;
    }
    // The asking chat's own turn, still waiting on this one or done, settled where its cards go when it started.
    if let Some(place) = app.hub.card_place(asking) {
        return Some(place);
    }
    if !between_bots(app, asking).await {
        return Some(asking.to_owned());
    }
    // A chat between bots whose turn has ended: the asking bot's main chat stands for it.
    let asker = match app.hub.chat(asking).await {
        Ok(Some(row)) => row,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!(chat = asking, "cannot read the chat a bot asked from: {e:#}");
            return None;
        }
    };
    main_chat(app, &asker.owner, &asker.bot.id).await
}

/// Whether `chat` is one in which a bot writes to another.
async fn between_bots(app: &App, chat: &str) -> bool {
    writer_of(app, chat).await.is_some()
}

/// The bot that writes to the bot of `chat`, when it is a chat between bots.
async fn writer_of(app: &App, chat: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>("SELECT from_bot FROM chats WHERE id = ?").bind(chat).fetch_optional(&app.hub.read).await.ok().flatten().flatten()
}

/// The person's main chat with `bot`, unless it is in the archive, where they would not see a card.
async fn main_chat(app: &App, owner: &str, bot: &str) -> Option<String> {
    let id = app.hub.main_chat(owner, bot).await.ok().flatten()?;
    match app.hub.chat_in_archive(&id).await {
        Ok(archived) => (!archived).then_some(id),
        Err(e) => {
            tracing::warn!(chat = id, "cannot read whether a bot's main chat is in the archive: {e:#}");
            None
        }
    }
}
