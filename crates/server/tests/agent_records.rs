//! What the agents keep of a chat in their own folders goes when the person deletes the chat, and what they keep of the
//! person's other chats and own sessions stays.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// An agent that says it can delete sessions, and writes down what it is sent.
const AGENT: &str = r#"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  id=$(printf '%s' "$line" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"delete":{}}}}}' ;;
    *) printf '%s\n' '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
  esac
done
"#;

fn write(path: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn log(bin: &Path) -> String {
    std::fs::read_to_string(bin.with_file_name("opencode.log")).unwrap_or_default()
}

#[tokio::test]
async fn a_deleted_chats_sessions_go_from_the_agents_own_folders() {
    let (dir, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bin = write(home.path().join("opencode"), AGENT);
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let claude = home.path().join("claude");
    let (config_dir, agent) = (claude.clone(), bin.clone());
    let s = Server::start_with(dir.path(), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin: "/nonexistent/claude".into(), model: None, config_dir: Some(config_dir), scrub_env: false, transcript: None, sandbox: None });
        c.agents.bins.insert("opencode".into(), agent);
    })
    .await;
    let main = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    let (status, body) = s.http("POST", &format!("/api/bots/{}/chats", main.bot.id), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    let gone = s.app.hub.chat(&serde_json::from_str::<protocol::Chat>(&body).unwrap().id).await.unwrap().unwrap();
    assert_ne!(main.session_id, gone.session_id);

    let records = claude.join("projects/-a-folder");
    let deleted = write(records.join(format!("{}.jsonl", gone.session_id)), "every word");
    let kept = [write(records.join(format!("{}.jsonl", main.session_id)), "another chat"), write(records.join("memory/MEMORY.md"), "notes")];
    write(dir.path().join("private").join(&gone.id).join("acp-opencode-session"), &format!("{} ses_gone \n", gone.session_id));
    write(dir.path().join("private").join(&main.id).join("acp-opencode-session"), &format!("{} ses_kept \n", main.session_id));

    let (status, body) = s.http("DELETE", &format!("/api/bots/{}/chats", main.bot.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!deleted.exists() && kept.iter().all(|k| k.exists()));
    // The agent is started for it after the answer, in a folder that goes again.
    let left = || std::fs::read_dir(dir.path().join("private")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("forget-"));
    for _ in 0..500 {
        if log(&bin).contains("session/delete") && !left() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let log = log(&bin);
    assert!(log.contains(&json!({ "sessionId": "ses_gone" }).to_string()) && !log.contains("ses_kept"), "{log}");
    assert!(!left());
    s.shutdown().await;
}
