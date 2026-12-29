//! Signing a connection in with a code entered at the service, against a fake one: nothing comes back to the server's
//! address, the code is shown only to the connection's person, and the tokens never leave the server.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use common::*;
use protocol::{ByCode, CodeSignIn, CodeState, ConnectionStatus};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Fake {
    base: String,
    /// What the token endpoint says to a code, the next first; the last stays.
    answers: Vec<&'static str>,
    /// What the endpoint that gives codes refuses with.
    refuses: Option<&'static str>,
    asked: Vec<HashMap<String, String>>,
    begun: Vec<HashMap<String, String>>,
    registered: Vec<Value>,
    revoked: usize,
}

type Shared = Arc<Mutex<Fake>>;

async fn mcp(State(f): State<Shared>, headers: HeaderMap, axum::Json(v): axum::Json<Value>) -> Response {
    let base = f.lock().unwrap().base.clone();
    if headers.get("authorization").and_then(|h| h.to_str().ok()) != Some("Bearer code-token-0001") {
        let ask = format!("Bearer resource_metadata=\"{base}/prm\"");
        return (StatusCode::UNAUTHORIZED, [("www-authenticate", ask)]).into_response();
    }
    let result = match v["method"].as_str().unwrap() {
        "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "fake", "version": "1" } }),
        "tools/list" => json!({ "tools": [{ "name": "echo", "description": "Says it back", "inputSchema": { "type": "object" } }] }),
        _ => return StatusCode::ACCEPTED.into_response(),
    };
    axum::Json(json!({ "jsonrpc": "2.0", "id": v["id"], "result": result })).into_response()
}

async fn metadata(State(f): State<Shared>) -> axum::Json<Value> {
    let base = f.lock().unwrap().base.clone();
    axum::Json(json!({
        "issuer": base,
        "token_endpoint": format!("{base}/token"),
        "device_authorization_endpoint": format!("{base}/device"),
        "registration_endpoint": format!("{base}/register"),
        "revocation_endpoint": format!("{base}/revoke"),
    }))
}

async fn device(State(f): State<Shared>, axum::Form(form): axum::Form<HashMap<String, String>>) -> axum::Json<Value> {
    let mut fake = f.lock().unwrap();
    fake.begun.push(form);
    if let Some(e) = fake.refuses {
        return axum::Json(json!({ "error": e }));
    }
    let n = fake.begun.len();
    axum::Json(json!({ "device_code": format!("held-by-server-{n}"), "user_code": format!("WXYZ-{n}"), "verification_uri": format!("{}/enter", fake.base), "expires_in": 60, "interval": 1 }))
}

/// Refuses as GitHub does: with 200 and the reason in the body.
async fn token(State(f): State<Shared>, axum::Form(form): axum::Form<HashMap<String, String>>) -> axum::Json<Value> {
    let mut fake = f.lock().unwrap();
    fake.asked.push(form);
    let answer = if fake.answers.len() > 1 { fake.answers.remove(0) } else { fake.answers[0] };
    axum::Json(match answer {
        "ok" => json!({ "access_token": "code-token-0001", "token_type": "bearer", "scope": "tools" }),
        "short" => json!({ "access_token": "code-token-0001", "token_type": "bearer", "scope": "tools", "expires_in": 1, "refresh_token": "renews-it" }),
        e => json!({ "error": e }),
    })
}

async fn fake() -> (Shared, String) {
    let shared: Shared = Default::default();
    let app = axum::Router::new()
        .route("/mcp", post(mcp))
        .route("/prm", get(|State(f): State<Shared>| async move {
            let base = f.lock().unwrap().base.clone();
            axum::Json(json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base], "scopes_supported": ["tools"] }))
        }))
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/device", post(device))
        .route("/token", post(token))
        .route("/register", post(|State(f): State<Shared>, axum::Json(v): axum::Json<Value>| async move {
            f.lock().unwrap().registered.push(v);
            axum::Json(json!({ "client_id": "registered-here" }))
        }))
        .route("/revoke", post(|State(f): State<Shared>| async move { f.lock().unwrap().revoked += 1 }))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    shared.lock().unwrap().base = base.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (shared, base)
}

async fn made(s: &Server, body: Value) -> protocol::Connection {
    let (status, text) = s.http("POST", "/api/connections", Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn code(s: &Server, method: &str, id: &str) -> (u16, String) {
    s.http(method, &format!("/api/connections/{id}/signin/code"), None, &[]).await
}

async fn ends(s: &Server, id: &str) -> CodeSignIn {
    for _ in 0..200 {
        let now: CodeSignIn = serde_json::from_str(&code(s, "GET", id).await.1).unwrap();
        if now.state != CodeState::Waiting {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the sign-in did not end");
}

async fn listed(s: &Server) -> (Vec<protocol::Connection>, String) {
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    (serde_json::from_str::<protocol::Connections>(&text).unwrap().connections, text)
}

#[tokio::test]
async fn a_code_entered_at_the_service_signs_the_connection_in_without_a_secret() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().answers = vec!["authorization_pending", "ok"];
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth", "clientId": "own-app" })).await;

    let (status, text) = code(&s, "POST", &c.id).await;
    assert_eq!(status, 200, "{text}");
    let begun: CodeSignIn = serde_json::from_str(&text).unwrap();
    assert_eq!((begun.state, begun.code.as_deref(), begun.url), (CodeState::Waiting, Some("WXYZ-1"), Some(format!("{base}/enter"))));
    assert!(begun.expires_at.is_some() && !text.contains("held-by-server"), "{text}");

    let end = ends(&s, &c.id).await;
    assert_eq!(end, CodeSignIn { state: CodeState::Done, ..Default::default() });
    let (all, text) = listed(&s).await;
    assert_eq!((all[0].status, all[0].by_code, all[0].tools.len()), (ConnectionStatus::Connected, ByCode::Offered, 1), "{text}");
    assert!(!text.contains("code-token-0001"), "{text}");
    {
        let fake = f.lock().unwrap();
        assert_eq!((fake.begun[0]["client_id"].as_str(), fake.begun[0]["scope"].as_str()), ("own-app", "tools"));
        assert_eq!((fake.asked.len(), fake.asked[1]["device_code"].as_str()), (2, "held-by-server-1"));
        assert!(!fake.asked[1].contains_key("client_secret"));
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_sign_in_made_with_a_code_renews_without_a_secret() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().answers = vec!["short", "ok"];
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth", "clientId": "own-app" })).await;
    assert_eq!(code(&s, "POST", &c.id).await.0, 200);
    assert_eq!(ends(&s, &c.id).await.state, CodeState::Done);
    let (status, text) = s.http("POST", &format!("/api/connections/{}/refresh", c.id), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(serde_json::from_str::<protocol::Connection>(&text).unwrap().status, ConnectionStatus::Connected);
    {
        let fake = f.lock().unwrap();
        let renewal = fake.asked.iter().find(|a| a["grant_type"] == "refresh_token").unwrap();
        assert_eq!((renewal["client_id"].as_str(), renewal["refresh_token"].as_str()), ("own-app", "renews-it"));
        assert!(!renewal.contains_key("client_secret"));
    }
    s.shutdown().await;
}

#[tokio::test]
async fn an_app_that_registers_itself_does_so_for_codes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().answers = vec!["ok"];
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth" })).await;
    assert_eq!(code(&s, "POST", &c.id).await.0, 200);
    assert_eq!(ends(&s, &c.id).await.state, CodeState::Done);
    {
        let fake = f.lock().unwrap();
        assert_eq!(fake.registered.len(), 1);
        assert_eq!(fake.registered[0]["grant_types"][0], "urn:ietf:params:oauth:grant-type:device_code");
        assert_eq!(fake.registered[0]["redirect_uris"], json!([]));
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_refusal_says_what_to_do_and_leaves_the_connection_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "name": "Forge", "auth": "oauth", "clientId": "own-app" })).await;

    f.lock().unwrap().refuses = Some("device_flow_disabled");
    let (status, text) = code(&s, "POST", &c.id).await;
    assert!(status == 400 && text.contains("Enable Device Flow") && text.contains("Forge"), "{status} {text}");
    f.lock().unwrap().refuses = Some("Not Found");
    let (_, text) = code(&s, "POST", &c.id).await;
    assert!(text.contains("does not know this client ID"), "{text}");
    f.lock().unwrap().refuses = None;

    // Signed in once, a sign-in that is turned down later takes nothing from it.
    f.lock().unwrap().answers = vec!["ok"];
    assert_eq!(code(&s, "POST", &c.id).await.0, 200);
    assert_eq!(ends(&s, &c.id).await.state, CodeState::Done);
    for (answer, words) in [("access_denied", "turned down at Forge"), ("expired_token", "not entered in time")] {
        f.lock().unwrap().answers = vec![answer];
        assert_eq!(code(&s, "POST", &c.id).await.0, 200);
        let end = ends(&s, &c.id).await;
        assert!(end.state == CodeState::Failed && end.error.as_deref().unwrap().contains(words), "{end:?}");
        assert_eq!(end.code, None);
    }
    assert_eq!(listed(&s).await.0[0].status, ConnectionStatus::Connected);
    s.shutdown().await;
}

#[tokio::test]
async fn a_sign_in_given_up_is_not_asked_for_again_and_no_one_else_sees_its_code() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().answers = vec!["authorization_pending"];
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth", "clientId": "own-app" })).await;
    assert_eq!(code(&s, "POST", &c.id).await.0, 200);

    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = <sha2::Sha256 as sha2::Digest>::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let ada = [("Authorization", "Bearer d-ada.ada-secret")];
    assert_eq!(s.http("GET", "/api/connections", None, &ada).await.0, 200, "Ada is signed in");
    for method in ["GET", "POST", "DELETE"] {
        assert_eq!(s.http(method, &format!("/api/connections/{}/signin/code", c.id), None, &ada).await.0, 404, "{method}");
    }

    // A newer one takes the place of the first, whose code stops being asked for.
    let (_, text) = code(&s, "POST", &c.id).await;
    assert!(text.contains("WXYZ-2"), "{text}");
    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert!(f.lock().unwrap().asked.iter().all(|a| a["device_code"] == "held-by-server-2"));
    assert_eq!(code(&s, "DELETE", &c.id).await.0, 204);
    let asked = f.lock().unwrap().asked.len();
    assert!(asked >= 1);
    assert_eq!(serde_json::from_str::<CodeSignIn>(&code(&s, "GET", &c.id).await.1).unwrap().state, CodeState::None);
    f.lock().unwrap().answers = vec!["ok"];
    tokio::time::sleep(Duration::from_millis(1300)).await;
    assert_eq!(f.lock().unwrap().asked.len(), asked);
    assert_eq!(listed(&s).await.0[0].status, ConnectionStatus::SignedOut);
    s.shutdown().await;
}
