//! A message as it is written into a chat at once, whole: not a bot's turn, which grows as it runs.

use crate::{new_id, now_ms};
use protocol::{Author, ChatMessage, MessageStatus, Part};

/// A message by `author` in `chat`, done as it is written.
pub(crate) fn done(chat: &str, author: Author, parts: Vec<Part>) -> ChatMessage {
    ChatMessage {
        id: new_id(),
        chat: chat.into(),
        author,
        parts,
        created_at: now_ms(),
        turn: None,
        client_nonce: None,
        status: MessageStatus::Done,
        error: None,
        reaction: None,
        reply_to: None,
        event: None,
    }
}
