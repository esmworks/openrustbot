//! A script on the server's machine starts a routine once for each key: at once, in line behind a run that goes, or
//! from the file its command wrote while no server ran. A refusal leaves the key free, a restart does not free it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Bot, EventOutcome, Routine, RoutineEvent, RoutineEventTaken, RoutineRuns};
use server::trigger_spool;
use serde_json::{Value, json};
use std::time::Duration;

async fn routine(s: &Server, prompt: &str, more: Value) -> (String, Routine) {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut new = json!({ "name": "Build", "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC" });
    new.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&new.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    (bot, serde_json::from_str(&body).unwrap())
}

async fn give(s: &Server, routine: &str, key: &str, payload: &str) -> (u16, String) {
    s.http("POST", &format!("/api/routines/{routine}/events"), Some(&json!({ "key": key, "payload": payload }).to_string()), &[]).await
}

async fn taken(s: &Server, routine: &str, key: &str, payload: &str) -> RoutineEventTaken {
    let (status, body) = give(s, routine, key, payload).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn runs(s: &Server, routine: &str) -> Vec<protocol::RoutineRun> {
    let (_, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    serde_json::from_str::<RoutineRuns>(&body).unwrap().runs
}

/// The words each run of the routine was given, the first run first, once there are `n` and none goes.
async fn words(s: &Server, routine: &str, n: usize) -> Vec<(Option<String>, bool)> {
    for _ in 0..1500 {
        let given: Vec<(Option<String>, bool, String)> =
            sqlx::query_as("SELECT given, outside, status FROM routine_runs WHERE routine = ? ORDER BY rowid").bind(routine).fetch_all(&s.app.hub.read).await.unwrap();
        if given.len() >= n && given.iter().all(|(.., status)| status != "running") {
            return given.into_iter().map(|(g, o, _)| (g, o)).collect();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the runs did not come: {:?}", runs(s, routine).await);
}

fn outside(text: &str) -> (Option<String>, bool) {
    (Some(text.into()), true)
}

#[tokio::test]
async fn an_event_runs_once_for_its_key_even_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, r) = routine(&s, "Look at the build.", json!({})).await;
    let first = taken(&s, &r.id, "build 7/ı", "it failed").await;
    assert_eq!(first.outcome, EventOutcome::Started);
    assert_eq!(first.run.as_deref(), runs(&s, &r.id).await.first().map(|r| r.id.as_str()));
    assert_eq!(taken(&s, &r.id, "build 7/ı", "other words").await, RoutineEventTaken { outcome: EventOutcome::Duplicate, run: None });
    assert_eq!(words(&s, &r.id, 1).await, [outside("it failed")], "as data from outside, which holds what changes anything");
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    assert_eq!(taken(&s, &r.id, "build 7/ı", "it failed").await.outcome, EventOutcome::Duplicate);
    assert_eq!(give(&s, &r.id, "a\nb", "").await.0, 400);
    assert_eq!(give(&s, "nobody", "k", "").await.0, 404);
    assert_eq!(runs(&s, &r.id).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn events_behind_a_run_wait_their_turn_and_a_full_line_leaves_the_key_free() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, r) = routine(&s, "slow", json!({})).await;
    assert_eq!(taken(&s, &r.id, "0", "0").await.outcome, EventOutcome::Started);
    let most = server::routine_queue::QUEUE_MAX;
    for n in 1..=most {
        assert_eq!(taken(&s, &r.id, &n.to_string(), &n.to_string()).await.outcome, EventOutcome::Queued);
    }
    assert_eq!(give(&s, &r.id, "over", "over").await.0, 429);
    assert_eq!(taken(&s, &r.id, "3", "3").await.outcome, EventOutcome::Duplicate, "one in line is taken already");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"prompt":"Look."}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let all = words(&s, &r.id, 3).await;
    assert_eq!(all[..3], [outside("0"), outside("1"), outside("2")], "in the order they came");
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_events WHERE routine = ? AND key LIKE 'local:%'").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, 1 + most, "the one refused may be sent again");

    // Neither an off routine nor a paused bot takes any, and the key stays free then too.
    let (_, off) = routine(&s, "Look.", json!({ "enabled": false })).await;
    assert_eq!(give(&s, &off.id, "k", "").await.0, 409);
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(r#"{"paused":true}"#), &[]).await;
    assert!(status == 200 && serde_json::from_str::<Bot>(&body).unwrap().paused == Some(true), "{body}");
    assert_eq!(give(&s, &r.id, "paused", "").await.0, 409);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_s_pre_check_looks_at_an_event_before_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, r) = routine(&s, "Look.", json!({ "settings": { "gate": true } })).await;
    assert_eq!(taken(&s, &r.id, "old", "NOTHING-NEW").await.outcome, EventOutcome::Queued);
    assert_eq!(taken(&s, &r.id, "new", "a new thing").await.outcome, EventOutcome::Queued);
    let given = words(&s, &r.id, 2).await;
    assert_eq!(given.iter().filter(|(g, _)| g.is_some()).collect::<Vec<_>>(), [&outside("a new thing")]);
    assert_eq!(runs(&s, &r.id).await.iter().filter(|r| r.status == protocol::RunStatus::Skipped).count(), 1, "the other is told as skipped");
    s.shutdown().await;
}

#[tokio::test]
async fn what_came_while_no_server_ran_is_taken_at_start_and_what_no_routine_takes_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, r) = routine(&s, "Look.", json!({})).await;
    let (_, off) = routine(&s, "Look.", json!({ "enabled": false })).await;
    assert_eq!(taken(&s, &r.id, "before", "before").await.outcome, EventOutcome::Started);
    words(&s, &r.id, 1).await;
    s.shutdown().await;

    let write = |routine: &str, key: &str| trigger_spool::write(dir.path(), routine, RoutineEvent { key: key.into(), payload: key.into() }).unwrap();
    assert!(write(&r.id, "before") && write(&r.id, "one") && !write(&r.id, "one") && write(&r.id, "two"));
    assert!(write(&off.id, "off") && write("gone", "gone"));
    let out = dir.path().with_extension("backup");
    let packed = server::backup::backup(dir.path(), &out, server::backup::Seal::None).await.unwrap();
    std::fs::remove_file(&out).unwrap();
    assert!(packed.files > 0 && trigger_spool::waiting(dir.path()) == 5, "a backup leaves them where they are");

    let s = Server::start(dir.path()).await;
    assert_eq!(words(&s, &r.id, 3).await, [outside("before"), outside("one"), outside("two")], "what ran before does not run again");
    assert_eq!(trigger_spool::waiting(dir.path()), 0);
    let skipped = runs(&s, &off.id).await;
    assert!(skipped.len() == 1 && skipped[0].reason.as_deref().unwrap().contains("while the server did not run"), "{skipped:?}");
    let refused = |body: String| serde_json::from_str::<protocol::DoctorReport>(&body).unwrap().checks.into_iter().find(|c| c.id == "refused_events").unwrap().count;
    assert_eq!(refused(s.http("GET", "/api/doctor", None, &[]).await.1), 2);
    let (_, body) = s.http("POST", "/api/doctor/repair", Some(r#"{"checks":["refused_events"]}"#), &[]).await;
    assert_eq!(refused(body), 0);
    s.shutdown().await;
}
