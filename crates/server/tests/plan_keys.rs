//! The plan of a person's own provider key: OpenCode Go asked at the address beside its API with the person's key,
//! its three meters kept as that person's plan, and the plan sent to that person alone.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use common::*;
use protocol::ServerMsg;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

async fn fake_go(answer: Value, status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(vec![]));
    let seen = asked.clone();
    let router = Router::new().route(
        "/go/v1/usage",
        get(move |headers: HeaderMap| {
            let (seen, answer) = (seen.clone(), answer.clone());
            async move {
                seen.lock().unwrap().push(headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned());
                (axum::http::StatusCode::from_u16(status).unwrap(), Json(answer))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}/go/openai/v1"), asked)
}

async fn give_key(s: &Server, base: &str) -> String {
    let owner = s.app.owner.id.clone();
    let sealed = s.app.secrets.seal("go-key", &server::secrets::provider_bound(&owner, "opencode-go"));
    s.app.hub.put_provider_key(&owner, "opencode-go", &sealed, Some(base)).await.unwrap();
    owner
}

/// The plan kept for `account` once it is heard, waiting a little for the task that asks.
async fn plan_of(s: &Server, account: &str) -> Option<protocol::plan::PlanUsage> {
    for _ in 0..50 {
        if let Some((_, plan)) = s.app.plan.all().into_iter().find(|(a, _)| a == account) {
            return Some(plan);
        }
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    None
}

#[tokio::test]
async fn an_opencode_go_keys_usage_is_its_persons_plan_and_sent_to_them_alone() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let answer = json!({ "usage": {
        "rolling": { "status": "ok", "percent": 30, "resetsAt": "2099-11-21T15:00:00.000Z" },
        "weekly": { "status": "ok", "percent": 64, "resetsAt": "2099-11-23T00:00:00.000Z" },
        "monthly": { "status": "ok", "percent": 50, "resetsAt": "2099-12-01T00:00:00.000Z" }
    } });
    let (base, asked) = fake_go(answer, 200).await;
    let owner = give_key(&s, &base).await;

    s.app.plan.refresh_opencode_go(&s.app, &owner);
    let account = protocol::plan::opencode_go_plan(&owner);
    let plan = plan_of(&s, &account).await.expect("the plan is heard");
    assert_eq!(asked.lock().unwrap().as_slice(), ["Bearer go-key"], "asked once, with the person's key");
    let kinds: Vec<_> = plan.windows.iter().map(|w| (w.kind.as_str(), w.percent())).collect();
    assert_eq!(kinds, [("five_hour", 30), ("seven_day", 64), ("month", 50)]);
    assert_eq!(plan.headline(0).map(|w| w.kind.as_str()), Some("seven_day"));

    // Asked lately, it is not asked again.
    s.app.plan.refresh_opencode_go(&s.app, &owner);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(asked.lock().unwrap().len(), 1);

    let msg = ServerMsg::Plan { account, plan };
    assert!(s.app.hub.shows(&owner, &msg));
    assert!(!s.app.hub.shows("someone-else", &msg), "another person's key's plan is not theirs to see");
    let codex = ServerMsg::Plan { account: protocol::plan::CODEX_PLAN.into(), plan: Default::default() };
    assert!(s.app.hub.shows("someone-else", &codex), "the bots' login's plan goes to everyone");
}

#[tokio::test]
async fn a_key_without_a_go_subscription_has_no_plan() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let refused = json!({ "type": "error", "error": { "type": "EntitlementError", "message": "OpenCode Go subscription required." } });
    let (base, asked) = fake_go(refused, 403).await;
    let owner = give_key(&s, &base).await;
    s.app.plan.refresh_opencode_go(&s.app, &owner);
    for _ in 0..50 {
        if !asked.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert!(s.app.plan.all().iter().all(|(a, _)| *a != protocol::plan::opencode_go_plan(&owner)));
}

#[tokio::test]
async fn a_plan_that_cannot_be_read_says_why_and_is_not_taken_for_a_plan() {
    for (status, why) in [(429, "busy"), (500, "failed")] {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let (base, _) = fake_go(json!({}), status).await;
        let owner = give_key(&s, &base).await;
        let account = protocol::plan::opencode_go_plan(&owner);
        s.app.plan.refresh_opencode_go(&s.app, &owner);
        let told = plan_of(&s, &account).await.expect("the failure is told");
        assert_eq!((told.unread.as_deref(), told.windows.len()), (Some(why), 0));
        // What asks whether the account has a plan hears of none: its turns are not counted as paid by one.
        assert!(s.app.plan.of(&account).is_none());

        // A plan heard after all takes the failure away.
        let window = engine::plan::PlanWindow { kind: "five_hour".into(), label: None, used: Some(0.2), resets_at: None };
        s.app.plan.take(&s.app, &account, vec![window], false);
        let told = plan_of(&s, &account).await.unwrap();
        assert_eq!((told.unread, told.windows.len()), (None, 1));
    }
    // An address where nothing listens.
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let owner = give_key(&s, "http://127.0.0.1:1/go/openai/v1").await;
    s.app.plan.refresh_opencode_go(&s.app, &owner);
    let told = plan_of(&s, &protocol::plan::opencode_go_plan(&owner)).await.expect("the failure is told");
    assert_eq!(told.unread.as_deref(), Some("unreachable"));
}
