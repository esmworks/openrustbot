//! What a turn did shows under its answer as the server saw it: the tasks it opened and the files it left changed in
//! the bot's folder, and nothing for a turn that did nothing.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Part, ProofItem, ProofKind, ServerMsg};
use serde_json::json;

async fn tool(s: &Server, chat: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let row = s.app.hub.chat(chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: serde_json::Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn a_turn(s: &Server, chat: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.app.hub.running_turn(chat).await.is_none() {
        assert!(std::time::Instant::now() < deadline, "a turn starts");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// The parts of the next message a bot's turn ends with.
async fn ended(feed: &mut Feed) -> Vec<Part> {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && matches!(message.author, protocol::Author::Bot { .. })
        {
            return message.parts;
        }
    }
}

fn proof(parts: &[Part]) -> Option<Vec<ProofItem>> {
    parts.iter().find_map(|p| if let Part::Proof { items, .. } = p { Some(items.clone()) } else { None })
}

#[tokio::test]
async fn a_turn_s_tasks_and_files_show_under_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let folder = server::project_dir::bot_dir(&s.app.config.data_dir, &bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old.md"), "kept").unwrap();
    let mut feed = s.connect(None).await;

    // A turn that does nothing has no line.
    s.send(&chat, "n0", "say \"merhaba\"").await;
    assert!(proof(&ended(&mut feed).await).is_none());

    s.send(&chat, "n1", "slowest write the report").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "task_create", json!({ "title": "Raporu gözden geçir" })).await;
    assert!(!failed, "{said}");
    std::fs::create_dir_all(folder.join("out")).unwrap();
    std::fs::write(folder.join("out/report.md"), "# Rapor").unwrap();
    s.app.runners.stop(&chat).await;
    let items = proof(&ended(&mut feed).await).expect("what the turn did shows");
    assert_eq!(items[0], ProofItem { kind: ProofKind::Task, text: "Raporu gözden geçir".into() }, "{items:?}");
    assert!(items.contains(&ProofItem { kind: ProofKind::File, text: "out/report.md".into() }), "{items:?}");
    assert!(!items.iter().any(|i| i.text == "old.md"), "a file the turn left as it was is not its own: {items:?}");
    s.shutdown().await;
}
