//! Emoji both ways: the person's emoji on a bot's reply is told to the bot once it stays put, which answers or stays
//! quiet (a quiet answer leaves the chat), and the bot can put one on the message it answers. The script engine
//! writes back what it is told, so the bot's answer shows what it heard.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, ChatMessage, ServerMsg};
use serde_json::json;

/// A server that tells a bot of an emoji soon after it is put on.
async fn quick(dir: &std::path::Path) -> Server {
    Server::start_with(dir, |c| c.reaction_wait = std::time::Duration::from_millis(200)).await
}

async fn react(s: &Server, message: &str, emoji: &str) {
    let (status, body) = s.http("PUT", &format!("/api/messages/{message}/reaction"), Some(&json!({ "emoji": emoji }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
}

/// The next bot message saved other than `not`, which comes again with each emoji put on it.
async fn next_answer(feed: &mut Feed, not: &str) -> ChatMessage {
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.id != not {
            return m;
        }
    }
}

/// The bot messages a client catching up from the start gets for `chat`.
async fn bot_messages(s: &Server, chat: &str) -> Vec<ChatMessage> {
    let (events, _) = s.app.hub.subscribe(Some(0)).await.unwrap();
    events
        .into_iter()
        .filter_map(|e| match e {
            ServerMsg::Message { message, .. } if message.chat == chat && matches!(message.author, Author::Bot { .. }) => Some(message),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_bot_hears_the_last_emoji_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = quick(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "Merhaba").await;
    let (_, reply) = feed.until_bot_message().await;

    // Tried one after another, only the last is told.
    react(&s, &reply.id, "👍").await;
    react(&s, &reply.id, "❤️").await;
    let answer = next_answer(&mut feed, &reply.id).await;
    let heard = text_of(&answer);
    assert!(heard.contains("reacted with ❤️") && !heard.contains("👍"), "{heard}");
    assert!(heard.contains("> You wrote: Merhaba"), "the message is quoted: {heard}");

    // The same emoji put back tells the bot nothing new.
    react(&s, &reply.id, "❤️").await;
    tokio::time::sleep(s.app.config.reaction_wait * 3).await;
    assert_eq!(bot_messages(&s, &chat).await.len(), 2);
    s.shutdown().await;
}

#[tokio::test]
async fn a_quiet_answer_to_an_emoji_leaves_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = quick(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "say \"hush now\"").await;
    let (_, reply) = feed.until_bot_message().await;
    assert_eq!(text_of(&reply), "hush now");

    react(&s, &reply.id, "👍").await;
    let quiet = loop {
        if let ServerMsg::Message { message, hushed, .. } = feed.next().await
            && matches!(message.author, Author::Bot { .. })
            && message.id != reply.id
        {
            assert!(hushed, "the apps are told not to make a notice of it");
            break message;
        }
    };
    assert_eq!(text_of(&quiet).trim(), "NO_REPLY");
    loop {
        if let ServerMsg::MessagesDeleted { ids, .. } = feed.next().await
            && ids.contains(&quiet.id)
        {
            break;
        }
    }
    let left: Vec<String> = bot_messages(&s, &chat).await.into_iter().map(|m| m.id).collect();
    assert_eq!(left, [reply.id]);
    s.shutdown().await;
}

#[tokio::test]
async fn the_bot_puts_an_emoji_on_the_message_it_answers() {
    let dir = tempfile::tempdir().unwrap();
    let s = quick(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let call = |args: serde_json::Value| server::tools::call(&s.app, &caller, "react", args);

    let idle = call(json!({ "emoji": "👍" })).await.unwrap_err().to_string();
    assert!(idle.contains("does not answer"), "{idle}");

    let mut feed = s.connect(None).await;
    let asked = s.send(&chat, "q1", "slow teşekkürler").await.message;
    loop {
        if let ServerMsg::TurnStarted { .. } = feed.next().await {
            break;
        }
    }
    assert!(call(json!({ "emoji": "thanks" })).await.is_err(), "words are not an emoji");
    call(json!({ "emoji": "🙏" })).await.unwrap();
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.id == asked.id
        {
            assert_eq!(message.reaction.as_deref(), Some("🙏"));
            break;
        }
    }
    // The person's message keeps it for a client catching up, and the turn's words still come.
    let reply = next_answer(&mut feed, &asked.id).await;
    assert!(text_of(&reply).contains("teşekkürler"));
    assert_eq!(s.app.hub.message(&asked.id).await.unwrap().unwrap().reaction.as_deref(), Some("🙏"));
    s.shutdown().await;
}

#[tokio::test]
async fn an_answer_of_only_an_emoji_leaves_nothing_in_the_chat_and_words_beside_one_stay() {
    let dir = tempfile::tempdir().unwrap();
    let s = quick(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    // The quiet word that ends such a turn is never shown, and the message that holds it goes.
    s.send(&chat, "n1", "leaves-emoji say \"NO_REPLY\"").await;
    let mut wordless = None;
    loop {
        match feed.next().await {
            ServerMsg::Delta { text, .. } => assert!(!"NO_REPLY".contains(text.trim()) || text.trim().is_empty(), "shown: {text}"),
            ServerMsg::Message { message, hushed, .. } if matches!(message.author, Author::Bot { .. }) => {
                assert!(hushed, "the apps are told not to make a notice of it");
                wordless = Some(message.id);
            }
            ServerMsg::MessagesDeleted { ids, .. } if wordless.as_ref().is_some_and(|w| ids.contains(w)) => break,
            _ => {}
        }
    }
    assert!(bot_messages(&s, &chat).await.is_empty());

    // Words beside the emoji are the answer; the quiet word after them is left out.
    s.send(&chat, "n2", "leaves-emoji say \"Rica ederim! NO_REPLY\"").await;
    let (_, reply) = feed.until_bot_message().await;
    assert_eq!(text_of(&reply).trim(), "Rica ederim!");
    // Without an emoji the word is what the person asked for.
    s.send(&chat, "n3", "say \"NO_REPLY\"").await;
    let reply = next_answer(&mut feed, &reply.id).await;
    assert_eq!(text_of(&reply), "NO_REPLY");
    s.shutdown().await;
}
