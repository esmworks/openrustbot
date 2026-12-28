//! Work an agent leaves running in the background ends after its turn, and the agent answers about it on its own:
//! that answer is shown as a turn of its own, and what the person writes next still gets its own answer.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{BackgroundWork, ChatMessage, MessageStatus, ServerMsg};

/// A Claude CLI that starts "background work" and answers about it on its own when it ends, as the real one does:
/// a `task_notification`, a new `init`, the answer and a `result`, with no line written to it. `quiet` work ends
/// without an answer, `die` work ends the process.
const BACKGROUND_CLAUDE: &str = r#"#!/bin/sh
say() { echo "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"$1\"}]}}"; echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"$1\",\"num_turns\":1}"; }
tasks() { echo "{\"type\":\"system\",\"subtype\":\"background_tasks_changed\",\"tasks\":$1}"; }
while IFS= read -r line; do
  case "$line" in
    *'"stop_task"'*) tasks '[]'; echo '{"type":"system","subtype":"task_notification","task_id":"b1","status":"stopped"}'; continue ;;
    *'"type":"user"'*) ;;
    *) continue ;;
  esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  case "$line" in
    *build-slowly*)
      tasks '[{"task_id":"b1"}]'
      say "started"
      ( sleep 1; tasks '[]'; echo '{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed"}'; sleep 3
        echo '{"type":"system","subtype":"init","session_id":"fake"}'; say "the build finished" ) & ;;
    *build*)
      tasks '[{"task_id":"b1"}]'
      say "started"
      ( sleep 1; tasks '[]'; echo '{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed"}'
        echo '{"type":"system","subtype":"init","session_id":"fake"}'; say "the build finished" ) & ;;
    *serve*)
      tasks '[{"task_id":"b1","description":"Serve the page","start_time":7}]'
      say "started" ;;
    *quiet*)
      say "started"
      ( sleep 1; echo '{"type":"system","subtype":"task_summary","detail":null}'; tasks '[]' ) & ;;
    *notify*)
      say "started"
      ( sleep 1; echo '{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed"}' ) & ;;
    *die*)
      say "started"
      ( sleep 1; kill $$ ) & ;;
    *)
      say "answered: $(printf '%s' "$line" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p' | sed 's/.*\\n//')" ;;
  esac
done
"#;

async fn start(dir: &std::path::Path) -> Server {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("claude");
    std::fs::write(&bin, BACKGROUND_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    Server::start_with(&dir.join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: true, transcript: None, sandbox: None });
    })
    .await
}

/// The next bot message in `chat` not read before: a feed sends a message again when it changes.
async fn answer(feed: &mut Feed, chat: &str) -> ChatMessage {
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == chat && SEEN.with(|seen| seen.borrow_mut().insert(m.id.clone())) {
            return m;
        }
    }
}

thread_local! {
    static SEEN: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}

#[tokio::test]
async fn what_the_agent_says_when_background_work_ends_is_shown_as_its_own_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "build it").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "started");
    let unasked = answer(&mut feed, &chat).await;
    assert_eq!(unasked.status, MessageStatus::Done, "{:?}", unasked.error);
    assert_eq!(text_of(&unasked), "the build finished");

    // The person's next words get their own answer, not the end of the agent's.
    s.send(&chat, "n2", "thanks").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "answered: thanks");
    s.shutdown().await;
}

#[tokio::test]
async fn words_written_while_the_agent_is_about_to_answer_on_its_own_wait_for_that_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "build-slowly").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "started");
    // The work has ended and the agent is about to answer about it when the person writes.
    tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
    s.send(&chat, "n2", "anything new").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "the build finished");
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "answered: anything new");
    s.shutdown().await;
}

#[tokio::test]
async fn background_work_that_ends_without_an_answer_or_takes_the_agent_with_it_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    // Told background work ended, the agent may still say nothing: the person is held back a few seconds at most.
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    for (n, words) in [("q", "quiet"), ("d", "die"), ("n", "notify")] {
        s.send(&chat, &format!("{n}1"), words).await;
        assert_eq!(text_of(&answer(&mut feed, &chat).await), "started");
        tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
        assert!(s.app.hub.running_turn(&chat).await.is_none(), "{words}: no turn was opened");
        s.send(&chat, &format!("{n}2"), "hello").await;
        let next = answer(&mut feed, &chat).await;
        // A message the agent's own turn left would have come first.
        assert_eq!(text_of(&next), "answered: hello", "{words}: {:?}", next.error);
    }
    s.shutdown().await;
}

/// What the feed says next runs in the background of `chat`.
async fn background(feed: &mut Feed, chat: &str) -> Vec<BackgroundWork> {
    loop {
        if let ServerMsg::Background { chat: of, work } = feed.next().await
            && of == chat
        {
            return work;
        }
    }
}

#[tokio::test]
async fn work_left_running_is_shown_until_the_person_ends_it_though_no_turn_runs() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "serve it").await;
    let left = vec![BackgroundWork { id: "b1".into(), what: "Serve the page".into(), since: Some(7) }];
    assert_eq!(background(&mut feed, &chat).await, left);
    while s.app.hub.running_turn(&chat).await.is_some() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // An app that connects later is told of it too.
    let mut late = s.connect(None).await;
    assert_eq!(background(&mut late, &chat).await, left);

    let stop = format!("/api/chats/{chat}/background/b1/stop");
    assert_eq!(s.http("POST", &stop, None, &[]).await.0, 204);
    assert!(background(&mut feed, &chat).await.is_empty());
    assert!(s.app.left_running.all().is_empty());
    // Pressed again, or for work that ended by itself: nothing is left to end, which is what was asked.
    assert_eq!(s.http("POST", &stop, None, &[]).await.0, 204);
    s.send(&chat, "n2", "thanks").await;
    loop {
        let m = answer(&mut feed, &chat).await;
        if text_of(&m) != "started" {
            assert_eq!(text_of(&m), "answered: thanks");
            break;
        }
    }
    s.shutdown().await;
}

/// The bot answered on its backup while its own account rested. Once that has recovered, the next turn would go back to
/// it in a new process, and work left running under the old one would end with it: the return waits for the work.
#[tokio::test]
async fn a_return_to_the_first_account_waits_for_work_left_running_on_the_backup() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let made = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "claude").await.unwrap();
    let chat = made.chat.id;
    let account = serde_json::json!({ "label": "Backup", "credential": "token", "secret": "tok-a" }).to_string();
    let (status, body) = s.http("POST", "/api/accounts", Some(&account), &[]).await;
    assert_eq!(status, 200, "{body}");
    let backup: protocol::AiAccount = serde_json::from_str(&body).unwrap();
    let list = serde_json::json!({ "backupAccounts": [backup.id] }).to_string();
    assert_eq!(s.http("PATCH", &format!("/api/bots/{}", made.bot.id), Some(&list), &[]).await.0, 200);
    let resting = &s.app.runners.resting;
    resting.rest("default", server::now_ms() + 3_600_000);
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "serve it").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "started");
    assert_eq!(s.app.left_running.all().len(), 1);

    resting.free("claude", "default");
    s.send(&chat, "n2", "hello").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "answered: hello");
    assert_eq!(s.app.left_running.all().len(), 1, "the work still runs");

    // The backup rests now: the turn cannot stay on it, and moves although the work ends.
    resting.rest(&backup.id, server::now_ms() + 3_600_000);
    s.send(&chat, "n3", "hello again").await;
    assert_eq!(text_of(&answer(&mut feed, &chat).await), "answered: hello again");
    assert!(s.app.left_running.all().is_empty());
    s.shutdown().await;
}
