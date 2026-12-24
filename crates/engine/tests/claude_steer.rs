//! Words sent into a running turn are taken up in it: the CLI ends what it was doing with a `result` of its own,
//! starts on the words and ends with its answer, and only that answer ends the turn. A small shell script plays the
//! CLI as it was seen to behave.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::claude::{Claude, ClaudeConfig};
use engine::{ChatSetup, End, Event};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const FAKE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"priority":"now"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"queued\"}"
      sleep 0.3
      echo '{"type":"result","subtype":"success","is_error":false,"result":"","num_turns":2}'
      echo '{"type":"command_lifecycle","command_uuid":"first","state":"cancelled"}'
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"started\"}"
      echo '{"type":"result","subtype":"success","is_error":false,"result":"both","num_turns":1,"modelUsage":{"m":{"inputTokens":5,"outputTokens":7,"costUSD":0.01}}}'
      ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      ;;
  esac
done
"#;

#[tokio::test]
async fn words_sent_into_a_turn_are_answered_in_it() {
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

    assert!(!claude.steer("too early"), "no turn runs to take words");
    claude.start_turn("first").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(claude.steer("and also this"));
    // Only the answer's result carries what was used: seen before the end, the turn did not end at the empty one.
    let mut used = false;
    let end = loop {
        match tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("the turn ends").unwrap() {
            Event::Usage(_) => used = true,
            Event::Ended(end) => break end,
            _ => {}
        }
    };
    assert_eq!(end, End::Done);
    assert!(used, "the turn ended at the result before the words were taken up");
    assert!(!claude.steer("after the end"), "the turn is over");
    claude.close().await;
}

/// Answers each message with its result at once, what it used on the same line.
const ANSWERS_AT_ONCE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"result","subtype":"success","is_error":false,"result":"done","num_turns":1,"modelUsage":{"m":{"inputTokens":5,"outputTokens":7,"costUSD":0.01}}}'
      ;;
  esac
done
"#;

#[tokio::test]
async fn words_sent_after_the_turn_is_read_to_its_end_are_refused_so_they_wait() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, ANSWERS_AT_ONCE).unwrap();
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
    claude.start_turn("first").await.unwrap();
    // The result line gives what was used and the end together; the use is taken first, the end still waits.
    loop {
        match tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("an event").unwrap() {
            Event::Usage(_) => break,
            Event::Ended(_) => panic!("the use comes before the end"),
            _ => {}
        }
    }
    assert!(!claude.steer("just too late"), "the turn's end is already read");
    let end = tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("the end").unwrap();
    assert_eq!(end, Event::Ended(End::Done));
    claude.close().await;
}

/// Runs a tool that takes until the words sent meanwhile are cancelled or moved to the background, and logs what it reads.
const RUNS_A_TOOL: &str = r#"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  case "$line" in
    *'"subtype":"background_tasks"'*)
      echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"moved"}]}}'
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"started\"}"
      echo '{"type":"result","subtype":"success","is_error":false,"result":"both","num_turns":1}' ;;
    *'"subtype":"cancel_async_message"'*)
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"cancelled\"}" ;;
    *'"subtype":"interrupt"'*)
      echo '{"type":"result","subtype":"error_during_execution","is_error":true}' ;;
    *'"uuid":"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"queued\"}"
      case "$line" in *moved*) echo '{"type":"system","subtype":"task_started","tool_use_id":"t1"}' ;; esac ;;
    *'next one'*)
      echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","num_turns":1}' ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"t1","name":"Bash"}}}' ;;
  esac
done
"#;

async fn until(claude: &mut Claude, wanted: impl Fn(&Event) -> bool) -> Event {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("an event").unwrap();
        if wanted(&event) {
            return event;
        }
    }
}

/// A turn of the script that has its tool running, and where the script logs.
async fn with_a_tool_running(dir: &std::path::Path) -> (Claude, std::path::PathBuf) {
    let bin = dir.join("claude");
    std::fs::write(&bin, RUNS_A_TOOL).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let setup = ChatSetup {
        workdir: dir.join("work"),
        private_dir: dir.join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.workdir).unwrap();
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    let mut claude = Claude::new(config, setup);
    claude.start_turn("first").await.unwrap();
    until(&mut claude, |e| matches!(e, Event::ToolStarted { .. })).await;
    (claude, dir.join("claude.log"))
}

#[tokio::test]
async fn words_sent_while_a_command_runs_do_not_cut_it_off_and_move_it_to_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let (mut claude, log) = with_a_tool_running(dir.path()).await;
    assert!(claude.steer("this may be moved"));
    let end = until(&mut claude, |e| matches!(e, Event::Ended(_))).await;
    assert_eq!(end, Event::Ended(End::Done));
    let log = std::fs::read_to_string(log).unwrap();
    assert!(!log.contains("priority"), "the words would cut the tool off: {log}");
    assert_eq!(log.matches("background_tasks").count(), 1, "{log}");
    claude.close().await;
}

#[tokio::test]
async fn words_still_waiting_when_the_turn_is_stopped_go_with_the_next_turn_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut claude, log) = with_a_tool_running(dir.path()).await;
    assert!(claude.steer("use the blue one"));
    claude.stop().await.unwrap();
    let end = until(&mut claude, |e| matches!(e, Event::Ended(_))).await;
    assert_eq!(end, Event::Ended(End::Stopped));
    for text in ["next one", "next one again"] {
        claude.start_turn(text).await.unwrap();
        until(&mut claude, |e| matches!(e, Event::Ended(_))).await;
    }
    let log = std::fs::read_to_string(log).unwrap();
    let at = |what: &str| log.find(what).unwrap_or_else(|| panic!("no {what} in {log}"));
    assert!(at("cancel_async_message") < at(r#""subtype":"interrupt""#), "taken back before the stop: {log}");
    let next: Vec<&str> = log.lines().filter(|l| l.contains("next one")).collect();
    assert!(next[0].contains("use the blue one"), "the person's words are not lost: {next:?}");
    assert!(!next[1].contains("use the blue one"), "and are told once: {next:?}");
    claude.close().await;
}

#[tokio::test]
async fn words_taken_out_of_a_turn_to_be_read_now_start_the_next_one_and_are_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let (mut claude, log) = with_a_tool_running(dir.path()).await;
    assert!(claude.steer_message("next one, the blue", Some("m1")));
    assert_eq!(claude.unread().collect::<Vec<_>>(), ["m1"], "they wait for the tool");
    assert_eq!(claude.take_unread(), [("m1".to_owned(), "next one, the blue".to_owned())]);
    assert_eq!(claude.unread().count(), 0);
    claude.stop().await.unwrap();
    let end = until(&mut claude, |e| matches!(e, Event::Ended(_))).await;
    assert_eq!(end, Event::Ended(End::Stopped));
    claude.start_turn("next one, the blue").await.unwrap();
    until(&mut claude, |e| matches!(e, Event::Ended(_))).await;
    let log = std::fs::read_to_string(log).unwrap();
    assert!(log.find("cancel_async_message") < log.find(r#""subtype":"interrupt""#), "taken back before the stop: {log}");
    let last = log.lines().rfind(|l| l.contains("next one, the blue")).unwrap();
    assert_eq!(last.matches("next one, the blue").count(), 1, "{last}");
    claude.close().await;
}

/// Runs a tool and a sub-agent for the first message. Words sent with the priority `now` cut them off, as the CLI does;
/// words without it are taken up when both have ended, and the turn has one result. It writes what it was asked to move
/// to the background into `moved`.
const WORKS_FOR_A_WHILE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"background_tasks"'*)
      printf '%s' "$line" | sed -n 's/.*"tool_use_id":"\([^"]*\)".*/\1/p' >> moved
      echo '{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"sub","content":"Async agent launched"}]}}'
      ;;
    *'"priority":"now"'*)
      echo '{"type":"result","subtype":"success","is_error":true,"result":"the mail was cut off"}'
      ;;
    *'"uuid"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"queued\"}"
      echo '{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"mail","content":"Sent"}]}}'
      echo "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"started\"}"
      echo '{"type":"result","subtype":"success","is_error":false,"result":"both","num_turns":1}'
      ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"fake"}'
      echo '{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","content":[{"type":"tool_use","id":"mail","name":"mcp__openrustbot__gmail_send","input":{}},{"type":"tool_use","id":"sub","name":"Agent","input":{"description":"Look it up","prompt":"Look"}}]}}'
      ;;
  esac
done
"#;

#[tokio::test]
async fn words_sent_while_a_tool_runs_let_it_finish_and_a_sub_agent_goes_on_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, WORKS_FOR_A_WHILE).unwrap();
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
    let moved = setup.workdir.join("moved");
    let mut claude = Claude::new(config, setup);
    claude.start_turn("send the mail").await.unwrap();
    // The title comes with the whole message that starts the call.
    loop {
        match tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("an event").unwrap() {
            Event::ToolTitled { id, .. } if id == "sub" => break,
            Event::Ended(end) => panic!("ended early: {end:?}"),
            _ => {}
        }
    }
    assert!(claude.steer("and what is 2+2?"));
    let end = loop {
        if let Event::Ended(end) = tokio::time::timeout(Duration::from_secs(10), claude.next_event()).await.expect("the turn ends").unwrap() {
            break end;
        }
    };
    assert_eq!(end, End::Done);
    assert_eq!(std::fs::read_to_string(moved).unwrap().trim(), "sub", "only the sub-agent is moved");
    claude.close().await;
}
