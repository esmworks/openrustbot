//! While a card the server itself asked waits, a bot that asks something is told what holds it, and is never sent to
//! wait on a card it cannot wait on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{CardState, ServerMsg};
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> String {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(r["result"]["isError"], true, "{text}");
    r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn a_bot_is_not_sent_to_wait_on_a_card_the_server_asked() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let key = s.app.mcp_keys.issue(caller.clone());
    let mut feed = s.connect(None).await;
    let app = s.app.clone();
    let asked = tokio::spawn(async move { server::cards::ask_secret(&app, &caller, "Password?", "").await });
    let card = loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            break *card;
        }
    };
    // The engine gave up on the call that asked, as one does at its own time limit: the card still waits.
    asked.abort();

    let said = call(&s, &key, "ask_user", json!({ "questions": [{ "question": "Which day?" }] })).await;
    assert!(!said.contains("wait_for_card") && said.contains("not yours to wait for"), "{said}");
    let said = call(&s, &key, "wait_for_card", json!({ "card": card.id })).await;
    assert!(said.contains("No card"), "{said}");
    s.shutdown().await;
}
