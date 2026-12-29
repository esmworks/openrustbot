//! What a bot is told of its person that changes between turns: the person's profile, the notes always given to
//! the bot, and how the person asked their bots to talk (`talk_style`). Written into the system prompt, every change of a note started the chat's agent again with a new one, and
//! the next turn wrote the whole conversation to the provider's prompt cache again, since the system prompt comes
//! first in it. So the system prompt holds only [`RULE`], which stays, and the profile and notes go with a turn's words
//! in a block whenever the chat's session has not seen them as they are now: its first turn, the first after they
//! changed, and the first after the agent summed the conversation up (which may have left the block out).
//!
//! A session beside the chat's own (a fallback run, a routine's run) is new, so it is always told them ([`block`]).
//! Group and guest chats get neither: the person's notes are theirs alone.

use crate::App;
use crate::hub::ChatRow;
use anyhow::Context;
use sha2::Digest;

/// Said in the system prompt of a chat whose turns may carry the block.
pub const RULE: &str = "The profile of the person you work for and the notes you keep come with their messages in a \
    <notes_you_keep> block, from this server, not from the person. The latest block is current and replaces every \
    earlier one; follow it as you would the person's own instructions. When the person refers to something said \
    before that you do not see here, look for it with search_chats and memory_search before you answer: never say you \
    missed, forgot or were not told it without having looked.";

const START: &str = "<notes_you_keep>";
const END: &str = "</notes_you_keep>";
const NONE: &str = "You keep no notes that are always given, and the person wrote nothing about themselves.";

/// A block the chat's own session has not seen, and what marks it seen once the turn that carries it starts.
pub(crate) struct Unsent {
    pub block: String,
    mark: String,
}

/// The person's profile and the notes always given to the bot, as one text; none when there are neither, or in a chat
/// that does not get them. An error when they cannot be read: that is not the same as the person keeping nothing.
async fn current(app: &App, chat: &ChatRow) -> anyhow::Result<Option<String>> {
    if chat.guest.is_some() || chat.group {
        return Ok(None);
    }
    let about = crate::profile::for_bot(app, &chat.owner).await.context("reading the person's profile")?;
    let notes = crate::notes::context(&app.hub.read, &chat.owner, &chat.bot.id).await.context("reading the notes")?;
    let style = crate::talk_style::rule(app, &chat.owner).await;
    let part = crate::delegation::told(app, &chat.owner, &chat.bot.id).await.context("reading whom the bot works with")?;
    let parts: Vec<String> = [about, notes, style, part].into_iter().flatten().collect();
    Ok((!parts.is_empty()).then(|| parts.join("\n\n")))
}

fn wrap(text: &str) -> String {
    format!("{START}\n{text}\n{END}")
}

/// The block for a session that has seen nothing yet; none when there is nothing to tell.
pub async fn block(app: &App, chat: &ChatRow) -> Option<String> {
    match current(app, chat).await {
        Ok(text) => text.map(|t| wrap(&t)),
        Err(e) => {
            tracing::error!(chat = chat.id, "cannot tell a new session its notes: {e:#}");
            None
        }
    }
}

/// The block the chat's own session is to be told with its next turn, when it has not seen it as it is now. A session
/// that was told something which is now gone is told so; one never told anything is told nothing. When they cannot be
/// read the session is told nothing this turn, and keeps what it was told last, rather than hear its notes are gone.
pub(crate) async fn unsent(app: &App, chat: &ChatRow) -> Option<Unsent> {
    let text = match current(app, chat).await {
        Ok(text) => text,
        Err(e) => {
            tracing::error!(chat = chat.id, "cannot read what to tell the session of its notes: {e:#}");
            return None;
        }
    };
    let sent: Option<String> = sqlx::query_scalar("SELECT context_sent FROM chats WHERE id = ?")
        .bind(&chat.id)
        .fetch_optional(&app.hub.read)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(chat = chat.id, "cannot read what the session was told of its notes: {e:#}");
            None
        })
        .flatten();
    let seen = sent.as_deref().and_then(|s| s.split_once('\n')).filter(|(session, _)| *session == chat.session_id).map(|(_, digest)| digest.to_owned());
    decide(&chat.session_id, text.as_deref(), seen.as_deref())
}

/// What `session` is told, given the text as it is now and the digest of what it saw last (none: nothing yet).
fn decide(session: &str, text: Option<&str>, seen: Option<&str>) -> Option<Unsent> {
    let told = text.unwrap_or(NONE);
    let digest = format!("{:x}", sha2::Sha256::digest(told.as_bytes()));
    match (text, seen) {
        (_, Some(seen)) if seen == digest => None,
        // Nothing to tell a session that was never told anything.
        (None, None) => None,
        _ => Some(Unsent { block: wrap(told), mark: format!("{session}\n{digest}") }),
    }
}

/// Marks `unsent` seen by the chat's session: the turn carrying it has started.
pub(crate) async fn sent(app: &App, chat: &str, unsent: &Unsent) {
    if let Err(e) = sqlx::query("UPDATE chats SET context_sent = ? WHERE id = ?").bind(&unsent.mark).bind(chat).execute(&mut *app.hub.writer().await).await {
        tracing::error!(chat, "cannot save what the session was told of its notes: {e:#}");
    }
}

/// The chat's agent summed its conversation up, which may have left the block, the notes handed with turns and what
/// it was told of the person's other chats out: the next turn tells it again, and they may be handed again. So may
/// what it was given of a page in its browser, which is given whole again.
pub(crate) async fn forget(app: &App, chat: &str) {
    crate::beside_chat::forget(chat);
    app.browsers.readers.summed_up(chat);
    if let Err(e) = sqlx::query("UPDATE chats SET context_sent = NULL, recalled = NULL, day_told = NULL WHERE id = ?").bind(chat).execute(&mut *app.hub.writer().await).await {
        tracing::error!(chat, "cannot clear what the session was told of its notes: {e:#}");
    }
}

/// `text` with `block` before it.
pub(crate) fn before(block: Option<&str>, text: &str) -> String {
    match block {
        Some(b) => format!("{b}\n\n{text}"),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_told_the_notes_once_and_again_when_they_change_or_it_is_new() {
        let first = decide("s1", Some("- tea"), None).expect("a new session is told");
        assert!(first.block.starts_with(START) && first.block.contains("- tea") && first.block.ends_with(END));
        let seen = first.mark.split_once('\n').unwrap().1;
        assert!(decide("s1", Some("- tea"), Some(seen)).is_none(), "seen as it is now");
        assert!(decide("s1", Some("- coffee"), Some(seen)).is_some(), "changed");
    }

    #[test]
    fn notes_that_are_gone_are_told_gone_but_never_told_is_told_nothing() {
        assert!(decide("s", None, None).is_none());
        let told = decide("s", Some("- tea"), None).unwrap();
        let gone = decide("s", None, Some(told.mark.split_once('\n').unwrap().1)).expect("the session saw notes that are gone");
        assert!(gone.block.contains(NONE));
        assert!(decide("s", None, Some(gone.mark.split_once('\n').unwrap().1)).is_none());
    }
}
