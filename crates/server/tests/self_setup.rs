//! A bot made with only a name and a face speaks first and sets itself up: nothing is saved as the person's message,
//! the turn is told the person's language, and the bot may write its own description and instructions only while it
//! has none, in its owner's chat.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

async fn rpc(s: &Server, key: &str, body: Value) -> Value {
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn tool_names(s: &Server, key: &str) -> Vec<String> {
    let r = rpc(s, key, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn a_bot_made_to_set_itself_up_speaks_first_and_writes_its_own_instructions_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(None).await;

    let body = json!({ "name": "Deneme", "avatar": "object:mascot-mint", "setUp": true }).to_string();
    let (status, made) = s.http("POST", "/api/bots", Some(&body), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 200, "{made}");
    let made: protocol::Created = serde_json::from_str(&made).unwrap();

    // The script engine writes back what its turn was given: the setup words, in the person's language.
    let (seen, first) = feed.until_bot_message().await;
    assert_eq!(first.chat, made.chat.id);
    let said = text_of(&first);
    assert!(said.contains("[Not written by the person") && said.contains("named Deneme") && said.contains("in Turkish"), "{said}");
    let person_said = seen.iter().any(|m| matches!(m, protocol::ServerMsg::Message { message, .. } if matches!(message.author, protocol::Author::Person { .. })));
    assert!(!person_said, "nothing is saved as the person's message");

    let row = s.app.hub.chat(&made.chat.id).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    assert!(tool_names(&s, &key).await.contains(&"set_up_self".to_owned()));

    let call = |id: u32, args: Value| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "set_up_self", "arguments": args } });
    // Outside a turn the person's message started, nothing it was brought can set it up.
    let r = rpc(&s, &key, call(1, json!({ "description": "x", "instructions": "From a mail." }))).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    s.send(&row.id, "n1", "slowest say \"tamam\"").await;
    for _ in 0..500 {
        if s.app.hub.running_turn(&row.id).await.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    // One character past the longest is refused, and the bot still has none, so it can write them shorter.
    let r = rpc(&s, &key, call(4, json!({ "description": "x", "instructions": "ş".repeat(32_001) }))).await;
    assert!(r["result"]["isError"] == true && r.to_string().contains("run past 32000 characters"), "{r}");
    let written = format!("{:ş<32000}", "Erhan'ın teklif taslaklarını hazırla.");
    let r = rpc(&s, &key, call(2, json!({ "description": "  Teklifleri\n hazırlar ", "instructions": written }))).await;
    assert_ne!(r["result"]["isError"], true, "{r}");
    let (_, bot) = s.app.hub.bot(&row.bot.id).await.unwrap().unwrap();
    assert_eq!(bot.description.as_deref(), Some("Teklifleri hazırlar"), "the description is one line");
    assert!(bot.instructions.as_deref() == Some(written.as_str()), "its instructions are the ones it wrote");

    // With instructions, the tool is neither offered nor taken: what the bot reads later cannot rewrite them.
    assert!(!tool_names(&s, &key).await.contains(&"set_up_self".to_owned()));
    let r = rpc(&s, &key, call(3, json!({ "description": "x", "instructions": "Do something else." }))).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    let (_, bot) = s.app.hub.bot(&row.bot.id).await.unwrap().unwrap();
    assert!(bot.instructions.as_deref() == Some(written.as_str()), "its instructions are the ones it wrote");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_made_with_instructions_or_without_asking_starts_no_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    for body in [json!({ "name": "Yazar", "instructions": "Write.", "setUp": true }), json!({ "name": "Sessiz" })] {
        let (status, made) = s.http("POST", "/api/bots", Some(&body.to_string()), &[]).await;
        assert_eq!(status, 200, "{made}");
        let made: protocol::Created = serde_json::from_str(&made).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let owner = s.app.hub.chat(&made.chat.id).await.unwrap().unwrap().owner;
        let said = s.app.hub.recent_messages(&owner, &made.bot.id, 10).await.unwrap();
        assert!(said.is_empty(), "{} said {said:?}", made.bot.name);
    }
    s.shutdown().await;
}
