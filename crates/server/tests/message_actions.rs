//! What can be done to a saved message: an emoji on a bot's reply, a pin over the chat, deleting it, answering it,
//! taking the person's own message back, and copying the chat up to it into a new one. A client catching up from
//! the start must see each message as it is now, and a deleted one not at all.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ChatMessage, ServerMsg};
use serde_json::json;

/// What a client catching up from the start gets for `chat`'s messages, in order.
async fn replayed(s: &Server, chat: &str) -> Vec<ServerMsg> {
    let (events, _) = s.app.hub.subscribe(Some(0)).await.unwrap();
    events
        .into_iter()
        .filter(|e| match e {
            ServerMsg::Message { message, .. } => message.chat == chat,
            ServerMsg::MessagesDeleted { chat: c, .. } | ServerMsg::Chat { chat: protocol::Chat { id: c, .. }, .. } => c == chat,
            _ => false,
        })
        .collect()
}

fn messages_named(events: &[ServerMsg], id: &str) -> Vec<ChatMessage> {
    events
        .iter()
        .filter_map(|e| match e {
            ServerMsg::Message { message, .. } if message.id == id => Some(message.clone()),
            _ => None,
        })
        .collect()
}

/// The chat as the last of its replayed changes left it.
fn last_chat(events: &[ServerMsg]) -> Option<protocol::Chat> {
    events.iter().rev().find_map(|e| match e {
        ServerMsg::Chat { chat, .. } => Some(chat.clone()),
        _ => None,
    })
}

/// The bot's answer that ends with `words`, past any copied message the feed brings first.
async fn answer_to(feed: &mut Feed, words: &str) -> String {
    loop {
        let (_, m) = feed.until_bot_message().await;
        let said = text_of(&m);
        if said.ends_with(words) {
            return said;
        }
    }
}

async fn put(s: &Server, path: &str, body: serde_json::Value) -> (u16, String) {
    s.http("PUT", path, Some(&body.to_string()), &[]).await
}

#[tokio::test]
async fn a_reaction_and_a_pin_stay_and_a_deleted_message_is_gone_for_a_client_catching_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let asked = s.send(&chat, "n1", "Merhaba").await.message;
    let (_, reply) = feed.until_bot_message().await;

    let (status, body) = put(&s, &format!("/api/messages/{}/reaction", reply.id), json!({ "emoji": "👍" })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<ChatMessage>(&body).unwrap().reaction.as_deref(), Some("👍"));
    // Once, as it is now: no older copy without the emoji comes first.
    let seen = messages_named(&replayed(&s, &chat).await, &reply.id);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].reaction.as_deref(), Some("👍"));

    let (status, _) = put(&s, &format!("/api/messages/{}/reaction", reply.id), json!({ "emoji": "ok" })).await;
    assert_eq!(status, 400, "words are not an emoji");
    let (status, _) = put(&s, &format!("/api/messages/{}/reaction", asked.id), json!({ "emoji": "👍" })).await;
    assert_eq!(status, 400, "only a bot's message takes one");

    let (status, body) = put(&s, &format!("/api/chats/{chat}/pin"), json!({ "message": reply.id })).await;
    assert_eq!(status, 200, "{body}");
    let pinned = serde_json::from_str::<protocol::Chat>(&body).unwrap().pinned.expect("pinned");
    assert_eq!(pinned.id, reply.id);
    assert!(pinned.text.starts_with("You wrote: Merhaba"), "{}", pinned.text);

    let (status, body) = s.http("DELETE", &format!("/api/messages/{}", reply.id), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    let events = replayed(&s, &chat).await;
    assert!(messages_named(&events, &reply.id).is_empty());
    assert!(events.iter().any(|e| matches!(e, ServerMsg::MessagesDeleted { ids, .. } if ids == &vec![reply.id.clone()])));
    assert_eq!(last_chat(&events).unwrap().pinned, None, "the pin went with its message");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(left, 1);
    let (status, _) = s.http("DELETE", &format!("/api/messages/{}", reply.id), None, &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_reply_is_quoted_and_a_rewind_or_fork_tells_the_new_session_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "elma").await;
    let (_, first) = feed.until_bot_message().await;
    let second_ask = s.send(&chat, "n2", "armut").await.message;
    feed.until_bot_message().await;

    // A reply names the bot's message, and the bot is shown it.
    let send = json!({ "clientNonce": "n3", "text": "neden?", "replyTo": first.id }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 200, "{body}");
    let sent: protocol::Sent = serde_json::from_str(&body).unwrap();
    assert_eq!(sent.message.reply_to.as_ref().map(|q| q.id.as_str()), Some(first.id.as_str()));
    let (_, answer) = feed.until_bot_message().await;
    let said = text_of(&answer);
    assert!(said.contains("replying to this message of yours") && said.contains("> You wrote: elma") && said.ends_with("neden?"), "{said}");
    let send = json!({ "clientNonce": "n4", "text": "x", "replyTo": second_ask.id }).to_string();
    let (status, _) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 400, "only a bot's message is answered");

    // A copy up to the first answer holds the two messages before it and starts its own session.
    let (status, body) = s.http("POST", &format!("/api/messages/{}/fork", first.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let copy = serde_json::from_str::<protocol::Chat>(&body).unwrap();
    let copied: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? ORDER BY created_at, id").bind(&copy.id).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(copied, vec!["elma".to_owned(), "You wrote: elma".to_owned()]);
    // Deleting the copy of an answer leaves the words its turn kept in the chat it came from.
    let kept = async || -> String {
        sqlx::query_scalar("SELECT parts FROM turns WHERE id = ?").bind(first.turn.as_deref().unwrap()).fetch_one(&s.app.hub.read).await.unwrap()
    };
    assert_ne!(kept().await, "[]");
    let copied_answer: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&copy.id).fetch_one(&s.app.hub.read).await.unwrap();
    s.app.hub.delete_messages(&copy.id, &[copied_answer]).await.unwrap();
    assert_ne!(kept().await, "[]", "the first chat's turn keeps what it did");
    s.send(&copy.id, "n5", "devam").await;
    let said = answer_to(&mut feed, "devam").await;
    assert!(said.contains("new session") && said.contains("Person: elma") && said.ends_with("devam"), "{said}");
    assert!(!said.contains("armut"), "{said}");

    // Taking back "armut" takes everything after it and gives its words back.
    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", second_ask.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Rewound>(&body).unwrap().text, "armut");
    let left: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? ORDER BY created_at, id").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(left, vec!["elma".to_owned(), "You wrote: elma".to_owned()]);
    s.send(&chat, "n6", "kiraz").await;
    let (_, answer) = feed.until_bot_message().await;
    let said = text_of(&answer);
    assert!(said.contains("Person: elma") && said.ends_with("kiraz") && !said.contains("armut"), "{said}");
    // Told once: the next turn goes on in the session.
    s.send(&chat, "n7", "son").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(text_of(&answer), "You wrote: son");

    let (status, _) = s.http("POST", &format!("/api/messages/{}/rewind", first.id), None, &[]).await;
    assert_eq!(status, 400, "only the person's own message is taken back");
    s.shutdown().await;
}

#[tokio::test]
async fn while_a_turn_runs_its_prompt_stays_and_nothing_is_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let earlier = s.send(&chat, "n1", "önce").await.message;
    feed.until_bot_message().await;
    let asked = s.send(&chat, "n2", "slowest please").await.message;
    loop {
        if let ServerMsg::TurnStarted { .. } = feed.next().await {
            break;
        }
    }
    let (status, body) = s.http("DELETE", &format!("/api/messages/{}", asked.id), None, &[]).await;
    assert_eq!(status, 409, "the prompt the turn answers stays: {body}");
    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", earlier.id), None, &[]).await;
    assert_eq!(status, 409, "nothing is taken back mid-turn: {body}");
    // A prompt already answered can go.
    let (status, body) = s.http("DELETE", &format!("/api/messages/{}", earlier.id), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    // Words waiting for their turn are taken back, deleted or to be written again, and the bot never reads them.
    let dropped = s.send(&chat, "n3", "kiraz").await.message;
    let edited = s.send(&chat, "n4", "erik").await.message;
    s.send(&chat, "n5", "üzüm").await;
    let (status, body) = s.http("DELETE", &format!("/api/messages/{}", dropped.id), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", edited.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Rewound>(&body).unwrap().text, "erik");
    let (status, _) = s.http("DELETE", &format!("/api/messages/{}", dropped.id), None, &[]).await;
    assert_eq!(status, 404, "gone once");
    s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    loop {
        let (_, m) = feed.until_bot_message().await;
        let said = text_of(&m);
        if said.contains("üzüm") {
            assert_eq!(said, "You wrote: üzüm", "only the words still waiting are answered");
            break;
        }
    }
    let left: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at, id").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(left, vec!["slowest please".to_owned(), "üzüm".to_owned()]);
    s.shutdown().await;
}
