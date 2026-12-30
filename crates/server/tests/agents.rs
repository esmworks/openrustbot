//! Bots on the other coding agents (here `opencode`): made and moved to through the API, answered by a script that
//! speaks the Agent Client Protocol in place of the agent, and their models listed from its session options.
//! The server runs the script engine for `claude` bots; these engines do not depend on that choice.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MessageStatus;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const FAKE: &str = r#"#!/bin/sh
case "$1" in
  auth)
    case "$2" in
      export) printf '[]\n'; exit 0 ;;
      import) : > "$OPENCODE_DB"; exit 0 ;;
    esac ;;
  session)
    case "$2" in
      export) exit 1 ;;
      import) : > "$OPENCODE_DB"; exit 0 ;;
    esac ;;
esac
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
OPTIONS='[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"p/a","options":[{"value":"p/a","name":"P A"},{"value":"p/b","name":"P B"}]}]'
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}}}}' ;;
    *'"method":"session/new"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"s1","configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/set_config_option"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/prompt"'*)
      reply=merhaba
      # A prompt asking to echo is answered with what the agent was sent, past the bot's instructions: those end
      # with its private line, which a reply may not carry.
      case "$line" in *echo*) reply=$(printf '%s' "$line" | sed 's/.*"text":"\(.*\)"}\]}}$/\1/; s/.*<\/instructions>\\n\\n//') ;; esac
      # A prompt holding "with a step" runs one first.
      case "$line" in *'with a step'*)
        out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"c1","kind":"execute","title":"make test","status":"completed"}}}' ;; esac
      out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'"$reply"'"}}}}'
      out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn","usage":{"inputTokens":1000,"outputTokens":5,"cachedReadTokens":600}}}' ;;
  esac
done
"#;

/// An `opencode` script in `dir`, as the server's configuration of the agent.
fn fake(dir: &Path) -> engine::agents::AgentsConfig {
    fake_with(dir, FAKE)
}

fn fake_with(dir: &Path, script: &str) -> engine::agents::AgentsConfig {
    let bin = dir.join("opencode");
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = engine::agents::AgentsConfig::default();
    config.bins.insert("opencode".into(), bin);
    config
}

async fn agent_bot(s: &Server, model: Option<&str>) -> protocol::Created {
    let body = json!({ "name": "Kodcu", "engine": "opencode", "model": model }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn an_agent_bot_answers_through_acp_and_its_usage_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let s = Server::start_with(dir.path(), |c| c.agents = config).await;
    let created = agent_bot(&s, Some("p/b")).await;
    assert_eq!(created.bot.engine.as_deref(), Some("opencode"));
    let mut feed = s.connect(None).await;
    s.send(&created.chat.id, "n1", "selam").await;
    let said = loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == created.chat.id && m.turn.is_some() {
            assert_eq!(m.status, MessageStatus::Done, "{:?}", m.error);
            break text_of(&m);
        }
    };
    assert_eq!(said, "merhaba");
    // The chat's OpenCode runs on a database of its own, with the sign-in's credentials copied in.
    let target = dir.path().join("private").join(&created.chat.id).join("opencode");
    assert!(target.join("opencode.db").is_file() && target.join("ready").is_file(), "{}", target.display());
    let (status, body) = s.http("GET", "/api/usage?days=7", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::UsageReport = serde_json::from_str(&body).unwrap();
    assert_eq!((r.total.tokens.input, r.total.tokens.output, r.total.tokens.cache_read), (400, 5, 600), "{body}");
    assert_eq!((r.models[0].engine.as_str(), r.models[0].model.as_str()), ("opencode", "p/b"));

    // The bot moves to the agent and back like it moves between the other engines.
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Gezgin", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let other: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", other.bot.id), Some(&json!({ "engine": "opencode", "model": "" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().engine.as_deref(), Some("opencode"));
    // The new engine's session is told the chat, which the person goes on from.
    let handoff: i64 = sqlx::query_scalar("SELECT handoff FROM chats WHERE id = ?").bind(&other.chat.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(handoff, 1);
    let (status, _) = s.http("PATCH", &format!("/api/bots/{}", other.bot.id), Some(&json!({ "engine": "nope" }).to_string()), &[]).await;
    assert_eq!(status, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn the_agents_and_their_models_are_listed_with_what_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let s = Server::start_with(dir.path(), |c| c.agents = config).await;
    let (status, body) = s.http("GET", "/api/agents", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let list: Vec<protocol::AgentInfo> = serde_json::from_str(&body).unwrap();
    let installed: Vec<_> = list.iter().map(|a| (a.id.as_str(), a.installed)).collect();
    // Only the one given a path is installed; the others are looked up on the PATH of the test, where none is.
    assert!(installed.contains(&("opencode", true)), "{installed:?}");
    // The clients know the same agents by the protocol's list.
    let catalog: Vec<_> = engine::agents::AGENTS.iter().map(|a| (a.id, a.name)).collect();
    assert_eq!(catalog, protocol::AGENT_ENGINES);
    assert_eq!(list.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect::<Vec<_>>(), catalog);

    let (status, body) = s.http("GET", "/api/models/opencode", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let models: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert_eq!(models.error, None);
    let got: Vec<_> = models.models.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect();
    assert_eq!(got, [("", "Default"), ("p/a", "P A"), ("p/b", "P B")]);

    // The static lists are not shadowed by the agents' route, and an unknown agent is not found.
    let (status, _) = s.http("GET", "/api/models/claude", None, &[]).await;
    assert_eq!(status, 200);
    let (status, _) = s.http("GET", "/api/models/nope", None, &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn an_agent_that_is_not_installed_says_so_in_its_models_and_its_turns() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = engine::agents::AgentsConfig::default();
    config.bins.insert("gemini".into(), "/nonexistent/gemini".into());
    let s = Server::start_with(dir.path(), |c| c.agents = config).await;
    let (_, body) = s.http("GET", "/api/models/gemini", None, &[]).await;
    let list: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert!(list.models.is_empty() && list.error.as_deref().is_some_and(|e| e.contains("Gemini CLI is not installed")), "{body}");
    // A new bot is refused on it at once, rather than at its first message.
    let body = json!({ "name": "Ikizler", "engine": "gemini" }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("Gemini CLI is not installed"), "{body}");
    // A bot moved onto it, as one whose agent was taken away after, says so in its turns.
    let body = json!({ "name": "Ikizler", "engine": "claude" }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", created.bot.id), Some(&json!({ "engine": "gemini" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let mut feed = s.connect(None).await;
    s.send(&created.chat.id, "n1", "selam").await;
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == created.chat.id && m.turn.is_some() {
            assert_eq!(m.status, MessageStatus::Failed);
            assert!(m.error.unwrap().contains("Gemini CLI is not installed on the server"));
            break;
        }
    }
    s.shutdown().await;
}

#[tokio::test]
async fn an_agent_that_cannot_open_a_session_again_is_told_the_chat_by_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    // It can neither load nor resume a session, and the server closes an idle agent at once.
    let config = fake_with(scratch.path(), &FAKE.replace(r#""loadSession":true"#, r#""loadSession":false"#).replace(r#","sessionCapabilities":{"resume":{}}"#, ""));
    let s = Server::start_with(dir.path(), |c| {
        c.agents = config;
        c.idle_close = std::time::Duration::from_millis(200);
    })
    .await;
    let created = agent_bot(&s, None).await;
    let mut feed = s.connect(None).await;
    let mut answer = async |nonce: &str, text: &str| {
        s.send(&created.chat.id, nonce, text).await;
        loop {
            let (_, m) = feed.until_bot_message().await;
            if m.chat == created.chat.id && m.turn.is_some() {
                assert_eq!(m.status, MessageStatus::Done, "{:?}", m.error);
                return text_of(&m);
            }
        }
    };
    let first = answer("n1", "echo first with a step").await;
    assert!(first.ends_with("echo first with a step") && !first.contains("This chat continues"), "{first}");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let second = answer("n2", "echo second").await;
    assert!(second.contains("This chat continues in a new session") && second.contains("Person: echo first") && second.ends_with("echo second"), "{second}");
    // What the bot did is told along with what it said.
    assert!(second.contains("You: (Steps taken: bash: make test)"), "{second}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_waits_for_the_install_of_its_own_agent_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    // One that shows it was started.
    let config = fake_with(scratch.path(), &FAKE.replacen('\n', "\ntouch \"$(dirname \"$0\")/started\"\n", 1));
    let started = scratch.path().join("started");
    let s = Server::start_with(dir.path(), |c| c.agents = config).await;
    let waiting = agent_bot(&s, Some("p/b")).await.chat.id;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Ada" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let ready = serde_json::from_str::<protocol::Created>(&body).unwrap().chat.id;
    s.app.installing.send_replace(["opencode".to_owned()].into());
    let mut feed = s.connect(None).await;
    s.send(&waiting, "n1", "selam").await;
    s.send(&ready, "n2", "selam").await;
    let mut answered = async |chat: &str| {
        loop {
            let (_, m) = feed.until_bot_message().await;
            if m.turn.is_some() {
                assert_eq!(m.chat, chat);
                return;
            }
        }
    };
    answered(&ready).await;
    assert!(!started.exists(), "the agent being installed is not started");
    s.app.installing.send_replace(Default::default());
    answered(&waiting).await;
    assert!(started.exists());
    s.shutdown().await;
}
