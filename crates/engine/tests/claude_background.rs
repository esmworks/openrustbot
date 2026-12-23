//! Work a Claude bot left running in the background is listed, is ended when the person says so, and does not go on
//! after the server that started the bot is gone. A small shell script stands in for the CLI.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::claude::{Claude, ClaudeConfig};
use engine::{BackgroundWork, ChatSetup, Event, Woke};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

/// Lists one piece of background work with its first answer, and an empty list once told to stop it, as the CLI does:
/// with a notification that it was stopped and no answer about it. Its own pid is left in `pid`.
const FAKE: &str = r#"#!/bin/sh
echo $$ > pid
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*'crash'*) exit 1 ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"Build it","start_time":7}]}'
      echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
      ;;
    *'"subtype":"stop_task"'*'"task_id":"b1"'* | *'"task_id":"b1"'*'"subtype":"stop_task"'*)
      echo '{"type":"system","subtype":"task_notification","task_id":"b1","status":"stopped"}'
      echo '{"type":"system","subtype":"background_tasks_changed","tasks":[]}'
      ;;
  esac
done
# As the CLI with work in the background: its closed input does not end it.
[ -e outlive ] && exec sleep 60
"#;

fn claude(dir: &Path) -> Claude {
    let bin = dir.join("claude");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup { workdir: dir.join("work"), private_dir: dir.join("private"), session_id: uuid::Uuid::new_v4().to_string(), ..Default::default() };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    Claude::new(config, setup)
}

async fn turn(claude: &mut Claude) {
    claude.start_turn("build it").await.unwrap();
    while !matches!(tokio::time::timeout(Duration::from_secs(20), claude.next_event()).await.expect("the turn ends"), Some(Event::Ended(_))) {}
}

#[tokio::test]
async fn work_in_the_background_is_listed_and_off_the_list_as_it_is_told_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = claude(dir.path());
    turn(&mut claude).await;
    assert_eq!(claude.background(), [BackgroundWork { id: "b1".into(), what: "Build it".into(), since: Some(7) }]);

    assert!(!claude.stop_background("another"), "only work that runs is stopped");
    assert!(claude.stop_background("b1"));
    assert!(!claude.works_in_background(), "at once: nobody may read the CLI's answer for a while");
    let more = tokio::time::timeout(Duration::from_millis(500), claude.unasked()).await;
    assert!(more.is_err(), "the CLI's answer brings nothing back: {more:?}");
    let before = std::time::Instant::now();
    assert!(!claude.adopt_waiting().await);
    assert!(before.elapsed() < Duration::from_secs(1), "the person's next words wait for no answer about stopped work");
    claude.close().await;
}

#[tokio::test]
async fn work_in_the_background_goes_from_the_list_with_a_process_that_dies() {
    let dir = tempfile::tempdir().unwrap();
    let mut during = claude(dir.path());
    turn(&mut during).await;
    assert!(during.works_in_background());
    during.start_turn("crash").await.unwrap();
    let end = loop {
        if let Some(Event::Ended(end)) = tokio::time::timeout(Duration::from_secs(20), during.next_event()).await.expect("the turn ends") {
            break end;
        }
    };
    assert!(matches!(end, engine::End::Failed(_)), "{end:?}");
    assert!(!during.works_in_background());
    during.close().await;
}

#[tokio::test]
async fn a_process_that_ends_between_turns_tells_that_nothing_runs_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let mut between = claude(dir.path());
    turn(&mut between).await;
    let pid = std::fs::read_to_string(dir.path().join("work/pid")).unwrap().trim().parse::<i32>().unwrap();
    unsafe { libc::kill(pid, libc::SIGKILL) };
    let woke = tokio::time::timeout(Duration::from_secs(10), between.unasked()).await.expect("the list changes");
    assert_eq!(woke, Woke::Background);
    assert!(!between.works_in_background());
}

/// Set for the copy of this test program that plays the server.
#[cfg(target_os = "linux")]
const SERVER_IN: &str = "AGENT_TIED_TEST_DIR";

/// Not a test of its own: the server's part of the next one, in a process that can be killed.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn plays_the_server() {
    let Some(dir) = std::env::var_os(SERVER_IN) else { return };
    let dir = std::path::PathBuf::from(dir);
    // The thread the agent is started from ends at once, as an async runtime's may; the agent must not end with it.
    let runtime = tokio::runtime::Handle::current();
    let started = std::thread::spawn(move || {
        let mut claude = claude(&dir);
        runtime.block_on(async { claude.start_turn("build it").await.unwrap() });
        claude
    });
    let _claude = started.join().unwrap();
    std::future::pending::<()>().await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_agent_ends_with_a_server_that_is_killed_and_not_with_the_thread_that_started_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("work")).unwrap();
    std::fs::write(dir.path().join("work/outlive"), "").unwrap();
    let mut server = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "plays_the_server", "--nocapture"])
        .env(SERVER_IN, dir.path())
        .spawn()
        .unwrap();
    let pid_file = dir.path().join("work/pid");
    let mut pid = None;
    for _ in 0..200 {
        pid = std::fs::read_to_string(&pid_file).ok().and_then(|p| p.trim().parse::<i32>().ok());
        if pid.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pid = pid.expect("the agent started");
    // One that ended and that nobody has waited for yet still has a pid, so its state is read.
    let alive = || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(alive(), "the agent went on after the thread that started it ended");

    server.kill().unwrap();
    server.wait().unwrap();
    for _ in 0..100 {
        if !alive() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    unsafe { libc::kill(pid, libc::SIGKILL) };
    panic!("the agent outlived the server");
}
