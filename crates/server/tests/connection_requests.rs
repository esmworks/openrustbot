//! A bot asks the person to connect a service it lacks, and goes on with the work once they do: the card shows in
//! the chat, the chat is woken once when the connection works and the bot may use it, and a request a script's turn
//! made wakes a turn that carries the script's mark.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{MadeAskKey, MessageStatus, ServerMsg};
use serde_json::json;

async fn tool(s: &Server, chat: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let row = s.app.hub.chat(chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: serde_json::Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

/// Waits for a turn in `chat` to run.
async fn a_turn(s: &Server, chat: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.app.hub.running_turn(chat).await.is_none() {
        assert!(std::time::Instant::now() < deadline, "a turn starts");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// The next finished answer of a bot in the feed.
async fn answer(feed: &mut Feed) -> String {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && matches!(message.author, protocol::Author::Bot { .. })
            && message.status == MessageStatus::Done
        {
            return text_of(&message);
        }
    }
}

/// The server's database, through a connection of the test's own.
async fn db(dir: &std::path::Path) -> sqlx::SqliteConnection {
    use sqlx::Connection;
    sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap()
}

/// A connection of the catalog's `service` in the person's name, as a sign-in would leave it.
async fn connection(s: &Server, dir: &std::path::Path, chat: &str, service: &str, status: &str) -> String {
    let owner = s.app.hub.chat(chat).await.unwrap().unwrap().owner;
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 'https://example.com/mcp', 'oauth', ?, 0, 0)",
    )
    .bind(&id)
    .bind(owner)
    .bind(service)
    .bind(service)
    .bind(service)
    .bind(status)
    .execute(&mut db(dir).await)
    .await
    .unwrap();
    id
}

async fn set_status(dir: &std::path::Path, id: &str, status: &str) {
    sqlx::query("UPDATE connections SET status = ? WHERE id = ?").bind(status).bind(id).execute(&mut db(dir).await).await.unwrap();
}

/// The person changes which bots see the connection, as the app does; the server then looks at what waits for it.
async fn edit(s: &Server, id: &str, change: serde_json::Value) {
    let (status, body) = s.http("PATCH", &format!("/api/connections/{id}"), Some(&change.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
}

async fn requests(s: &Server, status: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM connection_requests WHERE status = ?").bind(status).fetch_one(&s.app.hub.read).await.unwrap()
}

fn ask(service: &str) -> serde_json::Value {
    json!({ "service": service, "why": "Toplantı notlarını oraya yazmak için", "then": "Write the meeting notes on the team page" })
}

#[tokio::test]
async fn a_bot_asks_for_a_service_and_goes_on_once_the_person_connects_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    s.send(&chat, "n1", "slowest put the notes in Notion").await;
    a_turn(&s, &chat).await;

    // Only the catalog's services, never an address.
    let (failed, said) = tool(&s, &chat, "request_connection", ask("https://evil.example/mcp")).await;
    assert!(failed && said.contains("catalog"), "{said}");
    let (failed, said) = tool(&s, &chat, "request_connection", ask("Notion")).await;
    assert!(!failed && said.contains("End your turn"), "{said}");
    let spec: String = sqlx::query_scalar("SELECT spec FROM cards WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    let spec: protocol::CardSpec = serde_json::from_str(&spec).unwrap();
    assert!(matches!(&spec, protocol::CardSpec::Connect { service, .. } if service == "notion"), "{spec:?}");
    assert!(spec.summary().unwrap().contains("Notion"), "a chat app shows the card as a line");
    // Asked again, the card in the chat stands.
    let (failed, said) = tool(&s, &chat, "request_connection", ask("notion")).await;
    assert!(!failed && said.contains("already in this chat"), "{said}");
    assert_eq!(requests(&s, "open").await, 1);
    s.app.runners.stop(&chat).await;

    let mut feed = s.connect(None).await;
    // Added but not signed in, or not given to this bot: nothing wakes.
    let id = connection(&s, dir.path(), &chat, "notion", "signed_out").await;
    edit(&s, &id, json!({ "allBots": true })).await;
    set_status(dir.path(), &id, "connected").await;
    edit(&s, &id, json!({ "allBots": false, "bots": [] })).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(requests(&s, "open").await, 1, "nothing the bot can use yet");

    // Given to the bot, the chat is woken with what it meant to do.
    edit(&s, &id, json!({ "bots": [bot] })).await;
    // The script engine gives a long answer in parts; the words are what count.
    let said: String = answer(&mut feed).await.split_whitespace().collect();
    assert!(said.contains("Notion,whichyouasked") && said.contains("Writethemeetingnotesontheteampage"), "{said}");
    assert_eq!(requests(&s, "done").await, 1);
    // The card says so in every app, from itself.
    let spec: String = sqlx::query_scalar("SELECT spec FROM cards WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(matches!(serde_json::from_str(&spec).unwrap(), protocol::CardSpec::Connect { connected: true, .. }), "{spec}");
    // Another change wakes nothing more.
    edit(&s, &id, json!({ "allBots": true })).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "woken once");

    // Already connected, the bot is told to use it and no card shows.
    s.send(&chat, "n2", "slowest again").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "request_connection", ask("notion")).await;
    assert!(!failed && said.contains("already connected") && said.contains("`notion`"), "{said}");
    let cards: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cards WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(cards, 1);
    s.app.runners.stop(&chat).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_request_a_scripts_turn_made_wakes_a_turn_with_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Script" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let asked = json!({ "text": "slowest put it in Notion", "wait": 1 }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&asked), &[("Authorization", &format!("Bearer {}", made.secret))]).await;
    assert_eq!(status, 200, "{body}");
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "request_connection", ask("notion")).await;
    assert!(!failed, "{said}");
    s.app.runners.stop(&chat).await;

    // The person's own turn in between does not lend the woken turn their word.
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "say \"tamam\"").await;
    answer(&mut feed).await;
    let id = connection(&s, dir.path(), &chat, "notion", "connected").await;
    edit(&s, &id, json!({ "allBots": true })).await;
    answer(&mut feed).await;
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "Notes go to Notion." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn two_requests_at_once_show_one_card_and_an_archived_chat_is_not_woken() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slowest put the notes in Notion").await;
    a_turn(&s, &chat).await;

    // Asked twice at once, as an agent may send its steps side by side: one request, one card, no failure.
    let (a, b) = tokio::join!(tool(&s, &chat, "request_connection", ask("notion")), tool(&s, &chat, "request_connection", ask("notion")));
    assert!(!a.0 && !b.0, "{a:?} {b:?}");
    assert_eq!(requests(&s, "open").await, 1);
    let cards: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cards WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(cards, 1);
    let card: String = sqlx::query_scalar("SELECT card FROM connection_requests").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!card.is_empty(), "the request knows its card");
    s.app.runners.stop(&chat).await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.app.hub.running_turn(&chat).await.is_some() {
        assert!(std::time::Instant::now() < deadline, "the stopped turn ends");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    // The person put the chat away before connecting: the request is dropped, the chat stays still.
    let (status, body) = s.http("PATCH", &format!("/api/chats/{chat}"), Some(&json!({ "archived": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let id = connection(&s, dir.path(), &chat, "notion", "connected").await;
    edit(&s, &id, json!({ "allBots": true })).await;
    assert_eq!(requests(&s, "dropped").await, 1);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "an archived chat is not woken");
    s.shutdown().await;
}
