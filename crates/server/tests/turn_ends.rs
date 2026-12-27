//! How a turn's end is told when the agent gives little to go on: a turn it calls done that said nothing, and one
//! that failed because the provider could not be reached.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MessageStatus;

/// A Claude CLI that ends a turn holding `empty` as done with nothing said, fails one holding `offline` as a
/// connection that could not be made, and answers any other.
const CLAUDE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  case "$line" in
    *empty*) echo '{"type":"result","subtype":"success","is_error":false,"result":"","num_turns":1}' ;;
    *offline*) echo '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"API Error: error sending request for url (https://api.anthropic.com/v1/messages): connection refused"}' ;;
    *) echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"hello"}]}}'
       echo '{"type":"result","subtype":"success","is_error":false,"result":"hello","num_turns":1}' ;;
  esac
done
"#;

#[tokio::test]
async fn a_turn_that_said_nothing_or_could_not_reach_the_provider_says_so() {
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
    let mut answer = async |nonce: &str, text: &str| {
        s.send(&chat, nonce, text).await;
        loop {
            let (_, m) = feed.until_bot_message().await;
            if m.chat == chat {
                return m;
            }
        }
    };

    let m = answer("n1", "empty please").await;
    assert_eq!(m.status, MessageStatus::Failed, "a turn that said nothing is no answer");
    assert!(m.error.as_deref().unwrap_or_default().contains("without an answer"), "{:?}", m.error);

    let m = answer("n2", "offline please").await;
    assert_eq!(m.status, MessageStatus::Failed);
    let error = m.error.unwrap_or_default();
    assert!(error.contains("connection refused") && error.contains("If the AI provider could not be reached"), "{error}");

    // The owner can read it as a report, though not send it from a server linked to nothing.
    let (status, report) = s.http("GET", &format!("/api/messages/{}/report", m.id), None, &[]).await;
    assert_eq!(status, 200, "{report}");
    let report: protocol::TurnReport = serde_json::from_str(&report).unwrap();
    assert!(report.text.contains("connection refused") && report.text.contains("OpenRustBot Server") && !report.sends, "{report:?}");
    assert!(!report.text.contains("offline please"), "what was said in the chat stays there: {report:?}");

    let m = answer("n3", "hi").await;
    assert_eq!(s.http("GET", &format!("/api/messages/{}/report", m.id), None, &[]).await.0, 400, "an answer that did not fail");
    assert_eq!((m.status, text_of(&m).as_str()), (MessageStatus::Done, "hello"));
    s.shutdown().await;
}
