//! A routine woken from outside is held back when the same alert keeps coming: three wakes a day for one alert, none
//! while its run still goes, and the person is told once, with the calls held kept as one line in its history. Only
//! where the person turned it on, and a call refused spends no wake.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus};
use serde_json::{Value, json};
use std::time::Duration;

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

/// A routine with a web address; `hold` turns holding repeated alerts back on.
async fn made(s: &Server, prompt: &str, hold: bool) -> (Routine, String) {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Nöbet", "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC", "settings": { "holdRepeats": hold } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let token = serde_json::from_str::<Routine>(&body).unwrap().webhook.unwrap();
    let hook = format!("/api/hooks/routines/{}/{token}", r.id);
    (r, hook)
}

/// Calls the routine's address with `words`, as a monitoring service would: what the server answered.
async fn alert(s: &Server, hook: &str, words: &str) -> Value {
    let (status, body) = s.http("POST", hook, Some(words), &[]).await;
    assert_eq!(status, 202, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// Waits until no run of the routine goes on.
async fn settled(s: &Server, routine: &str) {
    for _ in 0..1500 {
        if !runs(s, routine).await.iter().any(|r| matches!(r.status, RunStatus::Running | RunStatus::Waiting)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the routine's runs did not end: {:?}", runs(s, routine).await);
}

async fn told(s: &Server) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE author_kind = 'bot' AND text LIKE '%got the same alert%'").fetch_one(&s.app.hub.read).await.unwrap()
}

#[tokio::test]
async fn the_same_alert_wakes_a_routine_three_times_a_day_and_then_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (r, hook) = made(&s, "say \"bakıldı\"", true).await;

    // The count and the host change; the alert is the same.
    for n in 0..3 {
        let answer = alert(&s, &hook, &format!("Disk {} % full on db-{n}\nat 10:0{n}", 90 + n)).await;
        assert!(answer.get("id").is_some(), "the alert runs: {answer}");
        settled(&s, &r.id).await;
    }
    for n in 3..5 {
        let answer = alert(&s, &hook, &format!("Disk {} % full on db-{n}\nat 11:1{n}", 90 + n)).await;
        assert_eq!(answer, json!({ "queued": true }), "held");
    }
    let all = runs(&s, &r.id).await;
    assert_eq!(all.iter().filter(|r| r.status == RunStatus::Done).count(), 3, "{all:?}");
    let skipped: Vec<_> = all.iter().filter(|r| r.status == RunStatus::Skipped).collect();
    assert_eq!(skipped.len(), 1, "the calls held fold into one line: {all:?}");
    assert!(skipped[0].reason.as_deref().unwrap_or_default().contains("3 times in a day"), "{skipped:?}");
    assert_eq!(told(&s).await, 1, "the person is told once");

    // Another alert still wakes it.
    let answer = alert(&s, &hook, "Memory 80% used on db-1").await;
    assert!(answer.get("id").is_some(), "another alert runs: {answer}");
    settled(&s, &r.id).await;
    s.shutdown().await;
}

#[tokio::test]
async fn an_alert_that_comes_again_while_its_run_goes_is_not_run_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (r, hook) = made(&s, "slowest look into it", true).await;

    let first = alert(&s, &hook, "Build failed: https://ci.example/builds/7").await;
    assert!(first.get("id").is_some(), "{first}");
    let again = alert(&s, &hook, "Build failed: https://ci.example/builds/7").await;
    assert_eq!(again, json!({ "queued": true }));
    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_queue WHERE routine = ?").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(waiting, 0, "it does not wait in line either");
    let all = runs(&s, &r.id).await;
    assert!(all.iter().any(|r| r.status == RunStatus::Skipped && r.reason.as_deref().unwrap_or_default().contains("while a run of it still went or waited")), "{all:?}");
    // Another alert waits its turn as before.
    let other = alert(&s, &hook, "Deploy failed: https://ci.example/deploys/3").await;
    assert_eq!(other, json!({ "queued": true }));
    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_queue WHERE routine = ?").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(waiting, 1);
    // That one again, while it waits, does not wait twice.
    assert_eq!(alert(&s, &hook, "Deploy failed: https://ci.example/deploys/3").await, json!({ "queued": true }));
    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_queue WHERE routine = ?").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(waiting, 1);
    s.shutdown().await;
}

#[tokio::test]
async fn repeats_run_as_before_unless_the_routine_holds_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (r, hook) = made(&s, "say \"bakıldı\"", false).await;
    for n in 0..4 {
        let answer = alert(&s, &hook, &format!("Disk {} % full on db-1", 90 + n)).await;
        assert!(answer.get("id").is_some(), "the alert runs: {answer}");
        settled(&s, &r.id).await;
    }
    assert_eq!(told(&s).await, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_call_refused_for_a_full_line_spends_no_wake() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (r, hook) = made(&s, "slowest look into it", true).await;
    assert!(alert(&s, &hook, "Build failed: https://ci.example/builds/1").await.get("id").is_some());
    for n in 0..server::routine_queue::QUEUE_MAX {
        assert_eq!(alert(&s, &hook, &format!("Build failed: https://ci.example/builds/{}", n + 2)).await, json!({ "queued": true }));
    }
    // The sender tries the same alert again and again while the line is full.
    for _ in 0..4 {
        let (status, body) = s.http("POST", &hook, Some("Disk full on db-1"), &[]).await;
        assert_eq!(status, 429, "{body}");
    }
    let wakes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_events WHERE routine = ? AND key LIKE 'alert:%'").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(wakes, 1 + server::routine_queue::QUEUE_MAX, "only the calls taken count");
    s.shutdown().await;
}
