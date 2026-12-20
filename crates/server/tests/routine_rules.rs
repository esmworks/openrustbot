//! Limits a routine keeps to: how many one bot may have, a last day that has passed, and an app's first call that only
//! checks the address is there.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::Routine;
use serde_json::json;

async fn made(s: &Server, bot: &str, name: &str, settings: serde_json::Value) -> (u16, String) {
    let body = json!({ "name": name, "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "enabled": false, "settings": settings });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    (status, body)
}

#[tokio::test]
async fn a_bot_keeps_to_its_routine_limit_and_a_routine_past_its_last_day_stays_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    // One past its last day cannot be switched on: it would never run.
    let (status, body) = made(&s, &bot, "Bitti", json!({ "endsOn": "2020-01-31" })).await;
    assert_eq!(status, 200, "{body}");
    let ended: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", ended.id), Some(r#"{"enabled":true}"#), &[]).await;
    assert!(status >= 400 && body.contains("last day"), "{status} {body}");

    let max = server::routines::PER_BOT_MAX;
    for n in 1..max {
        assert_eq!(made(&s, &bot, &format!("R{n}"), json!({})).await.0, 200);
    }
    let (status, body) = made(&s, &bot, "Fazla", json!({})).await;
    assert!(status >= 400 && body.contains(&max.to_string()), "{status} {body}");
}

#[tokio::test]
async fn githubs_first_call_to_a_routine_address_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Kanca", "prompt": "Bak.", "schedule": { "type": "manual" }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (_, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    let token = serde_json::from_str::<Routine>(&body).unwrap().webhook.unwrap();
    let hook = format!("/api/hooks/routines/{}/{token}", r.id);
    let (status, body) = s.http("POST", &hook, Some(r#"{"zen":"Keep it simple."}"#), &[("Authorization", ""), ("X-GitHub-Event", "ping")]).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("pong"), "{body}");
    let runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_runs WHERE routine = ?").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn a_version_keeps_the_checks_so_going_back_brings_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = made(&s, &bot, "Rapor", json!({ "checks": [{ "kind": "file", "path": "rapor.txt" }] })).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    // Only the checks change: that is a version of its own.
    let edit = json!({ "settings": { "checks": [{ "kind": "file", "path": "ozet.txt" }] } });
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&edit.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = s.http("GET", &format!("/api/routines/{}/versions", r.id), None, &[]).await;
    let v = serde_json::from_str::<protocol::RoutineVersions>(&body).unwrap().versions;
    assert_eq!(v.len(), 2, "{body}");
    let path = |i: usize| v[i].checks.as_ref().and_then(|c| c.first()).map(|c| c.path.clone());
    assert_eq!(path(0).as_deref(), Some("ozet.txt"));
    assert_eq!(path(1).as_deref(), Some("rapor.txt"));
}

#[tokio::test]
async fn rewinding_a_chat_takes_back_what_its_bot_did_to_routines() {
    use protocol::Rewound;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let call = async |tool: &str, args: serde_json::Value| -> String {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        assert_eq!(status, 200, "{text}");
        let r: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_ne!(r["result"]["isError"], true, "{text}");
        r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    };
    // One the person made before stays as it was before the turn, one deleted comes back, one made goes.
    let (_, body) = made(&s, &bot, "Eski", json!({})).await;
    let old: Routine = serde_json::from_str(&body).unwrap();
    let (_, body) = made(&s, &bot, "Silinecek", json!({})).await;
    let gone: Routine = serde_json::from_str(&body).unwrap();

    let person = s.app.hub.person(&row.owner).await.unwrap().unwrap();
    let asked = s.app.hub.add_person_message(&chat, &person, "n1", "Rutinleri düzenle").await.unwrap();
    call("routine_create", json!({ "name": "Yeni", "prompt": "Bak.", "schedule": { "type": "daily", "time": "10:00" }, "timezone": "UTC" })).await;
    call("routine_update", json!({ "id": old.id, "prompt": "Başka bak.", "name": "Eski değişti" })).await;
    call("routine_delete", json!({ "id": gone.id })).await;

    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", asked.message.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Rewound = serde_json::from_str(&body).unwrap();
    let how = |name: &str| back.routines.iter().find(|r| r.name == name).map(|r| r.how.clone());
    assert_eq!(back.routines.len(), 3, "{:?}", back.routines);
    assert_eq!((how("Yeni"), how("Eski"), how("Silinecek")), (Some("removed".into()), Some("restored".into()), Some("restored".into())));
    let names: Vec<(String, String)> = sqlx::query_as("SELECT name, prompt FROM routines WHERE bot = ? ORDER BY name").bind(&bot).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(names, [("Eski".to_owned(), "Bak.".to_owned()), ("Silinecek".to_owned(), "Bak.".to_owned())]);

    // Each change is in the server's record, the bot's named with the bot, and what an edit changed by its name.
    let (_, body) = s.http("PATCH", &format!("/api/routines/{}", old.id), Some(r#"{"enabled":true}"#), &[]).await;
    assert!(body.contains("\"enabled\":true"), "{body}");
    let (_, body) = s.http("GET", "/api/access-log", None, &[]).await;
    let log: protocol::AccessChanges = serde_json::from_str(&body).unwrap();
    let line = |action: &str, name: &str| log.changes.iter().find(|c| c.action == action && c.name.as_deref() == Some(name)).cloned();
    assert!(line("routine.resumed", "Eski").is_some(), "{body}");
    let by_bot = line("routine.changed", "Eski değişti").unwrap();
    assert!(by_bot.actor_name.unwrap_or_default().contains(&row.bot.name) && by_bot.fields.contains(&"prompt".to_owned()), "{body}");
    assert!(line("routine.deleted", "Silinecek").is_some() && line("routine.created", "Yeni").is_some(), "{body}");
}

#[tokio::test]
async fn a_rewind_takes_each_routine_back_to_how_it_was_even_when_the_bot_deleted_it_after() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let call = async |tool: &str, args: serde_json::Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        assert_eq!(status, 200, "{text}");
        assert!(!text.contains("\"isError\":true"), "{text}");
    };
    let (_, body) = made(&s, &bot, "Eski", json!({})).await;
    let old: Routine = serde_json::from_str(&body).unwrap();

    let person = s.app.hub.person(&row.owner).await.unwrap().unwrap();
    let asked = s.app.hub.add_person_message(&chat, &person, "n1", "Rutinleri düzenle").await.unwrap();
    // One made and deleted again; one changed and then deleted.
    call("routine_create", json!({ "name": "Geçici", "prompt": "Bak.", "schedule": { "type": "daily", "time": "10:00" }, "timezone": "UTC" })).await;
    let made_id: String = sqlx::query_scalar("SELECT id FROM routines WHERE name = 'Geçici'").fetch_one(&s.app.hub.read).await.unwrap();
    call("routine_delete", json!({ "id": made_id })).await;
    call("routine_update", json!({ "id": old.id, "prompt": "Başka bak.", "name": "Eski değişti" })).await;
    call("routine_delete", json!({ "id": old.id })).await;

    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", asked.message.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let names: Vec<(String, String)> = sqlx::query_as("SELECT name, prompt FROM routines WHERE bot = ? ORDER BY name").bind(&bot).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(names, [("Eski".to_owned(), "Bak.".to_owned())], "as it was at the message, and nothing it made");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_turn_changes WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_routine_without_times_may_not_watch_a_page_or_hold_checks_it_would_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let manual = |settings: serde_json::Value| {
        json!({ "name": "Elle", "prompt": "Bak.", "schedule": { "type": "manual" }, "timezone": "UTC", "settings": settings }).to_string()
    };
    let path = format!("/api/bots/{bot}/routines");
    let (status, body) = s.http("POST", &path, Some(&manual(json!({ "watchUrl": "https://example.com/" }))), &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("runs only when started"), "{body}");
    let (status, _) = s.http("POST", &path, Some(&manual(json!({ "checkFile": "/tmp/a.txt" }))), &[]).await;
    assert_eq!(status, 400);

    // A timed one may, and is refused losing its times while it keeps them.
    let (status, body) = made(&s, &bot, "Saatli", json!({ "watchUrl": "https://example.com/" })).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"schedule":{"type":"manual"}}"#), &[]).await;
    assert_eq!(status, 400, "{body}");
    let both = json!({ "schedule": { "type": "manual" }, "settings": {} }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&both), &[]).await;
    assert_eq!(status, 200, "{body}");
}
