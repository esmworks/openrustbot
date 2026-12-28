//! A turn that stops to sum the conversation up says so to the apps, also to one that connects meanwhile, and nothing of
//! it is kept with the answer.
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

#[tokio::test]
async fn a_turn_that_sums_up_says_so_until_it_is_done() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "look at the file").await;
    let mut seen = vec![];
    while told(&seen) != [true, false, true] {
        seen.push(tokio::time::timeout(std::time::Duration::from_secs(15), feed.next()).await.expect("the summing up is told"));
    }
    // An app opened meanwhile hears of it right after the turn itself.
    let mut late = s.connect(None).await;
    loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(15), late.next()).await.expect("the turn is told");
        if matches!(msg, ServerMsg::TurnSnapshot { .. }) {
            break;
        }
    }
    assert!(matches!(late.next().await, ServerMsg::SummingUp { chat: c, on: true, .. } if c == chat));
    std::fs::write(dir.path().join("go"), "").unwrap();
    let (rest, answer) = feed.until_bot_message().await;
    assert_eq!(told(&rest), [false]);
    assert_eq!(answer.parts, [Part::Text { text: "Read it.".into() }]);
    s.shutdown().await;
}
