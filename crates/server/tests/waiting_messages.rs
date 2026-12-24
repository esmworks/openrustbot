//! The apps are told which of a person's messages the bot has yet to read, and one of them can be read now: the turn it
//! waits behind stops and the next one answers it.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, WaitingMessage};

/// The next word on what waits: the messages, and whether the turn they wait behind does work of its own.
async fn told(feed: &mut Feed) -> (Vec<WaitingMessage>, bool) {
    loop {
        if let ServerMsg::Waiting { messages, other_work, .. } = feed.next().await {
            return (messages, other_work);
        }
    }
}

async fn turn_started(feed: &mut Feed) {
    while !matches!(feed.next().await, ServerMsg::TurnStarted { .. }) {}
}

async fn send_now(s: &Server, message: &str) -> u16 {
    s.http("POST", &format!("/api/messages/{message}/now"), None, &[]).await.0
}

fn waits(id: &str, in_turn: bool) -> WaitingMessage {
    WaitingMessage { id: id.into(), in_turn }
}

/// The bot's next answer holding `words`, past the stopped turn's.
async fn answer_with(feed: &mut Feed, words: &str) -> String {
    loop {
        let said = text_of(&feed.until_bot_message().await.1);
        if said.contains(words) {
            return said;
        }
    }
}

#[tokio::test]
async fn a_message_behind_a_turn_is_told_and_read_now_before_other_work() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let first = s.send(&chat, "n1", "slowest please").await.message;
    turn_started(&mut feed).await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.runners.send(&row, server::runner::Command::Pressed { prompt: "slowest work".into(), marks: Default::default() }).await;
    let second = s.send(&chat, "n2", "kiraz").await.message;
    assert_eq!(told(&mut feed).await, (vec![waits(&second.id, false)], false));
    // An app that connects meanwhile is told too.
    let mut another = s.connect(None).await;
    assert_eq!(told(&mut another).await.0, [waits(&second.id, false)]);

    // The message the turn answers is being read: asking for it cuts nothing.
    assert_eq!(send_now(&s, &first.id).await, 204);
    assert!(s.app.hub.running(&chat).await);
    assert_eq!(send_now(&s, "nothing").await, 404);

    assert_eq!(send_now(&s, &second.id).await, 204);
    assert_eq!(told(&mut feed).await, (vec![], false), "its own turn reads it");
    assert_eq!(answer_with(&mut feed, "kiraz").await, "You wrote: kiraz");

    // The work it passed goes on after it, and what is written then waits behind work of its own.
    turn_started(&mut feed).await;
    let third = s.send(&chat, "n3", "erik").await.message;
    assert_eq!(told(&mut feed).await, (vec![waits(&third.id, false)], true));
    assert_eq!(send_now(&s, &third.id).await, 204);
    assert_eq!(answer_with(&mut feed, "erik").await, "You wrote: erik");
    s.shutdown().await;
}

/// A Claude CLI whose first turn runs a tool until it is interrupted; words sent into it wait. A later turn is answered.
const BUSY_CLAUDE: &str = r##"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  case "$line" in
    *'"subtype":"interrupt"'*)
      echo '{"type":"result","subtype":"error_during_execution","is_error":true}'
      stopped=1 ;;
    *'"uuid":"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"queued\"}" ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      if [ -n "$stopped" ]; then
        echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Read it."}]}}'
        echo '{"type":"result","subtype":"success","is_error":false,"result":"Read it.","num_turns":1}'
      else
        echo '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"t1","name":"mcp__openrustbot__browser_open"}}}'
      fi ;;
  esac
done
"##;

#[tokio::test]
async fn a_message_waiting_for_a_step_of_the_turn_is_read_now_in_a_turn_of_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, BUSY_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let log = dir.path().join("claude.log");
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "open the page").await;
    while !matches!(feed.next().await, ServerMsg::Tool { .. }) {}
    let second = s.send(&chat, "n2", "try once more").await.message;
    assert_eq!(told(&mut feed).await, (vec![waits(&second.id, true)], false));
    let (status, _) = s.http("DELETE", &format!("/api/messages/{}", second.id), None, &[]).await;
    assert_eq!(status, 409, "the turn is about to read it");

    assert_eq!(send_now(&s, &second.id).await, 204);
    assert_eq!(answer_with(&mut feed, "Read it.").await, "Read it.");
    let log = std::fs::read_to_string(log).unwrap();
    let last = log.lines().rfind(|l| l.contains("try once more")).unwrap();
    assert!(!last.contains(r#""uuid":""#), "a turn of its own: {last}");
    assert_eq!(last.matches("try once more").count(), 1, "told once: {last}");
    s.shutdown().await;
}
