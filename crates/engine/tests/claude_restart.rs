//! A `claude` process that ends while no turn runs is started again by the next turn, instead of the turn
//! failing on a process that is gone. A small shell script stands in for the CLI: it answers each message with a
//! line of text and a result.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::claude::{Claude, ClaudeConfig};
use engine::{ChatSetup, End, Event};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const FAKE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"text","text":""}}}'
      echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"tamam"}}}'
      echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
      ;;
  esac
done
"#;

async fn turn(claude: &mut Claude, text: &str) -> (String, End) {
    claude.start_turn(text).await.unwrap();
    let mut said = String::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), claude.next_event()).await.expect("turn ends").unwrap();
        match event {
            Event::Text(t) => said.push_str(&t),
            Event::Ended(end) => return (said, end),
            _ => {}
        }
    }
}

#[tokio::test]
async fn a_process_that_ended_between_turns_is_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup {
        workdir: dir.path().join("work"),
        private_dir: dir.path().join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    let mut claude = Claude::new(config, setup);

    let (said, end) = turn(&mut claude, "bir").await;
    assert_eq!((said.as_str(), end), ("tamam", End::Done));

    // The process ends while the chat is idle, as when it crashes or is killed.
    let first = claude.pid().expect("the process runs");
    let killed = std::process::Command::new("kill").args(["-9", &first.to_string()]).status().unwrap();
    assert!(killed.success());
    tokio::time::sleep(Duration::from_millis(300)).await;

    let (said, end) = turn(&mut claude, "iki").await;
    assert_eq!((said.as_str(), end), ("tamam", End::Done), "the second turn runs in a new process");
    assert_ne!(claude.pid(), Some(first));
    claude.close().await;
}

const BACKGROUND: &str = r#"#!/bin/sh
n=0
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      n=$((n + 1))
      if [ "$n" = 1 ]; then
        echo '{"type":"system","subtype":"background_tasks_changed","tasks":[{"id":"t1"}]}'
      else
        echo '{"type":"system","subtype":"background_tasks_changed","tasks":[]}'
      fi
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
      ;;
  esac
done
"#;

#[tokio::test]
async fn the_hour_long_cache_waits_for_background_work_to_end_rather_than_being_given_up() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, BACKGROUND).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup {
        workdir: dir.path().join("work"),
        private_dir: dir.path().join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        short_cache: true,
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    let mut claude = Claude::new(config, setup);

    // A bot's turn leaves work running in the background.
    claude.set_person(false);
    turn(&mut claude, "bir").await;
    let first = claude.pid().expect("the process runs");
    assert!(claude.works_in_background());

    // A person writes: the process is kept for the work, which ends in this turn.
    claude.set_person(true);
    turn(&mut claude, "iki").await;
    assert_eq!(claude.pid(), Some(first), "background work is not cut off");
    assert!(!claude.works_in_background());

    // The next turn starts the process again, with the hour-long cache.
    claude.set_person(true);
    turn(&mut claude, "üç").await;
    assert_ne!(claude.pid(), Some(first), "the restart was put off, not given up");
    claude.close().await;
}

#[tokio::test]
async fn a_chat_that_reaches_the_whole_computer_starts_again_when_the_server_s_data_holds_new_folders() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let data = dir.path().join("data");
    let sandbox = Some(engine::claude::Sandbox { hidden: vec![data.clone()], around: false });
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox };
    let setup = ChatSetup {
        workdir: data.join("workspaces").join("b"),
        private_dir: dir.path().join("private"),
        server_dir: data.clone(),
        whole_computer: true,
        session_id: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    let mut claude = Claude::new(config, setup);

    turn(&mut claude, "bir").await;
    let first = claude.pid().expect("the process runs");
    turn(&mut claude, "iki").await;
    assert_eq!(claude.pid(), Some(first), "nothing changed, so the process stays");

    // Another chat's folder appears next to this one's; the walls drawn at the start do not close it to writes.
    std::fs::create_dir_all(data.join("workspaces").join("c")).unwrap();
    turn(&mut claude, "üç").await;
    assert_ne!(claude.pid(), Some(first), "the process is started again behind walls that close the new folder");
    claude.close().await;
}
