//! DİA's web service against a fake one: the sign-in it takes, the session kept between calls, and what is asked.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, State};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const KEY: &str = "dia-key-123456";
/// With letters no request header could carry.
const PASSWORD: &str = "şifre-ğüı-1";

#[derive(Default)]
struct Fake {
    /// What was asked: the server code and module, and the body.
    asked: Vec<(String, Value)>,
    /// How many sessions were given; only the last is taken.
    sessions: usize,
    /// Every session is refused.
    ends_all: bool,
    /// Signs in, and refuses all that is asked then.
    refuses_all: bool,
    /// The user has another password now; sessions given before live on.
    password_changed: bool,
    /// A sign-in is answered only after a while.
    slow: bool,
}

type Shared = Arc<Mutex<Fake>>;

/// Answers as DİA does: HTTP 200 whatever happened, with a code as text.
async fn api(State(f): State<Shared>, Path((server, module)): Path<(String, String)>, axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
    if body.get("login").is_some() && f.lock().unwrap().slow {
        f.lock().unwrap().asked.push(("slow".into(), Value::Null));
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    }
    let mut f = f.lock().unwrap();
    f.asked.push((format!("{server}/{module}"), body.clone()));
    let (service, asked) = body.as_object().unwrap().iter().next().unwrap();
    if service == "login" {
        if f.password_changed || asked["password"] != PASSWORD || asked["params"]["apikey"] != KEY {
            return axum::Json(json!({ "code": "401", "msg": "NOUSER" }));
        }
        f.sessions += 1;
        return axum::Json(json!({ "code": "200", "msg": format!("session-{}", f.sessions) }));
    }
    if f.ends_all || asked["session_id"] != format!("session-{}", f.sessions) {
        return axum::Json(json!({ "code": "401", "msg": "INVALID_SESSION" }));
    }
    if f.refuses_all {
        return axum::Json(json!({ "code": "403", "msg": "APIKEY_UNKNOWN" }));
    }
    axum::Json(match service.as_str() {
        "sis_yetkili_firma_donem_sube_depo" => json!({ "code": "200", "result": [{ "firmakodu": 34, "donemler": [{ "donemkodu": 2 }] }] }),
        "scf_carikart_listele" => json!({ "code": "200", "result": [{ "_key": "7", "unvan": "ACME LTD" }] }),
        "logout" => json!({ "code": "200", "msg": "" }),
        _ => json!({ "code": "500", "msg": format!("no such service for {}", asked["session_id"].as_str().unwrap()) }),
    })
}

async fn started(dir: &std::path::Path) -> (Server, Shared) {
    let s = Server::start(dir).await;
    let shared = Shared::default();
    let app = axum::Router::new().route("/{server}/{module}/json", axum::routing::post(api)).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    s.app.connections.set_dia_api(&format!("http://{}/{{server}}", listener.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (s, shared)
}

async fn connect(s: &Server, server: &str, password: Option<&str>) -> (u16, Value) {
    let mut headers = vec![json!({ "name": "Server", "value": server }), json!({ "name": "Username", "value": "ws" })];
    headers.extend(password.map(|p| json!({ "name": "Password", "value": p })));
    let body = json!({ "catalog": "dia", "token": KEY, "headers": headers }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    (status, serde_json::from_str(&text).unwrap())
}

/// What an agent of the person's first chat calls tools with.
async fn key_of(s: &Server) -> String {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() })
}

/// A tool of the connection called as the agent calls it: its answer, or the words of its refusal.
async fn call(s: &Server, key: &str, name: &str, args: Value) -> Result<Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let v: Value = reqwest::Client::new().post(format!("http://{}/mcp/c/dia", s.addr)).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{v}")).to_owned();
    if v["result"]["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap()) }
}

#[tokio::test]
async fn dia_wants_a_server_a_user_a_password_and_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f) = started(dir.path()).await;
    let (status, why) = connect(&s, "acme", None).await;
    assert!(status == 400 && why.to_string().contains("DİA password"), "{why}");
    let (status, made) = connect(&s, "attacker.example/x#", Some(PASSWORD)).await;
    assert!(status == 200 && made["status"] == "error" && made["error"].as_str().unwrap().contains("server code"), "{made}");
    assert!(f.lock().unwrap().asked.is_empty(), "nothing goes to a server that is not DİA's");
    let (_, made) = connect(&s, "acme", Some("wrong")).await;
    assert!(made["status"] == "error" && made["error"].as_str().unwrap().contains("NOUSER"), "{made}");

    // Signing in is not enough when nothing can be read.
    f.lock().unwrap().refuses_all = true;
    let (_, made) = connect(&s, "acme", Some(PASSWORD)).await;
    assert!(made["status"] == "error" && made["error"].as_str().unwrap().contains("APIKEY_UNKNOWN"), "{made}");
    f.lock().unwrap().refuses_all = false;

    let (_, made) = connect(&s, "[acme]", Some(PASSWORD)).await;
    assert_eq!(made["status"], "connected", "{made}");
    assert!(made["tools"].as_array().unwrap().iter().all(|t| t["reads"] == true), "{made}");
    assert!(!made.to_string().contains(PASSWORD), "{made}");
    let login = f.lock().unwrap().asked.iter().rfind(|(_, b)| b.get("login").is_some()).unwrap().clone();
    assert_eq!(login, ("acme/sis".to_owned(), json!({ "login": { "username": "ws", "password": PASSWORD, "params": { "apikey": KEY } } })));

    // A server that stops leaves no session open at DİA.
    let outs = || f.lock().unwrap().asked.iter().filter_map(|(_, b)| b.pointer("/logout/session_id")?.as_str().map(str::to_owned)).collect::<Vec<_>>();
    s.shutdown().await;
    let mut left = outs();
    left.sort();
    assert_eq!(left, ["session-1", "session-2"]);
}

#[tokio::test]
async fn dia_is_read_in_one_session_until_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f) = started(dir.path()).await;
    let (_, made) = connect(&s, "acme", Some(PASSWORD)).await;
    let key = key_of(&s).await;

    let companies = call(&s, &key, "list_companies", json!({})).await.unwrap();
    assert_eq!(companies["result"][0]["firmakodu"], 34);
    let list = json!({ "service": "scf_carikart_listele", "company": 34, "limit": 1 });
    let rows = call(&s, &key, "list_records", list.clone()).await.unwrap();
    assert!(rows["result"][0]["unvan"] == "ACME LTD" && rows["note"].as_str().unwrap().contains("offset"), "{rows}");
    assert_eq!(f.lock().unwrap().sessions, 1, "one sign-in for all of them");
    let last = f.lock().unwrap().asked.last().unwrap().clone();
    assert_eq!(last, ("acme/scf".to_owned(), json!({ "scf_carikart_listele": { "session_id": "session-1", "firma_kodu": 34, "limit": 1, "offset": 0 } })));

    // The session ended at DİA: calls made at once share the new one.
    f.lock().unwrap().sessions = 5;
    let (a, b) = tokio::join!(call(&s, &key, "list_records", list.clone()), call(&s, &key, "list_records", list.clone()));
    assert!(a.is_ok() && b.is_ok(), "{a:?} {b:?}");
    assert_eq!(f.lock().unwrap().sessions, 6);

    let refused = call(&s, &key, "get_record", json!({ "service": "scf_fatura_getir", "company": 34, "key": 1 })).await.unwrap_err();
    assert!(refused.contains("no such service for [secret]"), "{refused}");
    let before = f.lock().unwrap().asked.len();
    assert!(call(&s, &key, "list_records", json!({ "service": "scf_carikart_sil", "company": 34 })).await.is_err());
    assert_eq!(f.lock().unwrap().asked.len(), before, "a service that changes something is not called");

    // Ended again right after the sign-in, it is told rather than tried without end.
    f.lock().unwrap().ends_all = true;
    let refused = call(&s, &key, "list_records", list).await.unwrap_err();
    assert!(refused.contains("same DİA user"), "{refused}");
    assert_eq!(f.lock().unwrap().sessions, 7);

    let (status, _) = s.http("DELETE", &format!("/api/connections/{}", made["id"].as_str().unwrap()), None, &[]).await;
    assert!(status < 300, "{status}");
    assert_eq!(f.lock().unwrap().asked.last().unwrap().1, json!({ "logout": { "session_id": "session-7" } }));
    s.shutdown().await;
}

#[tokio::test]
async fn a_password_changed_at_dia_is_tried_once_and_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f) = started(dir.path()).await;
    let (_, made) = connect(&s, "acme", Some(PASSWORD)).await;
    let (id, key) = (made["id"].as_str().unwrap().to_owned(), key_of(&s).await);
    let shown = async || {
        let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
        serde_json::from_str::<Value>(&text).unwrap()["connections"][0].clone()
    };
    let logins = || f.lock().unwrap().asked.iter().filter(|(_, b)| b.get("login").is_some()).count();
    let refresh = async || s.http("POST", &format!("/api/connections/{id}/refresh"), None, &[]).await;

    // The session lives on after the change, and would say that all is well.
    f.lock().unwrap().password_changed = true;
    assert!(call(&s, &key, "list_companies", json!({})).await.is_ok());
    refresh().await;
    let now = shown().await;
    assert!(now["status"] == "error" && now["error"].as_str().unwrap().contains("NOUSER"), "{now}");
    f.lock().unwrap().password_changed = false;
    refresh().await;
    assert_eq!(shown().await["status"], "connected");

    // Changed again, with the session ended: calls made at once try it one time, and those after it not at all.
    f.lock().unwrap().password_changed = true;
    f.lock().unwrap().sessions = 9;
    let before = logins();
    let one = || call(&s, &key, "list_companies", json!({}));
    let (a, b, c) = tokio::join!(one(), one(), one());
    assert!(a.is_err() && b.is_err() && c.is_err(), "{a:?} {b:?} {c:?}");
    assert!(one().await.is_err());
    assert_eq!(logins(), before + 1);
    let now = shown().await;
    assert!(now["status"] == "error" && now["error"].as_str().unwrap().contains("NOUSER"), "{now}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_connection_removed_during_a_sign_in_leaves_no_session_open() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f) = started(dir.path()).await;
    let (_, made) = connect(&s, "acme", Some(PASSWORD)).await;
    let key = key_of(&s).await;
    f.lock().unwrap().sessions = 5;
    f.lock().unwrap().slow = true;
    let remove = async {
        while !f.lock().unwrap().asked.iter().any(|(at, _)| at == "slow") {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        s.http("DELETE", &format!("/api/connections/{}", made["id"].as_str().unwrap()), None, &[]).await
    };
    let (said, (status, _)) = tokio::join!(call(&s, &key, "list_companies", json!({})), remove);
    assert!(status < 300 && said.unwrap_err().contains("removed"));
    let left = |id: &str| f.lock().unwrap().asked.iter().any(|(_, b)| b.pointer("/logout/session_id").is_some_and(|s| s == id));
    assert!(left("session-6"), "{:?}", f.lock().unwrap().asked);
    s.shutdown().await;
}
