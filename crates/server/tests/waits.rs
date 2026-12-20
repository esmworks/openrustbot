//! Waits: work a bot leaves open for something outside the turn, told to each run of its routines until it closes it.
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

async fn run_once(s: &Server, routine: &str) -> Vec<String> {
    let (status, body) = s.http("POST", &format!("/api/routines/{routine}/run"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    let ended = until_ended(s, routine, &run.id).await;
    assert_eq!(ended.status, RunStatus::Done, "{ended:?}");
    sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at")
        .bind(ended.chat.unwrap())
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_wait_is_told_to_the_routine_runs_until_the_bot_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "deploy the site and tell me when it is up").await;
    feed.until_bot_message().await;

    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = |tool: &'static str, args: Value| {
        let (s, key) = (&s, key.clone());
        async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
            let auth = format!("Bearer {key}");
            let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
            let v: Value = serde_json::from_str(&text).unwrap();
            (v.pointer("/result/isError").and_then(Value::as_bool).unwrap_or(false), v.pointer("/result/content/0/text").and_then(Value::as_str).unwrap_or_default().to_owned())
        }
    };
    let (failed, why) = call("await_event", json!({ "note": "x" })).await;
    assert!(failed && why.contains("no routine"), "with no routine to tell, no wait is opened: {why}");
    let made = |name: &str, settings: Value| {
        let body = json!({ "name": name, "prompt": "Look at what is going on.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings }).to_string();
        let (s, path) = (&s, format!("/api/bots/{}/routines", row.bot.id));
        async move {
            let (status, made) = s.http("POST", &path, Some(&body), &[]).await;
            assert_eq!(status, 200, "{made}");
            serde_json::from_str::<Routine>(&made).unwrap()
        }
    };
    // A run whose answer goes on into the next run's words would carry the person's request there.
    let carried = made("Carry", json!({ "carryReport": true })).await;
    let (failed, why) = call("await_event", json!({ "note": "x" })).await;
    assert!(failed && why.contains("no routine"), "{why}");
    let routine = made("Check", json!({})).await;
    let (failed, why) = call("await_event", json!({ "note": "x", "routine": "not-mine" })).await;
    assert!(failed && why.contains("not one of your routines"), "{why}");
    let (failed, why) = call("await_event", json!({ "note": "x", "routine": carried.id })).await;
    assert!(failed && why.contains("not told of waits"), "{why}");
    let (failed, opened) = call("await_event", json!({ "note": "the deploy to finish, then check the site answers" })).await;
    assert!(!failed, "{opened}");
    let (_, listed) = call("list_waits", json!({})).await;
    assert!(listed.contains("deploy the site and tell me when it is up") && listed.contains("the deploy to finish"), "{listed}");
    let wait: String = serde_json::from_str::<Value>(listed.lines().next().unwrap()).unwrap()["id"].as_str().unwrap().to_owned();
    // Another person the bot is shared with sees none of it and cannot close it.
    let other = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: "someone-else".into() });
    let as_other = |tool: &'static str, args: Value| {
        let (s, key) = (&s, other.clone());
        async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
            let auth = format!("Bearer {key}");
            let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
            let v: Value = serde_json::from_str(&text).unwrap();
            v.pointer("/result/content/0/text").and_then(Value::as_str).unwrap_or_default().to_owned()
        }
    };
    assert_eq!(as_other("list_waits", json!({})).await, "You have no open waits.");
    assert!(as_other("await_event", json!({ "note": "x" })).await.contains("no routine"), "someone with no routine here opens none");
    as_other("close_wait", json!({ "wait": wait })).await;
    assert!(call("list_waits", json!({})).await.1.contains(&wait), "the owner's wait stays");

    let said = run_once(&s, &carried.id).await;
    assert!(!said.iter().any(|t| t.contains("<wait id=")), "a run whose answer is carried on is not told: {said:?}");
    let said = run_once(&s, &routine.id).await;
    let told = said.last().unwrap();
    assert!(told.contains(&format!("<wait id=\"{wait}\">")) && told.contains("Waiting for: the deploy to finish"), "{told}");
    assert!(told.contains("Request: deploy the site and tell me when it is up"), "{told}");
    let (_, listed) = call("list_waits", json!({})).await;
    assert!(!listed.contains("\"lastSeenByRunAt\":null"), "a run saw it: {listed}");

    let (failed, closed) = call("close_wait", json!({ "wait": wait })).await;
    assert!(!failed, "{closed}");
    assert!(call("close_wait", json!({ "wait": wait })).await.0, "a wait closes once");
    assert_eq!(call("list_waits", json!({})).await.1, "You have no open waits.");
    let said = run_once(&s, &routine.id).await;
    assert!(!said.last().unwrap().contains("<wait id="), "a closed wait is told no more: {said:?}");
    s.shutdown().await;
}
