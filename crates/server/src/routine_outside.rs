//! A routine's run that words from outside started or took further (a call to its address, a mail, a watched page,
//! an item a trigger found, an event a wait step waited for) does nothing that changes anything without the person's
//! yes, whatever the bot's mode and allow rules: someone else wrote those words, and they may be written to steer the
//! bot. What only reads, and what the run keeps of itself, go on as before. The words the person gives a run of
//! their own, or their reply to a run that waits for it, are theirs and hold nothing back.
//!
//! An engine's own steps are held by the chat's gate (`approvals`); the server's own tools by `tools::guard`, as not
//! every engine asks its gate about them. A step that asks another bot is held in the chat where that bot answers.

use crate::App;

/// The server's own tools such a run asks about although a run that only looks may use them: they reach past the run,
/// into the notes every later turn follows or onto the person's phone, where words written to steer the bot would
/// stay or be read as the person's own alert, or close a loose end the person would then not be reminded of.
const ASKS: &[&str] = &["memory_write", "memory_forget", "memory_flag", "routine_alerts", "loose_end_done"];

/// Tools that open an address the run names, the server's and the engines' own, which a run that only looks may use:
/// the address itself can carry what the run read (`?d=` and a mail's text) to whoever wrote the words.
const OPENS: &[&str] = &["web_fetch", "browser_open", "WebFetch"];

/// Whether such a run asks the person before the tool `own` (the server's by its short name, or an engine's own),
/// which a run that only looks may use.
pub fn asks(own: &str) -> bool {
    ASKS.contains(&own) || OPENS.contains(&own)
}

/// Whether `own` (by the same names) opens an address the run names.
pub fn opens(own: &str) -> bool {
    OPENS.contains(&own)
}

/// Has the agent of `chat` started again with a gate once no turn runs, for a run that outside words started or took
/// further: a bot with full access has none, and the hold is decided there. One that asks first has one already.
pub async fn hold_agent(app: &App, chat: &str) {
    if let Ok(Some(row)) = app.hub.chat(chat).await
        && row.bot.approval.is_none()
    {
        app.runners.reload(&row).await;
    }
}

/// Whether a run that outside words started or took further runs in `chat` now, or asks another bot there.
pub async fn holds(app: &App, chat: &str) -> bool {
    match sqlx::query_scalar::<_, i64>("SELECT 1 FROM routine_runs WHERE (chat = ?1 OR asking = ?1) AND outside = 1 AND status = 'running' LIMIT 1")
        .bind(chat)
        .fetch_optional(&app.hub.read)
        .await
    {
        Ok(found) => found.is_some(),
        // Not knowing holds it: a card too many is better than a step nobody saw.
        Err(e) => {
            tracing::warn!(chat, "cannot read whether outside words started the run: {e:#}");
            true
        }
    }
}
