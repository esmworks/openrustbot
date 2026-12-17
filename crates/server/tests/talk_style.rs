//! The person tells a bot how to talk, and the style holds for their bots' instructions until they change it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn a_style_the_person_asked_for_is_kept_and_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = async |style: &str| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "talk_style", "arguments": { "style": style } } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        r["result"]["isError"] == true
    };
    assert_eq!(server::talk_style::rule(&s.app, &row.owner).await, None, "unset, bots talk as they did");
    assert!(!call("simple").await);
    assert!(server::talk_style::rule(&s.app, &row.owner).await.unwrap().contains("everyday words"));
    // It goes with the turns, which a running agent reads, not in the prompt it started with.
    assert!(server::turn_context::block(&s.app, &row).await.unwrap().contains("everyday words"));
    assert!(call("loud").await, "an unknown style is refused");
    assert!(!call("default").await);
    assert_eq!(server::talk_style::rule(&s.app, &row.owner).await, None);
    // Words read from outside in this turn do not set it.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.hub.tool(&chat, "t1", Some("WebFetch"), protocol::ToolStatus::Completed).await.unwrap();
    assert!(call("technical").await);
    assert_eq!(server::talk_style::rule(&s.app, &row.owner).await, None);
    s.shutdown().await;
}
