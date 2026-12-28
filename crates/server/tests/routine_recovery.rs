//! A routine run that failed for a reason that passes on its own is taken up again once, a bot whose sign-in was
//! refused has its routine's times skipped and the person told once, and a pre-check skips an item with nothing new.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus};
use serde_json::json;
use std::time::Duration;

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

async fn until_ended(s: &Server, routine: &str, run: &str) -> RoutineRun {
    for _ in 0..3000 {
        if let Some(r) = runs(s, routine).await.into_iter().find(|r| r.id == run && r.status != RunStatus::Running) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

async fn made(s: &Server, bot: &str, prompt: &str, settings: serde_json::Value) -> Routine {
    let body = json!({ "name": "Kurtar", "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC", "settings": settings });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn run_by_hand(s: &Server, r: &Routine) -> RoutineRun {
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(s, &r.id, &run.id).await
}

#[tokio::test]
async fn an_overloaded_provider_is_tried_again_once_after_a_few_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let r = made(&s, &bot, "fail-saying: the provider is overloaded", json!({})).await;
    let failed = run_by_hand(&s, &r).await;
    assert_eq!(failed.status, RunStatus::Failed, "{failed:?}");
    // The time to try again is set just after the run ends.
    let mut at = failed.resume_at;
    for _ in 0..100 {
        if at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        at = runs(&s, &r.id).await.into_iter().find(|x| x.id == failed.id).and_then(|x| x.resume_at);
    }
    let at = at.expect("a time to try again");
    let now = server::now_ms();
    assert!(at > now + 4 * 60_000 && at <= now + 5 * 60_000, "{at} {now}");

    // At its time a run whose own prompt failed starts again with what it was given, fails the same way, and is not
    // set to go a third time.
    server::routine_retry::due(&s.app, at).await;
    let mut all = runs(&s, &r.id).await;
    for _ in 0..500 {
        if all.len() == 2 && all.iter().all(|x| x.status != RunStatus::Running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        all = runs(&s, &r.id).await;
    }
    assert_eq!(all.len(), 2, "{all:?}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let all = runs(&s, &r.id).await;
    assert!(all.iter().all(|x| x.status == RunStatus::Failed && x.resume_at.is_none()), "{all:?}");

    // A step after the prompt that fails the same way is taken up where it failed, in the same run.
    let body = json!({ "name": "Adım", "prompt": "Look", "schedule": { "type": "manual" }, "timezone": "UTC",
                       "steps": [{ "id": "x", "kind": "agent", "prompt": "fail-saying: 503 service unavailable" }] });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let stepped: Routine = serde_json::from_str(&body).unwrap();
    let failed = run_by_hand(&s, &stepped).await;
    let mut at = None;
    for _ in 0..100 {
        at = runs(&s, &stepped.id).await.into_iter().find(|x| x.id == failed.id).and_then(|x| x.resume_at);
        if at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    server::routine_retry::due(&s.app, at.expect("a time to try the step again")).await;
    let again = until_ended(&s, &stepped.id, &failed.id).await;
    assert_eq!(runs(&s, &stepped.id).await.len(), 1);
    let tries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_run_turns WHERE run = ?").bind(&failed.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!((again.status, tries), (RunStatus::Failed, 3), "the prompt once and the step twice: {again:?}");

    // An agent that was too slow to start did nothing yet, so it is tried again too.
    let slow = made(&s, &bot, "fail-saying: Fake did not get ready in time (it was starting up).", json!({})).await;
    let failed = run_by_hand(&s, &slow).await;
    let mut at = None;
    for _ in 0..100 {
        at = runs(&s, &slow.id).await.into_iter().find(|x| x.id == failed.id).and_then(|x| x.resume_at);
        if at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(at.is_some(), "a time to try the slow agent again");

    // A failure that does not pass on its own is not tried again.
    let r = made(&s, &bot, "fail", json!({})).await;
    assert_eq!(run_by_hand(&s, &r).await.resume_at, None);
    s.shutdown().await;
}

#[tokio::test]
async fn a_refused_sign_in_skips_the_routines_times_and_is_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let r = made(&s, &bot, "fail-saying: invalid api key", json!({ "runIn": "chat" })).await;
    let told = |texts: Vec<String>| texts.iter().filter(|t| t.contains("Kurtar") && t.contains("sign")).count();
    assert_eq!(run_by_hand(&s, &r).await.resume_at, None);
    let now = server::now_ms();
    // Noted just after the run ends.
    for _ in 0..100 {
        if server::routine_retry::signin_skip(&s.app, &r.id, now).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(server::routine_retry::signin_skip(&s.app, &r.id, now).await.is_some());
    assert!(server::routine_retry::signin_skip(&s.app, &r.id, now + 7 * 3_600_000).await.is_none());
    run_by_hand(&s, &r).await;
    let texts: Vec<String> = sqlx::query_scalar("SELECT text FROM messages").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(told(texts.clone()), 1, "{texts:?}");

    // A run that goes well clears it.
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"prompt":"all is well"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(run_by_hand(&s, &r).await.status, RunStatus::Done);
    // Cleared just after the run ends.
    for _ in 0..100 {
        if server::routine_retry::signin_skip(&s.app, &r.id, now).await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(server::routine_retry::signin_skip(&s.app, &r.id, now).await.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn the_pre_check_skips_an_item_with_nothing_new_and_lets_the_others_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let r = made(&s, &bot, "Summarise new mail.", json!({ "gate": true })).await;
    assert!(r.settings.gate);
    let why = server::routine_gate::skipped(&s.app, &r, "Re: the same thread, NOTHING-NEW").await;
    assert!(why.is_some_and(|w| w.contains("same as before")));
    assert_eq!(server::routine_gate::skipped(&s.app, &r, "A new order came in.").await, None);
    s.shutdown().await;
}

#[tokio::test]
async fn a_run_whose_agent_crashed_before_its_first_step_starts_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let r = made(&s, &bot, "fail-saying: The agent stopped unexpectedly: it crashed.", json!({})).await;
    let failed = run_by_hand(&s, &r).await;
    assert_eq!(failed.status, RunStatus::Failed, "{failed:?}");
    let mut at = None;
    for _ in 0..100 {
        at = runs(&s, &r.id).await.into_iter().find(|x| x.id == failed.id).and_then(|x| x.resume_at);
        if at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    server::routine_retry::due(&s.app, at.expect("a time to try again")).await;
    let mut all = vec![];
    for _ in 0..500 {
        all = runs(&s, &r.id).await;
        if all.len() == 2 && all.iter().all(|x| x.status != RunStatus::Running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(all.len(), 2, "{all:?}");
    // The second crashed as well, and is not set to go a third time. Unlike a busy provider, both count as failures of
    // the routine, whose times are spaced out when it goes on.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let all = runs(&s, &r.id).await;
    assert!(all.iter().all(|x| x.status == RunStatus::Failed && x.resume_at.is_none()), "{all:?}");
    let passing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_events WHERE routine = ? AND key LIKE 'passing:%'").bind(&r.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(passing, 0);
    s.shutdown().await;
}
