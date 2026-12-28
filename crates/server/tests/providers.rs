//! Provider keys: sealed at rest, never sent back, checked when given, and what a codezal bot says when its key or
//! model is missing.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MessageStatus;
use serde_json::json;
use sqlx::Row;

async fn providers(s: &Server) -> Vec<protocol::Provider> {
    let (status, body) = s.http("GET", "/api/providers", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn put(s: &Server, provider: &str, body: serde_json::Value) -> (u16, String) {
    s.http("PUT", &format!("/api/providers/{provider}"), Some(&body.to_string()), &[]).await
}

async fn codezal_bot(s: &Server, model: &str) -> (u16, String) {
    let body = json!({ "name": "Hesap", "engine": "codezal", "model": model }).to_string();
    s.http("POST", "/api/bots", Some(&body), &[]).await
}

async fn failed_answer(s: &Server, feed: &mut Feed, chat: &str, nonce: &str) -> String {
    s.send(chat, nonce, "merhaba").await;
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == chat && m.turn.is_some() {
            assert_eq!(m.status, MessageStatus::Failed);
            return m.error.unwrap();
        }
    }
}

#[tokio::test]
async fn keys_are_sealed_never_sent_back_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let list = providers(&s).await;
    assert!(list.iter().any(|p| p.id == "openrouter") && list.iter().all(|p| !p.set));

    let secret = "sk-or-v1-very-secret";
    let (status, body) = put(&s, "openrouter", json!({ "key": secret })).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains(secret));
    let (_, listed) = s.http("GET", "/api/providers", None, &[]).await;
    assert!(!listed.contains(secret));
    assert!(providers(&s).await.iter().any(|p| p.id == "openrouter" && p.set));
    let sealed: Vec<u8> = sqlx::query("SELECT sealed FROM provider_keys").fetch_one(&s.app.hub.read).await.unwrap().get(0);
    assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_bytes()), "the key is sealed in the database");

    for (provider, body, want) in [
        ("nope", json!({ "key": "k" }), 404),
        ("openrouter", json!({}), 400),
        ("openrouter", json!({ "key": "two words" }), 400),
        ("openrouter", json!({ "key": "sk\u{2013}or" }), 400),
        ("openai", json!({ "key": "k", "baseUrl": "https://example.com/v1" }), 400),
        ("custom", json!({ "key": "k" }), 400),
        ("custom", json!({ "baseUrl": "file:///etc/passwd" }), 400),
    ] {
        let (status, body) = put(&s, provider, body).await;
        assert_eq!(status, want, "{provider}: {body}");
    }
    // An endpoint of the person's own may need no key.
    let (status, body) = put(&s, "custom", json!({ "baseUrl": "http://127.0.0.1:11434/v1" })).await;
    assert_eq!(status, 200, "{body}");
    let custom = providers(&s).await.into_iter().find(|p| p.id == "custom").unwrap();
    assert!(custom.set);
    assert_eq!(custom.base_url.as_deref(), Some("http://127.0.0.1:11434/v1"));

    let (status, _) = s.http("DELETE", "/api/providers/openrouter", None, &[]).await;
    assert_eq!(status, 200);
    assert!(providers(&s).await.iter().any(|p| p.id == "openrouter" && !p.set));
    s.shutdown().await;

    // A key sealed under another secret key (a restore without it) reads as not set; nothing breaks.
    put_raw_key(dir.path()).await;
    let s = Server::start(dir.path()).await;
    assert!(providers(&s).await.iter().any(|p| p.id == "xai" && !p.set));
    s.shutdown().await;
}

/// Writes an xAI key sealed under a key other than the server's.
async fn put_raw_key(dir: &std::path::Path) {
    let other = tempfile::tempdir().unwrap();
    let sealer = server::secrets::Sealer::load(other.path(), None).unwrap();
    let s = Server::start(dir).await;
    let owner = s.app.owner.id.clone();
    let sealed = sealer.seal("xai-key", &server::secrets::provider_bound(&owner, "xai"));
    s.app.hub.put_provider_key(&owner, "xai", &sealed, None).await.unwrap();
    s.shutdown().await;
}

#[tokio::test]
async fn a_codezal_bot_says_what_it_needs() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = codezal_bot(&s, "haiku").await;
    assert_eq!(status, 400, "a codezal model names its provider: {body}");
    let (status, body) = codezal_bot(&s, "deepseek/deepseek-flash").await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, _) = s
        .http("PATCH", &format!("/api/bots/{}", created.bot.id), Some(&json!({ "model": "gpt-4o" }).to_string()), &[])
        .await;
    assert_eq!(status, 400);

    let mut feed = s.connect(None).await;
    let why = failed_answer(&s, &mut feed, &created.chat.id, "n1").await;
    assert!(why.contains("Add an API key for DeepSeek"), "{why}");

    // With a key the bot starts codezal; this server has none installed, and says so.
    let (status, _) = put(&s, "deepseek", json!({ "key": "ds-key" })).await;
    assert_eq!(status, 200);
    let why = failed_answer(&s, &mut feed, &created.chat.id, "n2").await;
    assert!(why.contains("/nonexistent/codezal is not there"), "{why}");
    assert!(!why.contains("ds-key"));
    s.shutdown().await;
}

#[tokio::test]
async fn opencode_go_is_offered_by_key_only_to_who_has_one_or_a_bot_that_asks_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    assert!(!providers(&s).await.iter().any(|p| p.id == "opencode-go"), "it is an OpenCode account's");
    let (status, body) = codezal_bot(&s, "opencode-go/kimi-k3.1-pro").await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let mut feed = s.connect(None).await;
    let why = failed_answer(&s, &mut feed, &created.chat.id, "n1").await;
    assert!(why.contains("Add an API key for OpenCode Go"), "{why}");
    assert!(providers(&s).await.iter().any(|p| p.id == "opencode-go" && !p.set), "what the bot asks for can be given");
    let (status, body) = put(&s, "opencode-go", serde_json::json!({ "key": "go-key" })).await;
    assert_eq!(status, 200, "{body}");
    assert!(providers(&s).await.iter().any(|p| p.id == "opencode-go" && p.set));
    s.shutdown().await;
}

/// A provider's `/models` faked on the loopback: the key it was asked with, and the list it answers.
async fn models_endpoint() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut conn, _)) = listener.accept().await {
            let mut buf = vec![0; 8192];
            let n = conn.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = head.lines().next().unwrap_or("").to_owned();
            let auth = head.lines().find_map(|l| l.strip_prefix("authorization: ").or(l.strip_prefix("Authorization: "))).unwrap_or("").to_owned();
            seen.lock().unwrap().push(format!("{line} | {auth}"));
            let (status, body) = if line.starts_with("GET /v1/") { ("200 OK", r#"{"data":[{"id":"qwen3"},{"id":"llama3.2","name":"Llama 3.2"}]}"#) } else { ("404 Not Found", "{}") };
            let reply = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = conn.write_all(reply.as_bytes()).await;
        }
    });
    (base, asked)
}

#[tokio::test]
async fn a_providers_models_are_listed_with_the_persons_key() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = s.http("GET", "/api/providers/openrouter/models", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let list: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert!(list.models.is_empty() && list.error.as_deref().is_some_and(|e| e.contains("OpenRouter")), "{body}");
    assert_eq!(s.http("GET", "/api/providers/nope/models", None, &[]).await.0, 404);

    let (base, asked) = models_endpoint().await;
    assert_eq!(put(&s, "custom", json!({ "key": "own-key", "baseUrl": base })).await.0, 200);
    let (_, body) = s.http("GET", "/api/providers/custom/models", None, &[]).await;
    let list: protocol::ModelList = serde_json::from_str(&body).unwrap();
    assert_eq!(list.error, None, "{body}");
    assert_eq!(list.models.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect::<Vec<_>>(), [("llama3.2", "Llama 3.2"), ("qwen3", "qwen3")]);
    // Kept: asked once; a new key asks again.
    s.http("GET", "/api/providers/custom/models", None, &[]).await;
    assert_eq!(asked.lock().unwrap().clone(), ["GET /v1/models HTTP/1.1 | Bearer own-key"]);
    assert_eq!(put(&s, "custom", json!({ "key": "new-key", "baseUrl": base })).await.0, 200);
    s.http("GET", "/api/providers/custom/models", None, &[]).await;
    assert_eq!(asked.lock().unwrap().len(), 2);
    // A server that runs no Claude lists no Claude models.
    let (status, body) = s.http("GET", "/api/models/claude", None, &[]).await;
    assert_eq!((status, body.as_str()), (200, r#"{"models":[],"error":null}"#));
    s.shutdown().await;
}

/// An own endpoint's address without its `/v1` would be saved and then answer nothing.
#[tokio::test]
async fn an_own_endpoints_address_is_kept_where_it_lists_its_models() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (base, asked) = models_endpoint().await;
    let bare = base.trim_end_matches("/v1");
    let kept = async |given: &str| {
        let (status, body) = put(&s, "custom", json!({ "key": "own-key", "baseUrl": given })).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::Provider>(&body).unwrap().base_url.unwrap()
    };
    assert_eq!(kept(&format!("{bare}/")).await, base);
    assert_eq!(asked.lock().unwrap().clone(), ["GET /models HTTP/1.1 | Bearer own-key", "GET /v1/models HTTP/1.1 | Bearer own-key"]);
    assert_eq!(providers(&s).await.iter().find(|p| p.id == "custom").unwrap().base_url.as_deref(), Some(base.as_str()));
    // One with a path is the person's own choice, and one that does not answer is kept as given.
    assert_eq!(kept(&format!("{bare}/other")).await, format!("{bare}/other"));
    assert_eq!(kept("http://127.0.0.1:9").await, "http://127.0.0.1:9");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_moves_to_the_other_engine_with_a_model_and_starts_new_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Yazar", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let bot = format!("/api/bots/{}", created.bot.id);
    let session = |s: &Server| {
        let app = s.app.clone();
        let chat = created.chat.id.clone();
        async move { app.hub.chat(&chat).await.unwrap().unwrap().session_id }
    };
    let before = session(&s).await;
    s.app.hub.mark_session_started(&created.chat.id, &before).await.unwrap();
    assert!(s.app.hub.chat(&created.chat.id).await.unwrap().unwrap().session_started);

    for (change, want) in [
        (json!({ "engine": "codezal" }), 400),
        (json!({ "engine": "codezal", "model": "haiku" }), 400),
        (json!({ "engine": "nope", "model": "x" }), 400),
    ] {
        assert_eq!(s.http("PATCH", &bot, Some(&change.to_string()), &[]).await.0, want, "{change}");
    }
    assert_eq!(session(&s).await, before, "a refused change leaves the session");

    let (status, body) = s.http("PATCH", &bot, Some(&json!({ "engine": "codezal", "model": "deepseek/deepseek-flash" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let moved: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((moved.engine.as_deref(), moved.model.as_deref()), (Some("codezal"), Some("deepseek/deepseek-flash")));
    let after = session(&s).await;
    assert_ne!(after, before, "a new session for the new engine");
    assert!(!s.app.hub.chat(&created.chat.id).await.unwrap().unwrap().session_started);

    // Another model on the same engine keeps the session.
    let (status, _) = s.http("PATCH", &bot, Some(&json!({ "engine": "codezal", "model": "deepseek/deepseek-pro" }).to_string()), &[]).await;
    assert_eq!(status, 200);
    assert_eq!(session(&s).await, after);
    // Back on Claude with its default model: the provider's id must not stay behind, as Claude cannot run it.
    let (status, body) = s.http("PATCH", &bot, Some(&json!({ "engine": "claude", "model": "" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((back.engine.as_deref(), back.model.as_deref()), (Some("claude"), None));
    assert_ne!(session(&s).await, after);

    // The effort is one of the known levels, kept with the bot, and cleared by an empty one.
    assert_eq!(s.http("PATCH", &bot, Some(&json!({ "effort": "huge" }).to_string()), &[]).await.0, 400);
    for (effort, want) in [("high", Some("high")), ("", None)] {
        let (status, body) = s.http("PATCH", &bot, Some(&json!({ "effort": effort }).to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().effort.as_deref(), want);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_moved_to_the_other_engine_leaves_the_routine_models_it_cannot_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Kâhya", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let bot = created.bot.id;
    let routine = json!({
        "name": "Ödeme kontrolü", "prompt": "Ödemelere bak", "schedule": { "type": "daily", "time": "09:10" }, "timezone": "UTC",
        "settings": { "model": "haiku" },
        "steps": [{ "id": "a", "kind": "agent", "prompt": "x", "model": "sonnet" }, { "id": "b", "kind": "notify", "text": "Bitti" }]
    });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&routine.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let id = serde_json::from_str::<protocol::Routine>(&body).unwrap().id;
    let models = |s: &Server| {
        let app = s.app.clone();
        let id = id.clone();
        async move {
            let r = app.hub.read.clone();
            let (settings, steps): (String, String) = sqlx::query_as("SELECT settings, steps FROM routines WHERE id = ?").bind(&id).fetch_one(&r).await.unwrap();
            let settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
            let steps: serde_json::Value = serde_json::from_str(&steps).unwrap();
            (settings["model"].clone(), steps[0]["model"].clone(), settings["missed"].clone())
        }
    };
    let (_, _, missed) = models(&s).await;

    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "engine": "codezal", "model": "anthropic/claude-opus-4-1" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(models(&s).await, (serde_json::Value::Null, serde_json::Value::Null, missed), "Claude's own names are left, the rest stays");
    s.shutdown().await;
}
