//! What a bot is handed of the chat open beside the one the person writes in.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{Feed, Server, text_of};
use protocol::Chat;
use serde_json::json;

async fn new_chat(s: &Server, bot: &str) -> String {
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/chats"), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Chat>(&body).unwrap().id
}

/// What the bot read of a message sent in `chat`, written beside `beside`.
async fn answer(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, text: &str, beside: Option<&str>) -> String {
    let body = json!({ "clientNonce": nonce, "text": text, "beside": beside }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    text_of(&feed.until_bot_message().await.1)
}

#[tokio::test]
async fn a_message_written_beside_a_chat_carries_its_latest_messages_whole_and_then_only_what_is_new() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let main = s.chat().await;
    let bot = s.app.hub.chat(&main).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    let long = format!("Niğde teklifi 1.250 EUR, {}", "ayrıntı ".repeat(60));
    answer(&s, &mut feed, &main, "m1", &long, None).await;

    let side = new_chat(&s, &bot).await;
    let told = answer(&s, &mut feed, &side, "s1", "Ana sohbette fiyat neydi?", Some(&main)).await;
    assert!(told.contains("<chat_beside>"), "{told}");
    assert!(told.contains(long.trim()), "the message goes whole, not cut to a line: {told}");

    let again = answer(&s, &mut feed, &side, "s2", "Peki", Some(&main)).await;
    assert!(!again.contains("<chat_beside>"), "the session was told it already: {again}");

    answer(&s, &mut feed, &main, "m2", "Nakliye de eklensin", None).await;
    let later = answer(&s, &mut feed, &side, "s3", "Başka?", Some(&main)).await;
    let block = later.split("</chat_beside>").next().unwrap();
    assert!(block.contains("Nakliye de eklensin") && !block.contains("1.250 EUR"), "only what came after: {later}");

    answer(&s, &mut feed, &main, "m3", "Bir de montaj", None).await;
    let alone = answer(&s, &mut feed, &side, "s4", "Teşekkürler", None).await;
    assert!(!alone.contains("<chat_beside>"), "a message not written beside a chat carries none: {alone}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_notes_are_searched_with_the_persons_words_when_a_chat_is_beside() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let main = s.chat().await;
    let bot = s.app.hub.chat(&main).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    answer(&s, &mut feed, &main, "m1", "Mart ayının raporunu hazırlayalım", None).await;
    let (status, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Dana wants every invoice as a PDF." }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");

    let side = new_chat(&s, &bot).await;
    let told = answer(&s, &mut feed, &side, "s1", "write Dana's invoices for March", Some(&main)).await;
    assert!(told.contains("<chat_beside>"), "{told}");
    assert!(told.contains("<notes_that_may_help>") && told.contains("Dana wants every invoice as a PDF."), "{told}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_that_waits_for_a_paused_bot_is_told_of_the_chat_beside_when_its_turn_comes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let main = s.chat().await;
    let bot = s.app.hub.chat(&main).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    answer(&s, &mut feed, &main, "m1", "Niğde teklifi 1.250 EUR", None).await;
    let side = new_chat(&s, &bot).await;
    let pause = |paused: bool| json!({ "paused": paused }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&pause(true)), &[]).await;
    assert_eq!(status, 200, "{body}");

    let body = json!({ "clientNonce": "s1", "text": "Ana sohbette fiyat neydi?", "beside": main }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{side}/messages"), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&pause(false)), &[]).await;
    assert_eq!(status, 200, "{body}");
    let told = text_of(&feed.until_bot_message().await.1);
    assert!(told.contains("<chat_beside>") && told.contains("Niğde teklifi 1.250 EUR"), "nothing was told before the turn: {told}");
    s.shutdown().await;
}
