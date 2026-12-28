//! A turn that stops to sum the conversation up says so to the apps, also to one that connects meanwhile, until it is
//! done or goes on, and nothing of it is kept with the answer.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Part, ServerMsg};

/// A Claude CLI that sums the conversation up in the middle of its turn: a try that fails, then one that goes on until
/// a file `go` is beside it.
const CLAUDE: &str = r##"#!/bin/sh
here="$(dirname "$0")"
status() { echo "{\"type\":\"system\",\"subtype\":\"status\",$1}"; }
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  status '"status":"requesting"'
  status '"status":"compacting"'
  status '"status":null,"compact_result":"failed","compact_error":"too_few_groups"'
  status '"status":"compacting"'
  while [ ! -e "$here/go" ]; do sleep 0.05; done
  status '"status":null,"compact_result":"success"'
  echo '{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":168645,"post_tokens":22315}}'
  echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Read it."}]}}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"Read it.","num_turns":1}'
done
"##;

fn told(seen: &[ServerMsg]) -> Vec<bool> {
    seen.iter().filter_map(|m| if let ServerMsg::SummingUp { on, .. } = m { Some(*on) } else { None }).collect()
}

/// A server whose Claude bots run `script`, which is told to go on by a file `go` in `dir`.
async fn start(dir: &std::path::Path, script: &str) -> Server {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("claude");
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    Server::start_with(&dir.join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await
}

async fn next(feed: &mut Feed, what: &str) -> ServerMsg {
    tokio::time::timeout(std::time::Duration::from_secs(15), feed.next()).await.expect(what)
}

/// Reads `feed` until what it told of summing up is `told_so_far`.
async fn until_told(feed: &mut Feed, told_so_far: &[bool]) {
    let mut seen = vec![];
    while told(&seen) != told_so_far {
        seen.push(next(feed, "the summing up is told").await);
    }
}

async fn until_snapshot(feed: &mut Feed) {
    while !matches!(next(feed, "the turn is told whole").await, ServerMsg::TurnSnapshot { .. }) {}
}

#[tokio::test]
async fn a_turn_that_sums_up_says_so_until_it_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), CLAUDE).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "look at the file").await;
    until_told(&mut feed, &[true, false, true]).await;
    // An app opened meanwhile hears of it right after the turn itself.
    let mut late = s.connect(None).await;
    until_snapshot(&mut late).await;
    assert!(matches!(next(&mut late, "what it is at").await, ServerMsg::SummingUp { chat: c, on: true, .. } if c == chat));
    std::fs::write(dir.path().join("go"), "").unwrap();
    let (rest, answer) = feed.until_bot_message().await;
    assert_eq!(told(&rest), [false]);
    assert_eq!(answer.parts, [Part::Text { text: "Read it.".into() }]);
    s.shutdown().await;
}

/// Everyone who reads the chat is told the turn whole when someone comes to it, which says nothing of the summing up.
#[tokio::test]
async fn someone_who_comes_to_the_chat_meanwhile_takes_the_line_from_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), CLAUDE).await;
    let chat = s.chat().await;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "look at the file").await;
    until_told(&mut feed, &[true, false, true]).await;
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&state).unwrap();
    let bot = &state.chats.iter().find(|c| c.id == chat).unwrap().bot;
    let shares = serde_json::json!({ "shares": [{ "person": "p-ada", "level": "talk" }], "together": true }).to_string();
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(&shares), &[]).await;
    assert_eq!(status, 200, "{body}");
    until_snapshot(&mut feed).await;
    assert!(matches!(next(&mut feed, "what it is at").await, ServerMsg::SummingUp { on: true, .. }));
    std::fs::write(dir.path().join("go"), "").unwrap();
    feed.until_bot_message().await;
    s.shutdown().await;
}

/// The apps take a new step as the end of the summing up, where the engine did not tell it; so does one that connects.
#[tokio::test]
async fn an_app_that_connects_after_the_bot_went_on_is_not_told_that_it_sums_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), CLAUDE).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "look at the file").await;
    until_told(&mut feed, &[true, false, true]).await;
    s.app.hub.tool(&chat, "x", Some("Bash"), protocol::ToolStatus::Running).await.unwrap();
    let mut late = s.connect(None).await;
    until_snapshot(&mut late).await;
    std::fs::write(dir.path().join("go"), "").unwrap();
    let (rest, _) = late.until_bot_message().await;
    assert_eq!(told(&rest), [] as [bool; 0]);
    s.shutdown().await;
}

/// A Claude CLI whose turn takes a step and is cut while it sums up, without a word that this is over; what it is told
/// after that it answers once a file `go` is beside it.
const CUT: &str = r##"#!/bin/sh
here="$(dirname "$0")"
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  if [ ! -e "$here/cut" ]; then
    : > "$here/cut"
    echo '{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"Bash","input":{}}}}'
    echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}'
    echo '{"type":"system","subtype":"status","status":"compacting"}'
    echo '{"type":"result","subtype":"success","is_error":true,"result":"API Error: 529 overloaded_error","num_turns":1}'
  else
    while [ ! -e "$here/go" ]; do sleep 0.05; done
    echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}'
    echo '{"type":"result","subtype":"success","is_error":false,"result":"Done.","num_turns":1}'
  fi
done
"##;

#[tokio::test]
async fn a_turn_cut_while_it_sums_up_does_not_say_so_as_it_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), CUT).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "look at the file").await;
    until_told(&mut feed, &[true, false]).await;
    std::fs::write(dir.path().join("go"), "").unwrap();
    let (rest, answer) = feed.until_bot_message().await;
    assert_eq!(told(&rest), [] as [bool; 0]);
    assert!(answer.parts.iter().any(|p| matches!(p, Part::Text { text } if text.contains("Done."))), "{:?}", answer.parts);
    s.shutdown().await;
}
