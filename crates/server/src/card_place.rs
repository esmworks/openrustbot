//! Where a card shows when a bot asks the person something while it answers another bot. It answers in the chat in
//! which the two bots talk, which the person does not read, so the card shows instead where the work began: the chat
//! of the bot that asked, while the person is at work with it there. Work no person started there (a routine's run,
//! a follow-up) has nobody looking at that chat, so the card goes to the manager the asking bot reports to, in the
//! person's main chat with it, where the person deals with the team; without a manager it stays in the asking chat.
//! Down a chain of bots asking bots, every card goes where the first one's went.

use crate::App;
use crate::hub::ChatRow;

/// Where the cards of a turn in `chat` that another bot started from `asking` show, or `None` for `chat` itself: a
/// chat that is not one between two bots is read by the person already. `by_person` is whether the person's message
/// started the asking turn.
pub async fn find(app: &App, chat: &ChatRow, asking: &str, by_person: bool) -> Option<String> {
    if !between_bots(app, &chat.id).await {
        return None;
    }
    // The asking chat's own turn, still waiting on this one or done, settled where its cards go when it started.
    if let Some(place) = app.hub.card_place(asking) {
        return Some(place);
    }
    let asker = match app.hub.chat(asking).await {
        Ok(Some(row)) => row,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!(chat = asking, "cannot read the chat a bot asked from: {e:#}");
            return None;
        }
    };
    // A chat between bots whose turn has ended: the asking bot's main chat stands for it.
    let begun = if between_bots(app, asking).await {
        main_chat(app, &asker.owner, &asker.bot.id).await?
    } else {
        asking.to_owned()
    };
    if asker.group || (begun == asking && by_person) {
        return Some(begun);
    }
    Some(manager_chat(app, &asker.owner, &asker.bot).await.unwrap_or(begun))
}

/// Whether `chat` is one in which a bot writes to another.
async fn between_bots(app: &App, chat: &str) -> bool {
    sqlx::query_scalar::<_, Option<String>>("SELECT from_bot FROM chats WHERE id = ?")
        .bind(chat)
        .fetch_optional(&app.hub.read)
        .await
        .ok()
        .flatten()
        .flatten()
        .is_some()
}

/// The person's main chat with the manager `bot` reports to, while that bot is a manager and not archived.
async fn manager_chat(app: &App, owner: &str, bot: &protocol::Bot) -> Option<String> {
    let id = bot.reports_to.as_deref().filter(|m| !m.is_empty() && *m != bot.id)?;
    let (_, manager) = app.hub.bot(id).await.ok().flatten()?;
    if manager.manager != Some(true) || manager.archived == Some(true) {
        return None;
    }
    main_chat(app, owner, &manager.id).await
}

/// The person's main chat with `bot`, unless it is in the archive, where they would not see a card.
async fn main_chat(app: &App, owner: &str, bot: &str) -> Option<String> {
    let id = app.hub.main_chat(owner, bot).await.ok().flatten()?;
    let row = app.hub.chat(&id).await.ok().flatten()?;
    (!row.archived).then_some(id)
}
