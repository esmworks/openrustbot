//! A codezal bot's `advisor` tool: offered only where it can work, answers once per question under the script engine,
//! stops after three questions in a turn, and the server settings that switch it and the Claude advisor on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

async fn settings(s: &Server, body: Value) -> (u16, String) {
    s.http("PATCH", "/api/settings", Some(&body.to_string()), &[]).await
}

async fn rpc(s: &Server, key: &str, body: Value) -> Value {
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn tool_names(s: &Server, key: &str) -> Vec<String> {
    let r = rpc(s, key, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
}

async fn ask(s: &Server, key: &str, question: &str) -> String {
    let r = rpc(s, key, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "advisor", "arguments": { "question": question } } })).await;
    assert_ne!(r["result"]["isError"], true, "the advisor never fails the turn: {r}");
    r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

/// A codezal bot on `model` with its chat, and the key its tools are reached with.
async fn codezal_bot(s: &Server, model: &str) -> (String, String) {
    let body = json!({ "name": "Hesap", "engine": "codezal", "model": model }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let created: protocol::Created = serde_json::from_str(&body).unwrap();
    let row = s.app.hub.chat(&created.chat.id).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (key, row.id)
}

async fn give_key(s: &Server, provider: &str) {
    let owner = s.app.owner.id.clone();
    let sealed = s.app.secrets.seal("a-key", &server::secrets::provider_bound(&owner, provider));
    s.app.hub.put_provider_key(&owner, provider, &sealed, None).await.unwrap();
}

#[tokio::test]
async fn the_settings_take_only_models_that_can_be_asked() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    for bad in [json!({ "claudeAdvisorModel": "haiku" }), json!({ "claudeAdvisorModel": "openai/gpt-5" }), json!({ "codezalAdvisorModel": "opus" }), json!({ "codezalAdvisorModel": "nowhere/m" })] {
        assert_eq!(settings(&s, bad.clone()).await.0, 400, "{bad}");
    }
    let (status, body) = settings(&s, json!({ "claudeAdvisorModel": " opus ", "codezalAdvisorModel": "openai/gpt-5" })).await;
    assert_eq!(status, 200, "{body}");
    let got: protocol::ServerSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((got.claude_advisor_model.as_str(), got.codezal_advisor_model.as_str()), ("opus", "openai/gpt-5"));
    // A bad value beside a good one changes nothing; an empty one removes.
    assert_eq!(settings(&s, json!({ "claudeAdvisorModel": "sonnet", "codezalAdvisorModel": "opus" })).await.0, 400);
    let (_, body) = settings(&s, json!({ "codezalAdvisorModel": "" })).await;
    let got: protocol::ServerSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((got.claude_advisor_model.as_str(), got.codezal_advisor_model.as_str()), ("opus", ""));
    s.shutdown().await;
}

#[tokio::test]
async fn the_tool_is_offered_only_to_a_codezal_bot_with_another_model_and_a_key_for_the_advisor() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    give_key(&s, "deepseek").await;
    let (key, chat) = codezal_bot(&s, "deepseek/deepseek-flash").await;
    let offered = |names: &[String]| names.iter().any(|n| n == "advisor");

    assert!(!offered(&tool_names(&s, &key).await), "no advisor is set");
    assert_eq!(settings(&s, json!({ "codezalAdvisorModel": "openai/gpt-5" })).await.0, 200);
    assert!(!offered(&tool_names(&s, &key).await), "the owner has no key for the advisor's provider");
    give_key(&s, "openai").await;
    assert!(offered(&tool_names(&s, &key).await));

    // A guest's chat with the same bot has none, as a Claude bot's has none there.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let guest = s.app.hub.create_chat(&row.owner, &row.bot.id, "Slack: Ada").await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO guest_chats (chat, name) VALUES (?, 'Ada')").bind(&guest.id).execute(&mut conn).await.unwrap();
    let guest_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: guest.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    assert!(!offered(&tool_names(&s, &guest_key).await), "a guest's chat");
    let refused = ask(&s, &guest_key, "Which index?").await;
    assert!(refused.contains("unavailable") && refused.contains("guest"), "{refused}");

    assert_eq!(settings(&s, json!({ "codezalAdvisorModel": "deepseek/deepseek-flash" })).await.0, 200);
    assert!(!offered(&tool_names(&s, &key).await), "the bot already runs on the advisor's model");

    // A Claude bot has its advisor in the CLI, not as a tool.
    assert_eq!(settings(&s, json!({ "codezalAdvisorModel": "openai/gpt-5" })).await.0, 200);
    let claude = s.chat().await;
    let row = s.app.hub.chat(&claude).await.unwrap().unwrap();
    let claude_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: claude, bot: row.bot.id.clone(), person: row.owner.clone() });
    assert!(!offered(&tool_names(&s, &claude_key).await));
    s.shutdown().await;
}

#[tokio::test]
async fn the_advisor_answers_records_nothing_outside_a_turn_and_stops_after_three_questions() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    give_key(&s, "deepseek").await;
    give_key(&s, "openai").await;
    assert_eq!(settings(&s, json!({ "codezalAdvisorModel": "openai/gpt-5" })).await.0, 200);
    let (key, _) = codezal_bot(&s, "deepseek/deepseek-flash").await;

    assert_eq!(ask(&s, &key, "Which index?").await, "Advice on: Which index?");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turn_usage").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(rows, 0, "there is no turn to put the cost on");
    assert!(ask(&s, &key, "").await.contains("unavailable"));
    assert!(ask(&s, &key, &"q".repeat(4001)).await.contains("longer than 4000"));
    assert!(ask(&s, &key, "second").await.starts_with("Advice on"));
    assert!(ask(&s, &key, "third").await.starts_with("Advice on"));
    let fourth = ask(&s, &key, "fourth").await;
    assert!(fourth.contains("unavailable") && fourth.contains("3 times"), "{fourth}");
    s.shutdown().await;
}
