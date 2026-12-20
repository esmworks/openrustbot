//! Which chat a routine's run writes in: the bot's main chat with the person, so the person reads their bot in one
//! place and a run's report reaches them where they talk with it. A chat of its own is opened only by the person.
//!
//! A run there goes on in an agent session of its own, beside the chat's (`routine_session`), on the routine's model
//! and held to looking when the routine only looks, so the chat's own agent stays as it is for the person.
//!
//! The routine's own chat is still where it writes when the person has no main chat with the bot, when the main chat
//! is in the archive, where the person would not see the report, or when a chat app (Telegram, Slack, Discord, Teams)
//! writes into the main chat: the app is sent each bot message there as it is saved, a quiet run's answer before it
//! is taken back. A chat app guest's chat is never taken, as the report is the person's and not the guest's.

use crate::App;
use protocol::Routine;

/// The chat a run of `routine` that `owner` starts now writes in: the owner's main chat with its bot, or the
/// routine's own when the owner has no chat of their own with the bot, it is in the archive, or a chat app writes
/// into it.
pub async fn chat_for_run(app: &App, owner: &str, routine: &Routine) -> anyhow::Result<String> {
    let Some(main) = app.hub.main_chat(owner, &routine.bot).await? else { return Ok(routine.chat.clone()) };
    // `main_chat` takes one in the archive when all are there; `ChatRow::archived` is the bot's archive, not the chat's.
    let archived: bool = sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM chats WHERE id = ?").bind(&main).fetch_one(&app.hub.read).await?;
    if archived {
        return Ok(routine.chat.clone());
    }
    if crate::telegram::linked(app, &main).await || crate::chatapp_out::linked(app, &main).await.is_some() {
        return Ok(routine.chat.clone());
    }
    Ok(main)
}
