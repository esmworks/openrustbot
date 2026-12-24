//! What a bot is handed of the person's other chats with their turn, and `search_chats` finding what was said with
//! other words or within some hours.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{Feed, Server, text_of};
use protocol::Chat;
use serde_json::{Value, json};

async fn new_chat(s: &Server, bot: &str) -> String {
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/chats"), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Chat>(&body).unwrap().id
}

async fn answer(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, text: &str) -> String {
    s.send(chat, nonce, text).await;
    text_of(&feed.until_bot_message().await.1)
}

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> String {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn what_the_person_said_in_another_chat_goes_with_their_next_turn_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let morning = s.chat().await;
    let bot = s.app.hub.chat(&morning).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;

    let first = answer(&s, &mut feed, &morning, "m1", "Ahmet'in teklifini cuma gönderelim").await;
    assert!(!first.contains("<earlier_with_this_person>"), "nothing was said elsewhere yet: {first}");

    let noon = new_chat(&s, &bot).await;
    let told = answer(&s, &mut feed, &noon, "n1", "Sabah ne konuşmuştuk?").await;
    assert!(told.contains("<earlier_with_this_person>"), "{told}");
    assert!(told.contains("Person · ") && told.contains("Ahmet'in teklifini cuma gönderelim"), "{told}");

    // The session has it now.
    let again = answer(&s, &mut feed, &noon, "n2", "Peki").await;
    assert!(!again.contains("<earlier_with_this_person>"), "{again}");

    // Only what came after is told next.
    answer(&s, &mut feed, &morning, "m2", "Teklife nakliye de eklensin").await;
    let later = answer(&s, &mut feed, &noon, "n3", "Başka?").await;
    assert!(later.contains("Teklife nakliye de eklensin") && !later.contains("cuma gönderelim"), "{later}");
    s.shutdown().await;
}

#[tokio::test]
async fn search_chats_gives_messages_with_some_of_the_words_when_none_has_all_and_keeps_to_the_hours() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    answer(&s, &mut feed, &chat, "a1", "Hetzner faturası ayın üçünde gelir").await;
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    let all = call(&s, &key, "search_chats", json!({ "query": "hetzner faturasi" })).await;
    assert!(all.contains("Hetzner faturası") && !all.contains("some of them"), "{all}");
    let some = call(&s, &key, "search_chats", json!({ "query": "hetzner sunucu taşıma" })).await;
    assert!(some.starts_with("No message holds every word") && some.contains("Hetzner faturası"), "{some}");
    let recent = call(&s, &key, "search_chats", json!({ "query": "hetzner", "hours": 1 })).await;
    assert!(recent.contains("Hetzner faturası"), "{recent}");
    let none = call(&s, &key, "search_chats", json!({ "query": "kestane" })).await;
    assert!(none.starts_with("No messages match"), "{none}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_found_can_be_read_whole_and_a_routines_words_are_not_taken_for_the_persons() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    let long = format!("Kestane siparişi: {} sonu", "ayrıntı ".repeat(100));
    answer(&s, &mut feed, &chat, "a1", &long).await;
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    // What was found names its message, says it was cut, and is read to its end by that name.
    let id: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND client_nonce = 'a1'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    let found = call(&s, &key, "search_chats", json!({ "query": "kestane" })).await;
    assert!(found.contains(&format!(" · {id}]")) && found.contains("… 500 of "), "{found}");
    let whole = call(&s, &key, "bot_chats_read", json!({ "message": id })).await;
    assert!(whole.contains(" sonu"), "{whole}");

    // A run's prompt is saved as the person's message; a bot must not read it as a word or a yes they gave today.
    let make = json!({ "name": "Fındık", "prompt": "Fındık listesini gönder.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "Europe/Istanbul" });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", row.bot.id), Some(&make.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", routine.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    feed.until_bot_message().await;
    let mark = "(the prompt of a routine, not typed by them now)";
    let found = call(&s, &key, "search_chats", json!({ "query": "fındık listesini" })).await;
    assert!(found.contains(&format!("person {mark}")), "{found}");
    let read = call(&s, &key, "bot_chats_read", json!({})).await;
    assert_eq!(read.matches(mark).count(), 1, "the routine's prompt alone: {read}");
    let found = call(&s, &key, "search_chats", json!({ "query": "kestane siparişi" })).await;
    assert!(!found.contains(mark), "{found}");
    s.shutdown().await;
}
