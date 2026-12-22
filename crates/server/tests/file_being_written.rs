//! A file a bot writes is followed while the model still writes it, and nothing of that is kept with the answer.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Part, ServerMsg};

/// A Claude CLI whose turn writes a file, its input coming in pieces.
const WRITING_CLAUDE: &str = r##"#!/bin/sh
event() { echo "{\"type\":\"stream_event\",\"event\":$1}"; }
piece() { event "{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"$1\"}}"; }
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  event '{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"Write","input":{}}}'
  piece '{\"file_path\":\"/w/pla'
  piece 'n.md\",\"content\":\"# Plan'
  sleep 0.3
  piece '\\none'
  piece '\\ntwo\"}'
  event '{"type":"content_block_stop","index":0}'
  echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":false,"content":"ok"}]}}'
  echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Written."}]}}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"Written.","num_turns":1}'
done
"##;

#[tokio::test]
async fn a_file_is_followed_as_it_is_written() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, WRITING_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "write the plan").await;
    let (seen, answer) = feed.until_bot_message().await;
    let told: Vec<(String, u32, String)> = seen
        .into_iter()
        .filter_map(|m| match m {
            ServerMsg::Writing { chat: c, id, path, lines, text, .. } if c == chat && id == "t1" => Some((path, lines, text)),
            _ => None,
        })
        .collect();
    assert_eq!(told.first(), Some(&("/w/plan.md".to_owned(), 1, "# Plan".to_owned())), "{told:?}");
    assert_eq!(told.last(), Some(&("/w/plan.md".to_owned(), 3, "# Plan\none\ntwo".to_owned())), "{told:?}");
    assert!(matches!(answer.parts.as_slice(), [Part::Tool { .. }, Part::Text { .. }, ..]), "{:?}", answer.parts);
    s.shutdown().await;
}
