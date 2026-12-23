//! What a new agent session is told of the chat it goes on with, as it remembers nothing of it itself.

use crate::App;

/// How many of the chat's last messages a new session is told.
pub(crate) const HANDOFF_MESSAGES: i64 = 40;

/// `text` with the chat so far before it, for an agent session that started again (the chat was taken back to an
/// earlier message, or copied from another): the new session remembers nothing of it. `person` says the newest
/// saved message is the one being sent now, so it is not told twice.
pub(crate) async fn with_handoff(app: &App, chat: &str, person: bool, text: &str) -> String {
    match recap(app, chat, person, text, HANDOFF_MESSAGES).await {
        Some(said) => engine::handoff_text(&said, text),
        None => text.to_owned(),
    }
}

/// The chat's last `limit` messages, oldest first, for a session that remembers none of it; `None` when there are
/// none. `person` is as for [`with_handoff`]; the newest message is left out too when `sent`, what the turn is sent,
/// holds it (another bot's message, a routine's prompt), since the turn tells it.
pub(crate) async fn recap(app: &App, chat: &str, person: bool, sent: &str, limit: i64) -> Option<String> {
    let mut lines = match app.hub.handoff_lines(chat, limit + 1).await {
        Ok(lines) => lines,
        Err(e) => {
            tracing::error!(chat, "cannot read the chat for a new session: {e:#}");
            return None;
        }
    };
    // A short message ("yes") is found inside many a prompt, so only one long enough to be told is matched.
    let told_now = |(who, words): &(crate::hub::Who, String)| {
        (person && matches!(who, crate::hub::Who::Person | crate::hub::Who::Other(_)))
            || (*who != crate::hub::Who::Me && (words.trim() == sent.trim() || (words.trim().chars().count() >= 40 && sent.contains(words.trim()))))
    };
    if lines.last().is_some_and(told_now) {
        lines.pop();
    }
    if lines.len() as i64 > limit {
        lines.remove(0);
    }
    let said: Vec<String> = lines
        .iter()
        .map(|(who, words)| {
            format!("{}: {}", who.told(), crate::hub::excerpt(words, 2000))
        })
        .collect();
    (!said.is_empty()).then(|| said.join("\n\n"))
}
