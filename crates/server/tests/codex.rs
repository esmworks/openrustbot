//! Bots on the `codex` engine: made and moved to through the API, answered by `codex app-server` (a script that
//! speaks its protocol stands in for it), and their models listed from it. The server runs the script engine for
//! `claude` bots; the codex engine does not depend on that choice.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MessageStatus;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const FAKE: &str = r#"#!/bin/sh
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*) out '{"id":'$id',"result":{"userAgent":"fake"}}' ;;
    *'"method":"skills/list"'*) out '{"id":'$id',"result":{"data":[{"cwd":"x","skills":[]}]}}' ;;
    *'"method":"model/list"'*)
      out '{"id":'$id',"result":{"data":[{"id":"gpt-a","model":"gpt-a","displayName":"GPT A","isDefault":true,"supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"},{"reasoningEffort":"minimal"}]},{"id":"gpt-b","model":"gpt-b","displayName":"GPT B","isDefault":false,"supportedReasoningEfforts":[]},{"id":"gpt-a-mini","model":"gpt-a-mini","displayName":"GPT A mini","isDefault":false,"supportedReasoningEfforts":[{"reasoningEffort":"low"}]}]}}' ;;
    *'"method":"thread/start"'*'"ephemeral":true'*)
      # A question beside the chats: a light model, answered in JSON.
      case "$line" in *'"model":"gpt-a-mini"'*) aside=yes ;; esac
      out '{"id":'$id',"result":{"thread":{"id":"th-2"},"model":"gpt-a-mini"}}' ;;
    *'"method":"thread/start"'*) out '{"id":'$id',"result":{"thread":{"id":"th-1"},"model":"gpt-a"}}' ;;
    *'"method":"turn/start"'*'"effort":"low"'*)
      if [ "$aside" = yes ]; then
        out '{"id":'$id',"result":{"turn":{"id":"tu-2","status":"inProgress","items":[]}}}'
        out '{"method":"item/completed","params":{"threadId":"th-2","turnId":"tu-2","item":{"type":"agentMessage","id":"m2","text":"{\"operations\":[{\"op\":\"add\",\"kind\":\"next\",\"title\":\"Bankayı ara\",\"from\":1}]}"}}}'
        out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-2","turnId":"tu-2","tokenUsage":{"total":{"inputTokens":300,"cachedInputTokens":0,"cacheWriteInputTokens":0,"outputTokens":7,"reasoningOutputTokens":0,"totalTokens":307}}}}'
        out '{"method":"turn/completed","params":{"threadId":"th-2","turn":{"id":"tu-2","status":"completed","items":[]}}}'
      fi ;;
    *'"method":"turn/start"'*)
      out '{"id":'$id',"result":{"turn":{"id":"tu-1","status":"inProgress","items":[]}}}'
      out '{"method":"turn/started","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"inProgress","items":[]}}}'
      out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"tu-1","itemId":"m1","delta":"merhaba"}}'
      out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"tu-1","tokenUsage":{"total":{"inputTokens":1000,"cachedInputTokens":600,"cacheWriteInputTokens":0,"outputTokens":5,"reasoningOutputTokens":0,"totalTokens":1005}}}}'
      out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"completed","items":[]}}}' ;;
  esac
done
"#;

/// A `codex` script and a login for it, in `dir`.
fn fake(dir: &Path) -> engine::codex::CodexConfig {
    let bin = dir.join("codex");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let login: PathBuf = dir.join("login");
    std::fs::create_dir_all(&login).unwrap();
    std::fs::write(login.join("auth.json"), "{}").unwrap();
    engine::codex::CodexConfig { bin, login_home: Some(login), transcript: None, own_sandbox: true, hidden: vec![] }
}

async fn codex_bot(s: &Server, model: Option<&str>) -> protocol::Created {
    let body = json!({ "name": "Kodcu", "engine": "codex", "model": model }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn a_codex_bot_answers_through_the_app_server_and_its_usage_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let s = Server::start_with(dir.path(), |c| c.codex = config).await;
    let created = codex_bot(&s, Some("gpt-a")).await;
    assert_eq!(created.bot.engine.as_deref(), Some("codex"));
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
    // Cached input is kept apart from the input.
    let (status, body) = s.http("GET", "/api/usage?days=7", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::UsageReport = serde_json::from_str(&body).unwrap();
    assert_eq!(r.total.turns, 1);
    assert_eq!((r.total.tokens.input, r.total.tokens.output, r.total.tokens.cache_read), (400, 5, 600), "{body}");
    assert_eq!((r.models[0].engine.as_str(), r.models[0].model.as_str()), ("codex", "gpt-a"));

    // The bot moves to Codex and back like it moves between the other engines.
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Gezgin", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let other: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", other.bot.id), Some(&json!({ "engine": "codex", "model": "" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().engine.as_deref(), Some("codex"));
    s.shutdown().await;
}

/// A Codex thread that has grown past the model's context fails every turn: the turn runs again once in a new
/// thread told the recent conversation, as a Claude session does.
#[tokio::test]
async fn a_codex_thread_past_its_context_goes_on_in_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    // The first turn fails as Codex does when the thread is full; the ones after it answer.
    let full = scratch.path().join("was-full");
    let failing = format!(
        "*'\"method\":\"turn/start\"'*)\n      if [ ! -e '{0}' ]; then touch '{0}'; out '{{\"id\":'$id',\"result\":{{\"turn\":{{\"id\":\"tu-0\",\"status\":\"inProgress\",\"items\":[]}}}}}}'; out '{{\"method\":\"turn/completed\",\"params\":{{\"threadId\":\"th-1\",\"turn\":{{\"id\":\"tu-0\",\"status\":\"failed\",\"items\":[],\"error\":{{\"message\":\"Codex ran out of room in the context window of the model.\"}}}}}}}}'; continue; fi\n",
        full.display()
    );
    let script = FAKE.replacen("*'\"method\":\"turn/start\"'*)\n", &failing, 1);
    assert_ne!(script, FAKE);
    std::fs::write(&config.bin, script).unwrap();
    let s = Server::start_with(dir.path(), |c| c.codex = config).await;
    let created = codex_bot(&s, Some("gpt-a")).await;
    let mut feed = s.connect(None).await;
    s.send(&created.chat.id, "n1", "selam").await;
    let answer = loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == created.chat.id && m.turn.is_some() {
            break m;
        }
    };
    assert!(full.exists(), "the full thread was met");
    assert_eq!(answer.status, MessageStatus::Done, "{:?}", answer.error);
    assert_eq!(text_of(&answer), "merhaba");
    let notes: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system'")
        .bind(&created.chat.id)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(notes.len(), 1, "the chat says why: {notes:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn codex_models_are_listed_from_the_app_server_with_the_efforts_this_app_knows() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let s = Server::start_with(dir.path(), |c| c.codex = config).await;
    let (status, body) = s.http("GET", "/api/models/codex", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let list: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert_eq!(list.error, None);
    let got: Vec<_> = list.models.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.efforts.clone())).collect();
    assert_eq!(
        got,
        [
            // The bot without a model of its own takes the default's efforts.
            ("", "Default", Some(vec!["low".to_owned(), "high".to_owned()])),
            ("gpt-a", "GPT A", Some(vec!["low".to_owned(), "high".to_owned()])),
            ("gpt-b", "GPT B", Some(vec![])),
            ("gpt-a-mini", "GPT A mini", Some(vec!["low".to_owned()])),
        ]
    );
    s.shutdown().await;
}

#[tokio::test]
async fn without_codex_or_its_login_the_models_and_the_turns_say_why() {
    let dir = tempfile::tempdir().unwrap();
    // The test server's `codex` does not exist, and the folder the login should be in is empty.
    let nobody = tempfile::tempdir().unwrap();
    let login = nobody.path().to_owned();
    let s = Server::start_with(dir.path(), |c| c.codex.login_home = Some(login)).await;
    let (_, body) = s.http("GET", "/api/models/codex", None, &[]).await;
    let list: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert!(list.models.is_empty() && list.error.as_deref().is_some_and(|e| e.contains("Codex")), "{body}");
    let created = codex_bot(&s, None).await;
    let mut feed = s.connect(None).await;
    s.send(&created.chat.id, "n1", "selam").await;
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == created.chat.id && m.turn.is_some() {
            assert_eq!(m.status, MessageStatus::Failed);
            let why = m.error.unwrap();
            assert!(why.contains("not signed in"), "{why}");
            break;
        }
    }
    s.shutdown().await;
}

/// A thread that fills most of the model's window would be summed up by Codex in the middle of one of the next turns,
/// while the person waits; it is done while the chat rests instead.
#[tokio::test]
async fn a_codex_thread_nearly_full_is_summed_up_while_its_chat_rests() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let summed = scratch.path().join("summed");
    let compact = format!(
        "case \"$line\" in\n    *'\"method\":\"thread/compact/start\"'*)\n      echo x >> '{}'\n      out '{{\"id\":'$id',\"result\":{{}}}}'\n      out '{{\"method\":\"turn/started\",\"params\":{{\"threadId\":\"th-1\",\"turn\":{{\"id\":\"tu-c\",\"status\":\"inProgress\",\"items\":[]}}}}}}'\n      out '{{\"method\":\"item/completed\",\"params\":{{\"threadId\":\"th-1\",\"turnId\":\"tu-c\",\"item\":{{\"type\":\"contextCompaction\",\"id\":\"k\"}}}}}}'\n      out '{{\"method\":\"thread/tokenUsage/updated\",\"params\":{{\"threadId\":\"th-1\",\"turnId\":\"tu-c\",\"tokenUsage\":{{\"total\":{{\"inputTokens\":3000,\"cachedInputTokens\":600,\"outputTokens\":95}},\"last\":{{\"totalTokens\":4000}},\"modelContextWindow\":258400}}}}}}'\n      out '{{\"method\":\"turn/completed\",\"params\":{{\"threadId\":\"th-1\",\"turn\":{{\"id\":\"tu-c\",\"status\":\"completed\",\"items\":[]}}}}}}' ;;\n",
        summed.display()
    );
    let full = r#""totalTokens":1005},"last":{"totalTokens":200000},"modelContextWindow":258400}}}'"#;
    let script = FAKE.replacen("case \"$line\" in\n", &compact, 1).replacen(r#""totalTokens":1005}}}}'"#, full, 1);
    assert!(script.contains("200000") && script.contains("compact"));
    std::fs::write(&config.bin, script).unwrap();
    let s = Server::start_with(dir.path(), |c| c.codex = config).await;
    s.app.runners.summary_after_secs.store(1, std::sync::atomic::Ordering::Relaxed);
    let created = codex_bot(&s, Some("gpt-a")).await;
    s.send(&created.chat.id, "n1", "selam").await;
    let used = || async {
        sqlx::query_scalar::<_, i64>("SELECT output_tokens FROM turn_usage WHERE turn LIKE 'summary-%'").fetch_all(&s.app.hub.read).await.unwrap()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while used().await.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the thread is summed up");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(used().await, [90], "only what the summing up wrote");
    // It holds little now, so it is left alone.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert_eq!(std::fs::read_to_string(&summed).unwrap().lines().count(), 1);
    s.shutdown().await;
}

/// The looks at what a chat leaves to do reach a Codex bot's chats too: asked of its light model, counted as its own.
#[tokio::test]
async fn a_codex_bots_chat_is_looked_over_with_its_light_model() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let config = fake(scratch.path());
    let s = Server::start_with(dir.path(), |c| c.codex = config).await;
    let created = codex_bot(&s, Some("gpt-a")).await;
    let mut feed = s.connect(None).await;
    s.send(&created.chat.id, "n1", "Yarın bankayı aramam lazım").await;
    feed.until_bot_message().await;
    let mut due = None;
    for _ in 0..200 {
        due = sqlx::query_scalar::<_, Option<i64>>("SELECT due_at FROM loose_end_scans WHERE chat = ?").bind(&created.chat.id).fetch_optional(&s.app.hub.read).await.unwrap().flatten();
        if due.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(server::loose_ends::scan(&s.app, &created.chat.id, due.expect("the chat was marked")).await.unwrap(), 1);
    let (_, body) = s.http("GET", "/api/today", None, &[]).await;
    assert_eq!(serde_json::from_str::<protocol::Today>(&body).unwrap().loose_ends[0].title, "Bankayı ara", "{body}");
    let (_, body) = s.http("GET", "/api/usage?days=7", None, &[]).await;
    let usage: protocol::UsageReport = serde_json::from_str(&body).unwrap();
    assert!(usage.models.iter().any(|m| m.model == "gpt-a-mini" && m.engine == "codex"), "{body}");
    s.shutdown().await;
}
