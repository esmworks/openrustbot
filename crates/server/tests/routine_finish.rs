//! A routine's run switches its routine off once its work is done; nothing else may, and the person is told why.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn a_run_switches_its_routine_off_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = async |tool: &str, args: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    };
    let schedule = json!({ "type": "daily", "time": "09:00" });
    let (failed, said) = call("routine_create", json!({ "name": "Kargo", "prompt": "slowest say \"bakıldı\"", "schedule": schedule })).await;
    assert!(!failed, "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (failed, said) = call("routine_finish", json!({ "reason": "Kargo geldi." })).await;
    assert!(failed && said.contains("not answering a routine's run"), "{said}");

    s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
    for _ in 0..500 {
        let turn = s.app.hub.running_turn(&chat).await;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(&turn).fetch_one(&s.app.hub.read).await.unwrap();
        if taken {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (failed, said) = call("routine_finish", json!({ "reason": "Kargo geldi." })).await;
    assert!(!failed, "{said}");
    let (_, routine) = server::routines::get(&s.app, &id).await.unwrap().unwrap();
    assert!(!routine.enabled && routine.next_run_at.is_none(), "{routine:?}");
    let told: String = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system' ORDER BY created_at DESC LIMIT 1")
        .bind(&routine.chat)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert!(told.contains("Kargo") && told.contains("Kargo geldi."), "{told}");
    // The run's own end does not switch it back on, nor give it a next time.
    for _ in 0..600 {
        let going: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_runs WHERE routine = ? AND status = 'running')").bind(&id).fetch_one(&s.app.hub.read).await.unwrap();
        if !going {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let going: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_runs WHERE routine = ? AND status = 'running')").bind(&id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!going, "the run ended");
    let (_, routine) = server::routines::get(&s.app, &id).await.unwrap().unwrap();
    assert!(!routine.enabled && routine.next_run_at.is_none(), "{routine:?}");
    s.shutdown().await;
}
