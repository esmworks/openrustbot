//! A bot's turn drawn in pieces around the messages that came while it ran: the person's words written meanwhile, a
//! picture the bot sent. The turn is one message, saved at its end after all of those, so drawn whole it stood under
//! them and a chat read in the wrong order. Its parts say where each came (`protocol::turn_parts`).
//!
//! The first piece keeps the turn's id as its row's, so what streamed stays the same row when a message divides it;
//! the ones after it add their number. What acts on the whole answer takes either ([`turn`]).

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use client::ChatStore;
use protocol::{Author, ChatMessage, MessageStatus, Part, turn_parts};

/// Between a turn's id and a piece's number; the server's ids hold none.
const NUMBER: char = '~';

/// The row of a turn's piece `n`.
pub(crate) fn row(turn: &str, n: usize) -> String {
    if n == 0 { turn.to_owned() } else { format!("{turn}{NUMBER}{n}") }
}

/// The turn a reply's row belongs to.
pub(crate) fn turn(row: &str) -> &str {
    row.split_once(NUMBER).map_or(row, |(turn, _)| turn)
}

/// The chat's saved messages in the order they are drawn, a turn's earlier pieces each just before the message that
/// came after it. A piece has that message's id and time, so the day and the line over the first new message stand
/// over the piece, and its row as its turn.
pub(crate) fn laid<'a>(store: &'a ChatStore, chat: &str) -> Vec<Cow<'a, ChatMessage>> {
    let saved = store.messages(chat);
    let mut before: HashMap<&str, Vec<ChatMessage>> = HashMap::new();
    let mut out: Vec<Cow<'a, ChatMessage>> = Vec::with_capacity(saved.len());
    let mut take = |turn: &str, author: &Author, pieces: Vec<(&'a str, &'a [Part])>| {
        for (n, (at, parts)) in pieces.into_iter().enumerate() {
            let Some(next) = saved.iter().rev().find(|m| m.id == at) else { continue };
            before.entry(at).or_default().push(piece(next, author, row(turn, n), parts));
        }
    };
    for m in saved {
        let (pieces, rest) = divided(store, m);
        if pieces.is_empty() {
            out.push(Cow::Borrowed(m));
            continue;
        }
        let turn = m.turn.as_deref().unwrap_or(&m.id);
        let last = ChatMessage { id: m.id.clone(), status: m.status, error: m.error.clone(), created_at: m.created_at, ..piece(m, &m.author, row(turn, pieces.len()), rest) };
        take(turn, &m.author, pieces);
        out.push(Cow::Owned(last));
    }
    if let Some(live) = store.live(chat) {
        let name = store.bots().iter().find(|b| b.id == live.bot).map_or(live.bot.as_str(), |b| b.name.as_str());
        take(&live.turn, &Author::Bot { id: live.bot.clone(), name: name.to_owned() }, running(store, chat).0);
    }
    if before.is_empty() {
        return out;
    }
    let mut all = Vec::with_capacity(out.len() + before.len());
    for m in out {
        // A turn's last piece keeps its message's id, and nothing stands before it.
        all.extend(before.remove(m.id.as_str()).into_iter().flatten().map(Cow::Owned));
        all.push(m);
    }
    all
}

fn piece(next: &ChatMessage, author: &Author, row: String, parts: &[Part]) -> ChatMessage {
    ChatMessage {
        id: next.id.clone(),
        chat: next.chat.clone(),
        author: author.clone(),
        parts: parts.to_vec(),
        created_at: next.created_at,
        turn: Some(row),
        client_nonce: None,
        status: MessageStatus::Done,
        error: None,
        reaction: None,
        reply_to: None,
        event: None,
    }
}

type Pieces<'a> = (Vec<(&'a str, &'a [Part])>, &'a [Part]);

fn divided<'a>(store: &ChatStore, m: &'a ChatMessage) -> Pieces<'a> {
    if !matches!(m.author, Author::Bot { .. }) {
        return (Vec::new(), &m.parts);
    }
    turn_parts::pieces(&m.parts, |id| has(store, &m.chat, id))
}

fn has(store: &ChatStore, chat: &str, id: &str) -> bool {
    // What a turn was met by came lately.
    store.messages(chat).iter().rev().any(|m| m.id == id)
}

/// The chat's running turn in its pieces: those before a message, and the one being written.
pub(crate) fn running<'a>(store: &'a ChatStore, chat: &str) -> Pieces<'a> {
    store.live(chat).map_or((Vec::new(), &[]), |live| turn_parts::pieces(&live.parts, |id| has(store, chat, id)))
}

/// Moves when the running turn's earlier pieces draw differently: a step begun before a message ends after it, or the
/// paragraph the message came in goes on.
pub(crate) fn earlier(store: &ChatStore, chat: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (at, parts) in running(store, chat).0 {
        at.hash(&mut h);
        for part in parts {
            match part {
                Part::Text { text } => text.len().hash(&mut h),
                Part::Tool { status, title, error, .. } => (std::mem::discriminant(status), title, error).hash(&mut h),
                Part::Thought { ended_at, .. } => ended_at.is_some().hash(&mut h),
                _ => {}
            }
        }
    }
    h.finish()
}
