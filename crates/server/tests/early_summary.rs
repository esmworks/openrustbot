//! A long chat at rest is summed up before the provider forgets it; a short one, and one kept only for minutes, is not.
//! A person who writes while it is being summed up does not wait for it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// A Claude CLI whose answer says it holds as many tokens, kept as long, as the `long`, `short` or `minutes` in the
/// person's words tells, and which sums up when told `/compact`, never ending it with a file `slow` beside it. What it is sent goes to `sent` beside it.
const CLAUDE: &str = r#"#!/bin/sh
sent="$(dirname "$0")/sent"
answer() { echo "{\"type\":\"assistant\",\"parent_tool_use_id\":null,\"message\":{\"id\":\"$3\",\"model\":\"m\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"answered\"}],\"usage\":{\"input_tokens\":2,\"cache_read_input_tokens\":$1,\"cache_creation_input_tokens\":10,\"output_tokens\":5,\"cache_creation\":{\"ephemeral_1h_input_tokens\":$2,\"ephemeral_5m_input_tokens\":3}}}}"; }
result() { echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"\",\"num_turns\":1,\"modelUsage\":{\"m\":{\"inputTokens\":2,\"outputTokens\":$1,\"costUSD\":0.01}}}"; }
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) printf '%s\n' "$line" >> "$sent"; echo '{"type":"system","subtype":"init","session_id":"fake"}' ;; esac
  case "$line" in
    */compact*)
      [ -e "$(dirname "$0")/slow" ] && continue
      echo '{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"manual","pre_tokens":150000,"post_tokens":4000}}'
      result 90 ;;
    *long*) answer 150000 10 a; result 5 ;;
    *short*) answer 40000 10 b; result 5 ;;
    *minutes*) answer 150000 0 c; result 5 ;;
  esac
done
"#;

async fn start(dir: &std::path::Path) -> Server {
    start_closing_after(dir, Duration::from_secs(60)).await
}

async fn start_closing_after(dir: &std::path::Path, idle: Duration) -> Server {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("claude");
    std::fs::write(&bin, CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.join("data"), |c| {
        c.idle_close = idle;
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    s.app.runners.summary_after_secs.store(1, Ordering::Relaxed);
    s
}

fn summed_up(dir: &std::path::Path) -> usize {
    std::fs::read_to_string(dir.join("sent")).unwrap_or_default().matches("/compact").count()
}

#[tokio::test]
async fn a_long_chat_at_rest_is_summed_up_once_and_what_it_took_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "long").await;
    let used = || async {
        sqlx::query_as::<_, (String, i64)>("SELECT turn, output_tokens FROM turn_usage WHERE turn LIKE 'summary-%'").fetch_all(&s.app.hub.read).await.unwrap()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while used().await.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the chat is summed up");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(used().await[0].1, 85, "only what the summing up wrote");
    let told: Vec<(String,)> = sqlx::query_as("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system'").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(told.len(), 1, "the person is told: {told:?}");
    // It holds little now, so it is not summed up again.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(summed_up(dir.path()), 1);
    // The next message is answered in the same session.
    let mut feed = s.connect(None).await;
    s.send(&chat, "2", "short").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.status, protocol::MessageStatus::Done);
    s.shutdown().await;
}

#[tokio::test]
async fn a_long_chat_whose_agent_closed_is_still_summed_up_and_then_lets_its_runner_go() {
    let dir = tempfile::tempdir().unwrap();
    let s = start_closing_after(dir.path(), Duration::from_millis(100)).await;
    let chat = s.chat().await;
    s.send(&chat, "1", "long").await;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while s.app.runners.has_runner(&chat).await {
        assert!(std::time::Instant::now() < deadline, "the runner leaves");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(summed_up(dir.path()), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_short_chat_and_one_kept_only_for_minutes_are_left_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    for (n, words) in ["short", "minutes"].into_iter().enumerate() {
        s.send(&chat, &n.to_string(), words).await;
        feed.until_bot_message().await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(summed_up(dir.path()), 0, "{words}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_written_while_the_chat_is_summed_up_is_answered_at_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("slow"), "").unwrap();
    let s = start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let first = s.send(&chat, "1", "long").await;
    feed.until_bot_message().await;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while summed_up(dir.path()) == 0 {
        assert!(std::time::Instant::now() < deadline, "the summing up begins");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Deleting a message asks the chat's runner, which answers while it sums up.
    let deleted = tokio::time::timeout(Duration::from_secs(5), s.http("DELETE", &format!("/api/messages/{}", first.message.id), None, &[])).await;
    assert_eq!(deleted.expect("the runner answers").0, 204);
    s.send(&chat, "2", "short").await;
    let (_, answer) = tokio::time::timeout(Duration::from_secs(10), feed.until_bot_message()).await.expect("the message is answered");
    assert_eq!(answer.status, protocol::MessageStatus::Done);
    s.shutdown().await;
}
