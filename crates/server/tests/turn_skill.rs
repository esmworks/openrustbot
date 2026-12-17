//! "Save as skill" on an answer asks the bot, in a turn of its own, to propose the steps that answer took as a skill.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;

#[tokio::test]
async fn an_answers_steps_go_to_the_bot_to_propose_as_a_skill() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "hi").await;
    let (_, plain) = feed.until_bot_message().await;
    let (status, _) = s.http("POST", &format!("/api/messages/{}/skill", plain.id), None, &[]).await;
    assert_eq!(status, 400, "an answer with no steps has nothing to save");

    s.send(&chat, "n2", "tool raporu hazırla").await;
    let (_, worked) = feed.until_bot_message().await;
    assert!(worked.parts.iter().any(|p| matches!(p, protocol::Part::Tool { .. })), "{:?}", worked.parts);
    let (status, body) = s.http("POST", &format!("/api/messages/{}/skill", worked.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let (_, asked) = feed.until_bot_message().await;
    let words = text_of(&asked);
    assert!(words.contains("skill_propose") && words.contains("- Bash") && words.contains("tool raporu hazırla"), "{words}");
    // The proposal the bot makes from that turn reaches the person.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let args = serde_json::json!({ "name": "rapor-hazirla", "description": "Rapor istendiğinde.", "steps": ["Verileri topla.", "Raporu yaz."] });
    let call = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "skill_propose", "arguments": args } });
    let auth = format!("Bearer {key}");
    let (_, said) = s.http("POST", "/mcp", Some(&call.to_string()), &[("Authorization", &auth)]).await;
    assert!(!said.contains("\"isError\":true"), "{said}");
    let (_, list) = s.http("GET", "/api/skill-suggestions", None, &[]).await;
    assert!(list.contains("rapor-hazirla"), "{list}");
    s.shutdown().await;
}
