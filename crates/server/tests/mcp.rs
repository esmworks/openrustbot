//! `/mcp`: only a process key opens it, the key decides whose data a tool sees, and the JSON-RPC answers are
//! what the `claude` CLI expects (unknown methods say "method not found", notifications get 202).
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

async fn rpc(s: &Server, key: &str, body: Value) -> (u16, Value) {
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_process_key_opens_the_tools_for_its_own_bot_only() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let first = s.chat().await;
    let row = s.app.hub.chat(&first).await.unwrap().unwrap();
    s.send(&first, "n1", "Kestane kebap İzmir'de").await;
    // Another bot of the same person: its chats are not the first bot's to search.
    let other = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "script").await.unwrap();
    s.send(&other.chat.id, "n2", "kestane başka yerde").await;

    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: first.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    let (status, _) = rpc(&s, KEY, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    assert_eq!(status, 401, "the server's access key does not open /mcp");
    let (status, _) = rpc(&s, "nope", json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    assert_eq!(status, 401);

    let (status, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover" })).await;
    assert_eq!(status, 200);
    assert_eq!(r["error"]["code"], -32601);
    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["capabilities"]["tools"], json!({}));
    let (status, _) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    assert_eq!(status, 202);

    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" })).await;
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"search_chats"), "{names:?}");

    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "search_chats", "arguments": { "query": "KESTANE izmir" } } })).await;
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Kestane kebap"), "{text}");
    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "search_chats", "arguments": { "query": "kestane" } } })).await;
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("başka yerde"), "another bot's chat leaked: {text}");

    assert!(names.contains(&"find_setting"), "{names:?}");
    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": { "name": "find_setting", "arguments": { "query": "dark theme" } } })).await;
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Settings › Appearance › Theme"), "{text}");

    let (_, r) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "nope", "arguments": {} } })).await;
    assert_eq!(r["result"]["isError"], true);

    s.app.mcp_keys.revoke(&key);
    let (status, _) = rpc(&s, &key, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" })).await;
    assert_eq!(status, 401, "a revoked key opens nothing");
    s.shutdown().await;
}
