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
