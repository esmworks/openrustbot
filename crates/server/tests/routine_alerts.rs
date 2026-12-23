//! A routine's run keeps its open alerts as one keyed list: a key kept stays one line, one left out is resolved, the
//! person sees them on Today, and only a routine's run may set them.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn a_runs_alerts_replace_the_list_and_show_on_today() {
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
    let today = async || {
        let (_, body) = s.http("GET", "/api/today", None, &[]).await;
        serde_json::from_str::<protocol::Today>(&body).unwrap().alerts
    };

    let (failed, said) = call("routine_create", json!({ "name": "Siparişler", "prompt": "slowest say \"bakıldı\"", "schedule": { "type": "manual" } })).await;
    assert!(!failed, "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    // Outside a run, nothing is kept.
    let (failed, said) = call("routine_alerts", json!({ "alerts": [{ "key": "PO-1", "title": "Geç" }] })).await;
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
    let soon = jiff::Timestamp::from_millisecond(server::now_ms() + 3_600_000).unwrap().to_string();
    let (failed, said) = call("routine_alerts", json!({ "alerts": [
        { "key": "PO-1", "title": "PO-1 gecikti", "due": soon, "detail": "Cevap hazır", "source": "Ayşe'nin maili" },
        { "key": "PO-2", "title": "PO-2 bekliyor", "due": "2099-01-01" },
    ] })).await;
    assert!(!failed && said.contains("2 open alert") && said.contains("1 told"), "{said}");
    let alerts = today().await;
    assert_eq!(alerts.iter().map(|a| (a.key.as_str(), a.routine_name.as_str())).collect::<Vec<_>>(), [("PO-1", "Siparişler"), ("PO-2", "Siparişler")]);
    let since = alerts[0].since;

    // The same key stays one line, its first time kept, and so is what a run leaves out of it; one left out is resolved
    // and named, as the run may have set it before its agent let go of it; a matter told once is not again.
    let (failed, said) = call("routine_alerts", json!({ "alerts": [{ "key": "PO-1", "title": "PO-1 hâlâ gecikti" }] })).await;
    assert!(!failed && said.contains("1 open alert") && said.contains("1 resolved") && said.contains("PO-2: PO-2 bekliyor") && !said.contains("told"), "{said}");
    let alerts = today().await;
    assert_eq!(alerts.len(), 1);
    assert_eq!((alerts[0].title.as_str(), alerts[0].since), ("PO-1 hâlâ gecikti", since));
    assert_eq!((alerts[0].detail.as_deref(), alerts[0].source.as_deref(), alerts[0].due.is_some()), (Some("Cevap hazır"), Some("Ayşe'nin maili"), true));
    let (failed, said) = call("routine_alerts", json!({ "alerts": [{ "key": "PO-1", "title": "PO-1 hâlâ gecikti", "due": "", "detail": "" }] })).await;
    assert!(!failed, "{said}");
    let alerts = today().await;
    assert_eq!((alerts[0].detail.as_deref(), alerts[0].source.as_deref(), alerts[0].due), (None, Some("Ayşe'nin maili"), None), "given empty, it is cleared");

    // Put off by the person, it is off Today till their next morning; the run is told, and does not tell of it anew.
    let later = format!("/api/routines/{id}/alerts/later");
    assert_eq!(s.http("POST", &later, Some(&json!({ "key": "PO-1" }).to_string()), &[]).await.0, 204);
    assert_eq!(s.http("POST", &later, Some(&json!({ "key": "PO-9" }).to_string()), &[]).await.0, 404);
    assert!(today().await.is_empty());
    let (failed, said) = call("routine_alerts", json!({ "alerts": [{ "key": "PO-1", "title": "PO-1 hâlâ gecikti", "due": soon }] })).await;
    assert!(!failed && !said.contains("told"), "{said}");
    assert!(today().await.is_empty(), "a run that keeps it does not bring it back");
    {
        use sqlx::Connection;
        let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routine_alerts SET snoozed_until = 1").execute(&mut db).await.unwrap();
    }
    assert_eq!(today().await.len(), 1);

    // A routine switched off has no run left to resolve them, so they leave the Today page; on again, they are back.
    let on = |on: bool| json!({ "enabled": on }).to_string();
    assert_eq!(s.http("PATCH", &format!("/api/routines/{id}"), Some(&on(false)), &[]).await.0, 200);
    assert!(today().await.is_empty());
    assert_eq!(s.http("PATCH", &format!("/api/routines/{id}"), Some(&on(true)), &[]).await.0, 200);
    assert_eq!(today().await.len(), 1);

    // One that switches itself off as its work is done resolves them.
    let (failed, said) = call("routine_finish", json!({ "reason": "Sipariş geldi." })).await;
    assert!(!failed, "{said}");
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_alerts WHERE routine = ?").bind(&id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, 0);
    assert_eq!(s.http("PATCH", &format!("/api/routines/{id}"), Some(&on(true)), &[]).await.0, 200);
    assert!(today().await.is_empty());

    // An empty list resolves them all.
    let (failed, said) = call("routine_alerts", json!({ "alerts": [] })).await;
    assert!(!failed, "{said}");
    assert!(today().await.is_empty());
    s.shutdown().await;
}
