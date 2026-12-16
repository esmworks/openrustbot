//! A restart cuts a turn only between two steps. The words before a step may be read while the CLI has already
//! written the step's start: the driver finds that start among the lines not read yet, and hands it on afterwards as
//! it would have. A small shell script stands in for the CLI.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::Event;
use engine::claude::{Claude, ClaudeConfig};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const FAKE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"text","text":""}}}'
      echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Now I look."}}}'
      case "$line" in
        *step*)
          echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"t1","name":"Bash"}}}'
          ;;
      esac
      sleep 60
      ;;
  esac
done
"#;

fn claude(dir: &std::path::Path) -> Claude {
    let bin = dir.join("claude");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = engine::ChatSetup {
        workdir: dir.join("work"),
        private_dir: dir.join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    Claude::new(config, setup)
}

/// Starts a turn and reads it up to its first words, leaving the lines after them unread.
async fn up_to_words(claude: &mut Claude, text: &str) {
    claude.start_turn(text).await.unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("words come").unwrap();
        if matches!(event, Event::Text(_)) {
            break;
        }
    }
    // The lines after the words reach the driver unread.
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test]
async fn a_step_begun_after_the_words_read_is_found_and_still_handed_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = claude(dir.path());
    up_to_words(&mut claude, "take a step").await;
    assert!(claude.step_begun_unread());
    let next = tokio::time::timeout(Duration::from_secs(5), claude.next_event()).await.unwrap().unwrap();
    assert!(matches!(next, Event::ToolStarted { ref id, .. } if id == "t1"), "{next:?}");
    claude.close().await;
}

#[tokio::test]
async fn words_with_no_step_after_them_may_be_cut() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = claude(dir.path());
    up_to_words(&mut claude, "just talk").await;
    assert!(!claude.step_begun_unread());
    claude.close().await;
}
