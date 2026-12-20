//! A routine's health names what its runs show could be mended, the person's routines that need a look are listed
//! together, and each saved version tells how its own runs went.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus};
use serde_json::{Value, json};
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

    // Failing on, it stays on and is still named as failing.
    for _ in 4..server::routines::STOP_AFTER_FAILURES {
        run(&s, &failing).await;
    }
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", failing.id), None, &[]).await;
    let h: protocol::RoutineHealth = serde_json::from_str(&body).unwrap();
    let ten = u32::try_from(server::routines::STOP_AFTER_FAILURES).unwrap();
    assert_eq!(h.findings.iter().map(|f| (f.code.as_str(), f.count)).collect::<Vec<_>>(), [("failing", ten)]);
    assert!(server::routines::get(&s.app, &failing.id).await.unwrap().unwrap().1.enabled, "it does not turn itself off");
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

#[tokio::test]
async fn waits_that_run_out_are_found_and_a_no_is_not_one_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Onay", "prompt": "Look", "schedule": { "type": "manual" }, "timezone": "UTC",
                       "steps": [{ "id": "ok", "kind": "approval", "question": "Olur mu?", "days": 1 }] });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let wait = async || {
        let (_, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
        let run: RoutineRun = serde_json::from_str(&body).unwrap();
        for _ in 0..500 {
            let (_, body) = s.http("GET", &format!("/api/routines/{}/runs", r.id), None, &[]).await;
            if serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs.iter().any(|x| x.id == run.id && x.status == RunStatus::Waiting) {
                return run;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the run did not wait");
    };
    let findings = async || {
        let (_, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
        serde_json::from_str::<protocol::RoutineHealth>(&body).unwrap().findings.into_iter().map(|f| (f.code, f.step, f.count)).collect::<Vec<_>>()
    };
    // Two answered "no" are answers.
    for _ in 0..2 {
        let run = wait().await;
        s.http("POST", &format!("/api/routines/{}/waiting", r.id), Some(r#"{"yes":false}"#), &[]).await;
        until_ended(&s, &r.id, &run.id).await;
    }
    assert_eq!(findings().await, []);
    // Two that nobody answered are found.
    for _ in 0..2 {
        let run = wait().await;
        server::routines::tick(&s.app, server::now_ms() + 2 * 86_400_000).await.unwrap();
        until_ended(&s, &r.id, &run.id).await;
    }
    assert_eq!(findings().await, [("wait-times-out".to_owned(), Some("ok".to_owned()), 2)]);
    // A step put in front of it since: the finding stays with the step whose waits ran out.
    let steps = json!({ "steps": [{ "id": "hi", "kind": "notify", "text": "Başlıyor" }, { "id": "ok", "kind": "approval", "question": "Olur mu?", "days": 1 }] });
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&steps.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(findings().await, [("wait-times-out".to_owned(), Some("ok".to_owned()), 2)]);

    // Mending it gives the step twice the days; hiding it keeps it out of sight; another finding cannot be mended.
    let act = async |body: Value| s.http("POST", &format!("/api/routines/{}/findings", r.id), Some(&body.to_string()), &[]).await;
    assert_eq!(act(json!({ "code": "idle", "apply": true })).await.0, 400);
    let (status, body) = act(json!({ "code": "wait-times-out", "step": "ok", "apply": true })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(server::routines::get(&s.app, &r.id).await.unwrap().unwrap().1.steps[1].days, Some(2));
    assert_eq!(serde_json::from_str::<protocol::RoutineHealth>(&body).unwrap().findings, [], "mended, it is not offered again at once");
    let (status, _) = act(json!({ "code": "mostly-quiet" })).await;
    assert_eq!(status, 200);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_that_keeps_failing_gets_its_bot_s_advice_in_the_chat_and_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let failing = made(&s, &bot, "Bozuk", "fail").await;
    for _ in 0..3 {
        assert_eq!(run(&s, &failing).await.status, RunStatus::Failed);
    }
    let mut advised = String::new();
    for _ in 0..300 {
        advised = sqlx::query_scalar("SELECT text FROM messages WHERE text LIKE 'I looked at the last runs of Bozuk%'").fetch_optional(&s.app.hub.read).await.unwrap().unwrap_or_default();
        if !advised.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The chat holds only that a suggestion is ready, not its words, which come from the runs' outputs.
    assert!(advised.contains("nothing changes until you do") && !advised.contains("Report only"), "{advised}");
    // The bot finds the suggestion with the routine.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "routine_read", "arguments": { "id": failing.id } } });
    let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    let read: Value = serde_json::from_str(&text).unwrap();
    let read = read["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
    assert!(read.contains("A suggestion from its last runs, not applied") && read.contains("Report only what changed since the last run."), "{read}");
    // Only proposed: the routine keeps its instructions, and a fourth failure in the same week asks no more.
    run(&s, &failing).await;
    let prompt: String = sqlx::query_scalar("SELECT prompt FROM routines WHERE id = ?").bind(&failing.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(prompt, "fail");
    let asked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_trials WHERE routine = ? AND kind = 'advice'").bind(&failing.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(asked, 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_whose_next_run_is_planned_is_not_idle_however_long_ago_it_ran() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let made_with = async |name: &str, schedule: Value| {
        let body = json!({ "name": name, "prompt": "Look", "schedule": schedule, "timezone": "UTC" });
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<Routine>(&body).unwrap()
    };
    let once = made_with("Yıllık", json!({ "type": "once", "at": "2099-01-31T09:00" })).await;
    let by_hand = made(&s, &bot, "Elle", "Look").await;
    // Both were made long ago and never ran since.
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routines SET created_at = 0").execute(&mut conn).await.unwrap();
    }
    let codes = async |r: &Routine| {
        let (_, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
        serde_json::from_str::<protocol::RoutineHealth>(&body).unwrap().findings.into_iter().map(|f| f.code).collect::<Vec<_>>()
    };
    assert_eq!(codes(&once).await, Vec::<String>::new(), "its run is planned");
    assert_eq!(codes(&by_hand).await, ["idle"], "nothing starts it");
    s.shutdown().await;
}
