//! A restart cuts a person's turn right after a step ends, does not wait on it, and the next start goes on with it
//! once, with the ask-key mark of the words that started it; words the person wrote since win over going on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MadeAskKey;
use serde_json::json;
use std::time::Duration;

/// What the bot said in `chat`, with each message's status, oldest first.
async fn bot_said(s: &Server, chat: &str) -> Vec<(String, String)> {
    sqlx::query_as("SELECT status, text FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at, id").bind(chat).fetch_all(&s.app.hub.read).await.unwrap()
}

/// Waits until the bot said something `seen` takes, and gives what it said.
async fn until(s: &Server, chat: &str, seen: impl Fn(&[(String, String)]) -> bool) -> Vec<(String, String)> {
    for _ in 0..500 {
        let said = bot_said(s, chat).await;
        if seen(&said) {
            return said;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never said: {:?}", bot_said(s, chat).await);
}

fn went_on(said: &[(String, String)]) -> usize {
    said.iter().filter(|(_, t)| t.contains("The previous turn was cut off")).count()
}

/// Starts a turn whose step ends a moment later, and tells the server to stop while the step runs.
async fn cut_while_a_step_runs(s: &Server, chat: &str) {
    for _ in 0..500 {
        if s.app.hub.running_turn(chat).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    s.app.draining.send_replace(true);
    for _ in 0..500 {
        let cut: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns_to_resume WHERE chat = ? AND settled = 1").bind(chat).fetch_one(&s.app.hub.read).await.unwrap();
        if cut == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the turn was not cut: {:?}", bot_said(s, chat).await);
}

#[tokio::test]
async fn a_turn_cut_between_steps_goes_on_after_the_restart_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slow tool say \"a long enough answer to still be writing\"").await;
    cut_while_a_step_runs(&s, &chat).await;
    // The drain does not wait on it.
    let waited: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM turns WHERE status = 'running' AND {}", server::restart_turns::WAITED_ON))
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(waited, 0);
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let said = until(&s, &chat, |said| went_on(said) == 1 && said.last().is_some_and(|(st, _)| st == "done")).await;
    assert_eq!(said[0].0, "interrupted", "{said:?}");
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(went_on(&bot_said(&s, &chat).await), 1, "once only");
    s.shutdown().await;
}

#[tokio::test]
async fn a_cut_turn_a_script_started_goes_on_with_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Script" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let asked = json!({ "text": "slow tool say \"a long enough answer to still be writing\"", "wait": 1 }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&asked), &[("Authorization", &format!("Bearer {}", made.secret))]).await;
    assert_eq!(status, 200, "{body}");
    cut_while_a_step_runs(&s, &chat).await;
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    until(&s, &chat, |said| went_on(said) == 1 && said.last().is_some_and(|(st, _)| st == "done")).await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "memory_write", "arguments": { "text": "x" } } });
    let (_, text) = s.http("POST", "/mcp", Some(&call.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert!(text.contains("ask key"), "the turn that went on keeps the script's mark: {text}");
    s.shutdown().await;
}

#[tokio::test]
async fn words_written_after_the_cut_are_answered_instead_of_going_on() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slow tool say \"a long enough answer to still be writing\"").await;
    cut_while_a_step_runs(&s, &chat).await;
    s.send(&chat, "n2", "say \"answered after the restart\"").await;
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    until(&s, &chat, |said| said.iter().any(|(_, t)| t == "answered after the restart")).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(went_on(&bot_said(&s, &chat).await), 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_is_cut_only_once_its_next_words_come_not_between_two_steps_back_to_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slow failing 2 say \"a long enough answer to still be writing\"").await;
    cut_while_a_step_runs(&s, &chat).await;
    let parts: String = sqlx::query_scalar("SELECT parts FROM turns WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(parts.contains("failing-0") && parts.contains("failing-1"), "both steps ran before the cut: {parts}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_with_a_step_open_is_not_cut() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "permit Bash \"make deploy\" say \"waiting to be allowed\"").await;
    for _ in 0..500 {
        let cards: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cards WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        if cards > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    s.app.draining.send_replace(true);
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let cut: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns_to_resume").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(cut, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_cut_turn_the_person_stops_does_not_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slow tool say \"a long enough answer to still be writing\"").await;
    cut_while_a_step_runs(&s, &chat).await;
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    assert!(status < 300, "{status} {body}");
    for _ in 0..500 {
        if s.app.hub.running_turn(&chat).await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "the stop ends the cut turn");
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(went_on(&bot_said(&s, &chat).await), 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_cut_not_yet_settled_is_waited_on_and_not_gone_on_with() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", "slow tool say \"a long enough answer to still be writing\"").await;
    let mut turn = None;
    for _ in 0..500 {
        turn = s.app.hub.running_turn(&chat).await;
        if turn.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // As a cut is between being written down and the look for a step begun after it.
    sqlx::query("INSERT INTO turns_to_resume (chat, turn, asked, cut_at, settled) VALUES (?, ?, 0, ?, 0)")
        .bind(&chat)
        .bind(turn.unwrap())
        .bind(server::now_ms())
        .execute(&mut <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"))).await.unwrap())
        .await
        .unwrap();
    let waited: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM turns WHERE status = 'running' AND {}", server::restart_turns::WAITED_ON))
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(waited, 1, "the drain still waits on it");
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(went_on(&bot_said(&s, &chat).await), 0, "a step may have begun after it");
    s.shutdown().await;
}
