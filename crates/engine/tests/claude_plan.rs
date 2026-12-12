//! A bot that plans first starts each turn in plan mode, but not a turn that answers another bot: no person is there
//! to approve the plan. A small shell script plays the CLI and notes each mode it is told.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::claude::{Claude, ClaudeConfig};
use engine::{ChatSetup, Event};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

#[tokio::test]
async fn a_turn_for_another_bot_does_not_plan_first_and_the_next_one_does_again() {
    let dir = tempfile::tempdir().unwrap();
    let modes = dir.path().join("modes");
    let fake = format!(
        r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *set_permission_mode*)
      printf '%s\n' "$line" | sed -n 's/.*"mode":"\([a-z]*\)".*/\1/p' >> '{}'
      ;;
    *'"type":"user"'*)
      echo '{{"type":"system","subtype":"init","session_id":"fake"}}'
      echo '{{"type":"result","subtype":"success","is_error":false,"result":"done","num_turns":1}}'
      ;;
  esac
done
"#,
        modes.display()
    );
    let bin = dir.path().join("claude");
    std::fs::write(&bin, fake).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup {
        workdir: dir.path().join("work"),
        private_dir: dir.path().join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        plan_first: true,
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    let mut claude = Claude::new(config, setup);

    for for_bot in [false, true, false] {
        if for_bot {
            claude.plain_next();
        }
        claude.start_turn("go on").await.unwrap();
        while !matches!(tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("the turn ends"), Some(Event::Ended(_))) {}
    }
    claude.close().await;
    assert_eq!(std::fs::read_to_string(&modes).unwrap(), "plan\ndefault\nplan\n");
}
