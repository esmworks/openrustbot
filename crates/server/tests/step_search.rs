//! A bot finds what it did, not only what was said about it: the steps of its turns answer its searches, until the
//! message that took them goes.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::Part;
use serde_json::{Value, json};

/// A Claude CLI whose turn runs two commands, one of which fails, and whose answer names neither.
const WORKING_CLAUDE: &str = r#"#!/bin/sh
step() { echo "{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"$1\",\"name\":\"Bash\"}}}"
  echo "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"$1\",\"name\":\"Bash\",\"input\":{\"command\":\"true\",\"description\":\"$2\"}}]}}"
  echo "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"$1\",\"is_error\":$3,\"content\":\"$4\"}]}}"; }
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  step t1 'Convert the Şahin invoice to PDF' false ok
  step t2 'Upload to the archive' true 'no space left'
  echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"All done."}]}}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"All done.","num_turns":1}'
done
"#;

async fn search(s: &Server, key: &str, args: Value) -> String {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "search_chats", "arguments": args } });
    let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    serde_json::from_str::<Value>(&text).unwrap()["result"]["content"][0]["text"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_bot_finds_the_steps_its_answer_did_not_speak_of() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, WORKING_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "go ahead").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.parts.iter().filter(|p| matches!(p, Part::Tool { .. })).count(), 2, "{:?}", answer.parts);
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    // Letters match their plain forms, and only the step that holds the words is given.
    let found = search(&s, &key, json!({ "query": "sahin invoice" })).await;
    assert!(found.contains("· steps ·") && found.contains("- Bash: Convert the Şahin invoice to PDF"), "{found}");
    assert!(!found.contains("archive"), "{found}");
    // One that failed says why, and is found by it.
    let found = search(&s, &key, json!({ "query": "space archive" })).await;
    assert!(found.contains("Upload to the archive (failed: no space left)"), "{found}");
    // What was said comes as before, and a step found keeps the words from being called half found.
    assert!(search(&s, &key, json!({ "query": "done" })).await.contains("All done."));
    assert!(!found.contains("No message holds every word"), "{found}");

    // A step that holds every word does not hide a message that holds some of them.
    s.send(&chat, "n2", "The invoice for Kaya is late").await;
    feed.until_bot_message().await;
    let found = search(&s, &key, json!({ "query": "sahin invoice pdf" })).await;
    assert!(found.starts_with('[') && found.contains("Convert the Şahin invoice to PDF"), "{found}");
    let (steps, said) = found.split_once("No message holds every word").expect("the messages are told apart");
    assert!(steps.contains("· steps ·") && said.contains("The invoice for Kaya is late"), "{found}");

    // The steps go with their message.
    let ids = [answer.id.clone()];
    s.app.hub.delete_messages(&chat, &ids).await.unwrap();
    let found = search(&s, &key, json!({ "query": "archive" })).await;
    assert_eq!(found.matches("· steps ·").count(), 1, "only the second answer's are left: {found}");
    s.shutdown().await;
}
