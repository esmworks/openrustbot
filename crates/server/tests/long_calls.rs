//! A tool call that outlasts what its agent gives one is answered in parts: it goes on where it was, and its answer is
//! asked for until it is there.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use std::time::Duration;

async fn rpc(s: &Server, key: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str::<Value>(&text).unwrap()["result"].clone()
}

/// The tool's answer, or its error's words under `error`.
async fn call(s: &Server, key: &str, name: &str, args: Value) -> Value {
    let r = rpc(s, key, "tools/call", json!({ "name": name, "arguments": args })).await;
    let text = r["content"][0]["text"].as_str().unwrap_or_default().to_owned();
    if r["isError"] == true { json!({ "error": text }) } else { serde_json::from_str(&text).unwrap_or(Value::String(text)) }
}

/// A turn running in the first chat, and the key its process would have on `engine`.
async fn turn_on(s: &Server, engine: &str) -> (server::hub::ChatRow, String) {
    let row = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    (row.clone(), key_on(s, &row, engine))
}

fn key_on(s: &Server, row: &server::hub::ChatRow, engine: &str) -> String {
    let caller = server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    s.app.mcp_keys.issue_on(caller, Some(server::mcp::RunsOn { engine: engine.into(), model: None }))
}

async fn cards_in(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn pending_cards(s: &Server) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM cards").fetch_one(&s.app.hub.read).await.unwrap()
}

fn question() -> Value {
    json!({ "questions": [{ "question": "Hangi gün?" }] })
}

#[tokio::test]
async fn a_card_answered_late_still_reaches_an_agent_with_short_calls() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.app.long_calls.each_ms.store(300, Ordering::Relaxed);
    let (row, key) = turn_on(&s, "gemini").await;
    let mut feed = s.connect(None).await;

    let first = call(&s, &key, "ask_user", question()).await;
    assert_eq!(first["status"], "running", "{first}");
    let id = first["call"].as_str().unwrap().to_owned();
    let card = cards_in(&mut feed).await;
    let again = call(&s, &key, "wait_for_call", json!({ "call": id })).await;
    assert_eq!((&again["status"], &again["call"]), (&first["status"], &first["call"]), "as often as it takes, under the same id");
    assert_eq!(pending_cards(&s).await, 1, "the person is asked once");

    // Another chat's process does not get at it.
    let bot = json!({ "name": "Başka" }).to_string();
    let (_, body) = s.http("POST", "/api/bots", Some(&bot), &[]).await;
    let other: protocol::Created = serde_json::from_str(&body).unwrap();
    let other = s.app.hub.chat(&other.chat.id).await.unwrap().unwrap();
    let stranger = call(&s, &key_on(&s, &other, "gemini"), "wait_for_call", json!({ "call": id })).await;
    assert!(stranger["error"].as_str().is_some_and(|e| e.contains("No call")), "{stranger}");

    // Answered while no request waits, it is there at the next.
    let answer = json!({ "values": [{ "id": "q1", "values": ["Cuma"] }] }).to_string();
    let (status, body) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer), &[]).await;
    assert_eq!(status, 200, "{body}");
    let got = call(&s, &key, "wait_for_call", json!({ "call": id })).await;
    assert_eq!((&got["status"], &got["answers"][0]["answer"]), (&json!("answered"), &json!(["Cuma"])), "{got}");
    let twice = call(&s, &key, "wait_for_call", json!({ "call": id })).await;
    assert!(twice["error"].as_str().is_some_and(|e| e.contains("No call")), "an answer is given once: {twice}");

    // A call left running goes with its turn.
    let left = call(&s, &key, "ask_user", question()).await;
    server::turn_proof::turn_ended(&s.app, &row.id, &engine::End::Done).await;
    let gone = call(&s, &key, "wait_for_call", json!({ "call": left["call"] })).await;
    assert!(gone["error"].as_str().is_some_and(|e| e.contains("No call")), "{gone}");
    s.shutdown().await;
}

#[tokio::test]
async fn only_agents_that_cut_calls_short_get_them_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.app.long_calls.each_ms.store(100, Ordering::Relaxed);
    let (row, key) = turn_on(&s, "claude").await;
    let mut feed = s.connect(None).await;
    let names = async |key: &str| rpc(&s, key, "tools/list", json!({})).await["tools"].as_array().unwrap().iter().any(|t| t["name"] == "wait_for_call");
    assert!(!names(&key).await);
    assert!(names(&key_on(&s, &row, "gemini")).await && names(&key_on(&s, &row, "antigravity")).await);

    let answer = async {
        let card = cards_in(&mut feed).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        let answer = json!({ "values": [{ "id": "q1", "values": ["Cuma"] }] }).to_string();
        s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&answer), &[]).await
    };
    let (got, (status, body)) = tokio::join!(call(&s, &key, "ask_user", question()), answer);
    assert_eq!(status, 200, "{body}");
    assert_eq!(got["status"], "answered", "waited on whole: {got}");
    s.shutdown().await;
}
