//! Follow-ups: a bot keeps one for itself with an MCP tool, is woken once in the same chat at its time, and the
//! person sees and drops a bot's open ones. They are not routines.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{FollowUps, MessageStatus, ServerMsg};
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn open_ones(s: &Server, bot: &str) -> FollowUps {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/followups"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// Moves a follow-up's time, as a clock that moved on; through a connection of its own.
async fn set_due(dir: &std::path::Path, id: &str, at: i64) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE followups SET due_at = ? WHERE id = ?").bind(at).bind(id).execute(&mut conn).await.unwrap();
}

fn id_of(text: &str) -> String {
    text.split("follow-up ").nth(1).unwrap().split(':').next().unwrap().to_owned()
}

/// The next finished bot message of the feed.
async fn finished_answer(feed: &mut Feed) -> String {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && matches!(message.author, protocol::Author::Bot { .. })
            && message.status == MessageStatus::Done
        {
            return text_of(&message);
        }
    }
}

#[tokio::test]
async fn a_bot_keeps_a_follow_up_and_is_woken_once_in_the_same_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });

    let (_, r) = {
        let auth = format!("Bearer {key}");
        s.http("POST", "/mcp", Some(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string()), &[("Authorization", &auth)]).await
    };
    for name in ["followup_add", "followup_list", "followup_drop"] {
        assert!(r.contains(name), "{name} is offered");
    }

    // Times that cannot be used are refused with a reason; nothing is kept.
    for (when, why) in [("2020-01-01", "past"), ("whenever", "cannot read"), ("in 0 days", "above zero")] {
        let (error, text) = call(&s, &key, "followup_add", json!({ "when": when, "note": "x" })).await;
        assert!(error && text.contains(why), "{when}: {text}");
    }
    let (error, text) = call(&s, &key, "followup_add", json!({ "when": "in 2 days", "note": "  " })).await;
    assert!(error, "{text}");
    assert!(open_ones(&s, &bot).await.follow_ups.is_empty());

    let (error, text) = call(&s, &key, "followup_add", json!({ "when": "in 2 days", "note": "Kestane fiyatını kontrol et" })).await;
    assert!(!error, "{text}");
    let id = id_of(&text);
    let (_, listed) = call(&s, &key, "followup_list", json!({})).await;
    assert!(listed.contains(&id) && listed.contains("Kestane fiyatını"), "{listed}");
    let mine = open_ones(&s, &bot).await.follow_ups;
    assert_eq!(mine.len(), 1);
    assert!(mine[0].due_at > server::now_ms() + 47 * 3_600_000, "in 2 days is two days ahead");
    // It is not a routine.
    let (_, body) = s.http("GET", "/api/routines", None, &[]).await;
    assert_eq!(body.trim(), "[]");
    // Another bot of the person has none of it.
    let other = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "script").await.unwrap();
    assert!(open_ones(&s, &other.bot.id).await.follow_ups.is_empty());
    assert_eq!(s.http("GET", "/api/bots/nope/followups", None, &[]).await.0, 404);
    let other_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: other.chat.id.clone(), bot: other.bot.id.clone(), person: row.owner.clone() });
    let (error, _) = call(&s, &other_key, "followup_drop", json!({ "id": id })).await;
    assert!(error, "another bot cannot drop it");

    // A paused bot is not woken; the follow-up waits for it.
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(r#"{"paused":true}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    set_due(dir.path(), &id, server::now_ms() - 1_000).await;
    let now = server::now_ms();
    let next = server::followups::tick(&s.app, now).await.unwrap();
    assert_eq!(open_ones(&s, &bot).await.follow_ups.len(), 1, "still open while the bot is paused");
    assert!(next.is_none_or(|n| n > now), "a paused bot's follow-up does not keep the beat from sleeping: {next:?}");
    let (status, _) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(r#"{"paused":false}"#), &[]).await;
    assert_eq!(status, 200);

    // At its time it wakes the bot in the chat it was set in, once.
    let mut feed = s.connect(None).await;
    server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    let answer = finished_answer(&mut feed).await;
    assert!(answer.contains("Kestane fiyatını kontrol et"), "{answer}");
    assert!(open_ones(&s, &bot).await.follow_ups.is_empty(), "it came up and is closed");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let turns: i64 = {
        let (_, body) = s.http("GET", "/api/state", None, &[]).await;
        let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
        state.chats.iter().filter(|c| c.running_turn.is_some()).count() as i64
    };
    assert_eq!(turns, 0, "the second look woke nothing more");

    // The person drops one of their bot's follow-ups.
    let (_, text) = call(&s, &key, "followup_add", json!({ "when": "in 3 hours", "note": "Bir şey daha" })).await;
    let id = id_of(&text);
    assert_eq!(s.http("DELETE", &format!("/api/followups/{id}"), None, &[]).await.0, 204);
    assert!(open_ones(&s, &bot).await.follow_ups.is_empty());
    assert_eq!(s.http("DELETE", &format!("/api/followups/{id}"), None, &[]).await.0, 404);
    s.shutdown().await;
}

/// Brings a watching follow-up's next look to now, through a connection of its own.
async fn look_now(dir: &std::path::Path, id: &str) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE followups SET next_check_at = ? WHERE id = ?").bind(server::now_ms() - 1_000).bind(id).execute(&mut conn).await.unwrap();
}

#[tokio::test]
async fn a_follow_up_that_watches_a_file_wakes_the_bot_once_it_is_there_or_gives_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });

    // What cannot be watched is refused with a reason.
    for (args, why) in [
        (json!({ "note": "x", "page": "file:///etc/passwd" }), "http(s)"),
        (json!({ "note": "x", "file": "../other/out.csv" }), "inside your folder"),
        (json!({ "note": "x", "file": "a.csv", "page": "https://example.com" }), "give one of"),
        (json!({ "note": "x", "file": "a.csv", "every_minutes": 1 }), "every_minutes"),
        (json!({ "note": "x" }), "when is needed"),
        (json!({ "note": "x", "mail": "ada@example.com" }), "No Gmail or Outlook"),
    ] {
        let (error, text) = call(&s, &key, "followup_add", args.clone()).await;
        assert!(error && text.contains(why), "{args}: {text}");
    }

    let (error, text) = call(&s, &key, "followup_add", json!({ "note": "Raporu kontrol et", "file": "out/report.csv", "every_minutes": 5 })).await;
    assert!(!error, "{text}");
    assert!(text.contains("looked at every 5 minutes"), "{text}");
    let id = id_of(&text);
    let mine = open_ones(&s, &bot).await.follow_ups;
    let watch = mine[0].watch.clone().expect("it watches");
    assert_eq!((watch.kind, watch.target.as_str()), (protocol::WatchKind::File, "out/report.csv"));
    assert!(mine[0].due_at > server::now_ms() + 6 * 86_400_000, "it gives up in a week when no time is given");
    let (_, listed) = call(&s, &key, "followup_list", json!({})).await;
    assert!(listed.contains("waits for the file out/report.csv"), "{listed}");

    // While the file is not there, a look finds nothing and wakes nobody.
    let mut feed = s.connect(None).await;
    server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    let mut looked = None;
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        looked = open_ones(&s, &bot).await.follow_ups.first().and_then(|f| f.watch.clone()).and_then(|w| w.checked_at);
        if looked.is_some() {
            break;
        }
    }
    assert!(looked.is_some(), "the look was kept");
    assert_eq!(open_ones(&s, &bot).await.follow_ups.len(), 1, "still waiting");

    // Once it is there, the next look wakes the bot in its chat, once.
    let folder = server::project_dir::bot_dir(&s.app.config.data_dir, &bot);
    std::fs::create_dir_all(folder.join("out")).unwrap();
    std::fs::write(folder.join("out/report.csv"), "a,b\n1,2\n").unwrap();
    look_now(dir.path(), &id).await;
    server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    let answer = finished_answer(&mut feed).await;
    assert!(answer.contains("Raporu kontrol et") && answer.contains("was seen"), "{answer}");
    assert!(open_ones(&s, &bot).await.follow_ups.is_empty(), "it came up and is closed");

    // One that never sees its file wakes the bot at its end to say so.
    let (_, text) = call(&s, &key, "followup_add", json!({ "note": "Yedek dosyası", "file": "never.csv", "when": "in 2 hours" })).await;
    let id = id_of(&text);
    set_due(dir.path(), &id, server::now_ms() - 1_000).await;
    server::followups::tick(&s.app, server::now_ms()).await.unwrap();
    let answer = finished_answer(&mut feed).await;
    assert!(answer.contains("Yedek dosyası") && answer.contains("without seeing"), "{answer}");
    assert!(open_ones(&s, &bot).await.follow_ups.is_empty());
    s.shutdown().await;
}
