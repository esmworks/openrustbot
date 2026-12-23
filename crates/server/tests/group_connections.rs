//! What the agent of a group chat's bot is started with once the owner opened a connection to the chat: the
//! connection's tools and words that say so, on an engine told its instructions at every start and on one told them
//! only when its session begins. The calls themselves are in `connections.rs`.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use sqlx::Connection;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A Claude CLI that answers with whether it was given the connection and what its instructions say of accounts.
const CLAUDE: &str = r#"#!/bin/sh
given=no; told=nothing; prev=
for a in "$@"; do
  case "$prev" in
    --mcp-config) grep -q '/mcp/c/sheets' "$a" && given=yes ;;
    --append-system-prompt-file)
      grep -q 'no accounts here either' "$a" && told=none
      grep -q 'opened these connected accounts' "$a" && told=opened ;;
  esac
  prev=$a
done
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"given='$given' told='$told'"}]}}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"given='$given' told='$told'","num_turns":1}'
done
"#;

/// The same of an agent that keeps its session: what it is told comes with the prompt.
const OPENCODE: &str = r#"#!/bin/sh
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
given=no; session=new
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in *'"method":"session/new"'*|*'"method":"session/resume"'*) case "$line" in *'/mcp/c/sheets'*) given=yes ;; esac ;; esac
  case "$line" in
    *'"method":"initialize"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}}}}' ;;
    *'"method":"session/new"'*) out '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"s1"}}' ;;
    *'"method":"session/resume"'*) session=resumed; out '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
    *'"method":"session/prompt"'*)
      told=nothing
      case "$line" in *'no accounts here either'*) told=none ;; esac
      case "$line" in *'opened these connected accounts'*) told=opened ;; esac
      out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"given='$given' told='$told' '$session'"}}}}'
      out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn"}}' ;;
  esac
done
"#;

fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
    let bin = dir.join(name);
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// The bot's answers in a group chat with Ada: with nothing open, with a connection opened, and with it closed again.
async fn answers(s: &Server, data: &Path, bot: &str) -> Vec<String> {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    s.app.hub.set_shares(bot, &[("p-ada".into(), protocol::ShareLevel::Talk)]).await.unwrap();
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", data.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query(
        "INSERT INTO connections (id, owner, slug, name, url, auth, status, all_bots, created_at, updated_at)
         VALUES ('c-sheets', ?, 'sheets', 'Sheets', 'http://127.0.0.1:9/mcp', 'none', 'connected', 1, 0, 0)",
    )
    .bind(&owner)
    .execute(&mut db)
    .await
    .unwrap();
    let new = json!({ "title": "Fiyat", "bots": [bot], "people": ["p-ada"] }).to_string();
    let (status, text) = s.http("POST", "/api/group-chats", Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let group = serde_json::from_str::<protocol::Chat>(&text).unwrap().id;
    let mut feed = s.connect(None).await;
    let mut out = vec![];
    for (nonce, open) in [("n1", json!([])), ("n2", json!(["c-sheets"])), ("n3", json!([]))] {
        let (status, text) = s.http("PUT", &format!("/api/chats/{group}/connections"), Some(&json!({ "connections": open }).to_string()), &[]).await;
        assert_eq!(status, 200, "{text}");
        s.send(&group, nonce, "what is in the table?").await;
        out.push(loop {
            let (_, m) = feed.until_bot_message().await;
            if m.chat == group {
                break text_of(&m);
            }
        });
    }
    out
}

#[tokio::test]
async fn an_agent_is_given_the_connection_opened_to_its_group_chat() {
    let (dir, scratch) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bin = program(scratch.path(), "claude", CLAUDE);
    let s = Server::start_with(dir.path(), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let bot = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().bot.id;
    assert_eq!(answers(&s, dir.path(), &bot).await, ["given=no told=none", "given=yes told=opened", "given=no told=none"]);
    s.shutdown().await;
}

#[tokio::test]
async fn an_agent_that_goes_on_with_its_session_is_told_a_connection_was_opened() {
    let (dir, scratch) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut agents = engine::agents::AgentsConfig::default();
    agents.bins.insert("opencode".into(), program(scratch.path(), "opencode", OPENCODE));
    let s = Server::start_with(dir.path(), |c| c.agents = agents).await;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Kodcu", "engine": "opencode" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let bot = serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id;
    assert_eq!(answers(&s, dir.path(), &bot).await, ["given=no told=none new", "given=yes told=opened resumed", "given=no told=none resumed"]);
    s.shutdown().await;
}
