//! A turn sent again to a new process, because the first found its session already in use, is the same turn: one
//! that answers another bot still does not plan first, and words steered into it before the first process ended do
//! not keep it from ending. A small shell script plays the CLI: started to create the session it says the session is
//! in use and ends; started to resume it, it notes each mode it is told and answers.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::claude::{Claude, ClaudeConfig};
use engine::{ChatSetup, End, Event};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

fn chat(dir: &Path, plan_first: bool) -> Claude {
    let modes = dir.join("modes");
    let fake = format!(
        r#"#!/bin/sh
case " $* " in *" --resume "*) resumed=1 ;; *) resumed=0 ;; esac
while IFS= read -r line; do
  case "$line" in
    *set_permission_mode*)
      if [ "$resumed" = 1 ]; then printf '%s\n' "$line" | sed -n 's/.*"mode":"\([a-z]*\)".*/\1/p' >> '{}'; fi
      ;;
    *'"type":"user"'*)
      if [ "$resumed" = 0 ]; then
        sleep 0.5
        echo "Error: Session ID is already in use." >&2
        sleep 0.2
        exit 1
      fi
      echo '{{"type":"system","subtype":"init","session_id":"fake"}}'
      echo '{{"type":"result","subtype":"success","is_error":false,"result":"done","num_turns":1}}'
      ;;
  esac
done
"#,
        modes.display()
    );
    let bin = dir.join("claude");
    std::fs::write(&bin, fake).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup {
        workdir: dir.join("work"),
        private_dir: dir.join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        plan_first,
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    Claude::new(config, setup)
}

async fn end_of_turn(claude: &mut Claude) -> End {
    loop {
        if let Some(Event::Ended(end)) = tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("the turn ends") {
            return end;
        }
    }
}

#[tokio::test]
async fn a_turn_for_another_bot_sent_again_to_a_new_process_still_does_not_plan_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = chat(dir.path(), true);
    claude.plain_next();
    claude.start_turn("answer the other bot").await.unwrap();
    assert_eq!(end_of_turn(&mut claude).await, End::Done);
    claude.close().await;
    assert_eq!(std::fs::read_to_string(dir.path().join("modes")).unwrap_or_default(), "default\n", "the resuming process is told to leave plan mode");
}

#[tokio::test]
async fn words_steered_in_before_the_turn_is_sent_again_do_not_keep_it_from_ending() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = chat(dir.path(), false);
    claude.start_turn("first").await.unwrap();
    assert!(claude.steer("and also this"));
    assert_eq!(end_of_turn(&mut claude).await, End::Done);
    claude.close().await;
}
