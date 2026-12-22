//! What a changed bot's chats do after the change is saved: a running agent keeps the instructions and model it
//! started with until it is started again; paused, the running turns stop and what is written waits; resumed, the
//! words that waited are handed over.

use crate::App;
use crate::runner::Command;

/// Starts each of `bot`'s chats again after a change, stopping them when it was paused (`paused == Some(true)`) and
/// handing them what was written while it was paused (`Some(false)`, with `paused_at`).
///
/// The change is saved by now, so a chat that cannot be reached is told in the log and the others still follow: a
/// resumed bot that stopped at one chat would never hand the rest their held words, since resuming it again changes
/// nothing.
pub(crate) async fn follow(app: &App, bot: &str, paused: Option<bool>, paused_at: Option<i64>) {
    let chats = app.hub.bot_chats(bot).await.unwrap_or_else(|e| {
        tracing::error!(bot, "cannot list a changed bot's chats: {e:#}");
        vec![]
    });
    for chat in chats {
        let row = match app.hub.chat(&chat).await {
            Ok(Some(row)) => row,
            Ok(None) => continue,
            Err(e) => {
                tracing::error!(chat, "cannot read a changed bot's chat: {e:#}");
                continue;
            }
        };
        if paused == Some(true) {
            app.runners.stop(&row.id).await;
        }
        app.runners.reload(&row).await;
        if paused == Some(false)
            && let Some(since) = paused_at
            && let Err(e) = hand_held_words(app, &row, since).await
        {
            tracing::error!(chat, "cannot hand a resumed bot the words held for it: {e:#}");
        }
    }
}

/// Gives a bot what was written to it in a chat that nothing answered since `since`: while it was paused, or while the
/// server stopped with the words waiting. Words that wait together are answered in one turn.
pub(crate) async fn hand_held_words(app: &App, chat: &crate::hub::ChatRow, since: i64) -> anyhow::Result<()> {
    app.this_mac.handing_held(&chat.id);
    let held = crate::asked_words::held_words(app, &chat.id, since).await?;
    // A part of the page they pointed at while the bot was paused still waits for the bot to be told of it.
    // Only the bot's owner watches its browser.
    let theirs = chat.bot.owner.as_deref().is_none_or(|o| o == chat.owner) && held.iter().any(|(author, _)| *author == chat.owner);
    let mut pointed = (theirs && app.browsers.pointed(&chat.bot.id)).then(|| app.browsers.looked_at_note(&chat.bot.id)).flatten();
    if pointed.is_some() {
        app.browsers.point(&chat.bot.id, None);
    }
    for (author, parts) in held {
        let mut words = vec![];
        let mut files = vec![];
        for part in parts {
            match part {
                protocol::Part::Text { text } => words.push(text),
                protocol::Part::File { id, .. } => files.extend(crate::files::get(app, &author, &id).await?),
                _ => {}
            }
        }
        let handed = crate::files::hand_to_agent(app, chat, &author, &files).await?;
        let about = if author == chat.owner { pointed.take() } else { None }.unwrap_or_default();
        let said = format!("{}{handed}", words.join("\n"));
        app.runners.send(chat, Command::Message(format!("{about}{}", said.trim_start()))).await;
    }
    Ok(())
}
