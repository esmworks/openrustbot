//! A routine's health names what its runs show could be mended, the person's routines that need a look are listed
//! together, and each saved version tells how its own runs went.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus};
use serde_json::json;
use std::time::Duration;

async fn until_ended(s: &Server, routine: &str, run: &str) -> RoutineRun {
    for _ in 0..3000 {
        let (_, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
        let runs = serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs;
        if let Some(r) = runs.into_iter().find(|r| r.id == run && r.status != RunStatus::Running) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

async fn made(s: &Server, bot: &str, name: &str, prompt: &str) -> Routine {
    let body = json!({ "name": name, "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn run(s: &Server, r: &Routine) -> RoutineRun {
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(s, &r.id, &run.id).await
}

#[tokio::test]
async fn failing_and_mostly_quiet_routines_are_found_and_listed_together() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let failing = made(&s, &bot, "Bozuk", "fail").await;
    for _ in 0..3 {
        assert_eq!(run(&s, &failing).await.status, RunStatus::Failed);
    }
    let quiet = made(&s, &bot, "Sessiz", "hush").await;
    for _ in 0..5 {
        run(&s, &quiet).await;
    }
    let fine = made(&s, &bot, "İyi", "all is well").await;
    run(&s, &fine).await;

    // The person is told once, not at each failure after the third.
    run(&s, &failing).await;
    let told: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text LIKE '%Bozuk failed its last%'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(told, 1);
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", failing.id), None, &[]).await;
    let h: protocol::RoutineHealth = serde_json::from_str(&body).unwrap();
    assert_eq!(h.findings.iter().map(|f| (f.code.as_str(), f.count)).collect::<Vec<_>>(), [("failing", 4)]);
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", quiet.id), None, &[]).await;
    let h: protocol::RoutineHealth = serde_json::from_str(&body).unwrap();
    assert_eq!(h.findings.iter().map(|f| (f.code.as_str(), f.count)).collect::<Vec<_>>(), [("mostly-quiet", 5)]);

    let (status, body) = s.http("GET", "/api/routines/health", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let all: protocol::RoutinesHealth = serde_json::from_str(&body).unwrap();
    assert_eq!(all.routines.iter().map(|a| a.routine.as_str()).collect::<Vec<_>>(), [failing.id.as_str(), quiet.id.as_str()], "failing first, the fine one left out");
    s.shutdown().await;
}

#[tokio::test]
async fn each_version_tells_how_its_own_runs_went() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let r = made(&s, &bot, "Sürüm", "fail").await;
    run(&s, &r).await;
    run(&s, &r).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"prompt":"all is well"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    run(&s, &r).await;
    let (_, body) = s.http("GET", &format!("/api/routines/{}/versions", r.id), None, &[]).await;
    let versions: Vec<protocol::RoutineVersion> = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| serde_json::from_value(v.get("versions").cloned().unwrap_or(v)).ok())
        .unwrap_or_else(|| panic!("{body}"));
    let stats: Vec<(u32, u32, u32)> = versions.iter().map(|v| v.stats.as_ref().map_or((0, 0, 0), |s| (s.runs, s.ok, s.failed))).collect();
    assert_eq!(stats, [(1, 1, 0), (2, 0, 2)], "{versions:?}");
    s.shutdown().await;
}
