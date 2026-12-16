//! OpenAPI documents in the vault, against a fake API: the person adds a document by its address with a key, a bot
//! lists its operations and calls one by id; the request goes to the API's own address with the key, which never
//! comes back to the bot, and a change asks the person first.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, Uri};
use axum::routing::get;
use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    /// Method, path with query, Authorization and body of each API request.
    seen: Vec<(String, String, Option<String>, String)>,
}

type Shared = Arc<Mutex<Fake>>;

const SPEC: &str = r##"{
    "openapi": "3.0.0", "info": { "title": "Pet store" }, "servers": [{ "url": "/v1" }],
    "paths": {
        "/pets/{id}": { "get": { "operationId": "getPet", "summary": "One pet", "parameters": [
            { "name": "id", "in": "path", "schema": { "type": "string" } }, { "name": "fields", "in": "query" } ] } },
        "/pets": { "post": { "operationId": "addPet", "summary": "Add a pet",
            "requestBody": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Pet" } } } } } }
    },
    "components": { "schemas": { "Pet": { "type": "object", "properties": { "name": { "type": "string" } } } } }
}"##;

async fn api(State(f): State<Shared>, method: axum::http::Method, uri: Uri, headers: HeaderMap, body: String) -> axum::Json<Value> {
    let auth = headers.get("authorization").and_then(|h| h.to_str().ok()).map(str::to_owned);
    f.lock().unwrap().seen.push((method.to_string(), uri.to_string(), auth.clone(), body));
    axum::Json(json!({ "youSent": auth }))
}

async fn fake() -> (Shared, String) {
    let shared: Shared = Default::default();
    let app = axum::Router::new()
        .route("/openapi.json", get(|| async { SPEC }))
        .route("/v1/pets", axum::routing::post(api))
        .route("/v1/pets/{id}", get(|State(f): State<Shared>, Path(_id): Path<String>, m, u, h, b| api(State(f), m, u, h, b)))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (shared, base)
}

fn call_tool(s: &Server, key: &str, name: &str, args: Value) -> tokio::task::JoinHandle<Value> {
    let url = format!("http://{}/mcp", s.addr);
    let key = key.to_owned();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    tokio::spawn(async move {
        let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
        if v["result"]["isError"] == true {
            return json!({ "error": text });
        }
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    })
}

async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn press(s: &Server, card: &Card, value: &str) {
    let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

#[tokio::test]
async fn a_bot_calls_an_apis_operations_by_name_with_the_persons_key() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    let new_key = json!({ "name": "pets", "origin": base, "secret": "sk-live-SECRET-0042" }).to_string();
    assert_eq!(s.http("POST", "/api/vault/keys", Some(&new_key), &[]).await.0, 200);
    let elsewhere = json!({ "name": "other", "origin": "https://api.other.example.com", "secret": "x-SECRET" }).to_string();
    assert_eq!(s.http("POST", "/api/vault/keys", Some(&elsewhere), &[]).await.0, 200);

    // A key kept for another address is not sent to this API; a page that is no document is refused.
    let add = |name: &str, key: &str| json!({ "name": name, "specUrl": format!("{base}/openapi.json"), "key": key }).to_string();
    let (status, text) = s.http("POST", "/api/vault/apis", Some(&add("pets", "other")), &[]).await;
    assert_ne!(status, 200, "{text}");
    let pasted = json!({ "name": "bad", "spec": "<html>", "baseUrl": base }).to_string();
    assert_ne!(s.http("POST", "/api/vault/apis", Some(&pasted), &[]).await.0, 200);

    // Read from its address, the server's relative address taken against it.
    let (status, text) = s.http("POST", "/api/vault/apis", Some(&add("Pets", "pets")), &[]).await;
    assert_eq!(status, 200, "{text}");
    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((doc["name"].as_str(), doc["operations"].as_u64(), doc["baseUrl"].as_str()), (Some("pets"), Some(2), Some(format!("{base}/v1").as_str())));
    assert_ne!(s.http("POST", "/api/vault/apis", Some(&add("pets", "pets")), &[]).await.0, 200, "the name is taken");

    let listed = call_tool(&s, &key, "api_operations", json!({})).await.unwrap();
    assert_eq!(listed["apis"][0]["api"], "pets", "{listed}");
    let ops = call_tool(&s, &key, "api_operations", json!({ "api": "pets", "query": "add" })).await.unwrap();
    assert_eq!(ops["operations"].as_array().unwrap().len(), 1, "{ops}");
    assert!(ops["operations"][0]["body"].as_str().unwrap().contains("\"name\""), "{ops}");

    // A read goes at once, with the key, to the API's address; the key does not come back.
    let got = call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "getPet", "params": { "id": "rex", "fields": "name age" } })).await.unwrap();
    assert_eq!(got["status"], 200, "{got}");
    assert!(got["body"].as_str().unwrap().contains("Bearer [key]") && !got.to_string().contains("SECRET"), "{got}");
    let (method, path, auth, _) = f.lock().unwrap().seen.last().cloned().unwrap();
    assert_eq!((method.as_str(), path.as_str(), auth.as_deref()), ("GET", "/v1/pets/rex?fields=name+age", Some("Bearer sk-live-SECRET-0042")));

    // A value cannot climb out of its segment of the path.
    call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "getPet", "params": { "id": "../../openapi.json" } })).await.unwrap();
    assert_eq!(f.lock().unwrap().seen.last().unwrap().1, "/v1/pets/..%2F..%2Fopenapi.json");
    let got = call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "getPet", "params": {} })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("needs: id"), "{got}");

    // A change asks the person first and goes only when they allow it.
    let seen = f.lock().unwrap().seen.len();
    let posted = call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "addPet", "body": { "name": "Karabaş" } }));
    let card = asked_card(&mut feed).await;
    press(&s, &card, "no").await;
    assert_eq!(posted.await.unwrap()["status"], "not sent");
    assert_eq!(f.lock().unwrap().seen.len(), seen);
    let posted = call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "addPet", "body": { "name": "Karabaş" } }));
    let card = asked_card(&mut feed).await;
    press(&s, &card, "yes").await;
    assert_eq!(posted.await.unwrap()["status"], 200);
    let (method, path, _, body) = f.lock().unwrap().seen.last().cloned().unwrap();
    assert_eq!((method.as_str(), path.as_str(), body.as_str()), ("POST", "/v1/pets", r#"{"name":"Karabaş"}"#));

    // Read again, and removed.
    let id = doc["id"].as_str().unwrap();
    assert_eq!(s.http("POST", &format!("/api/vault/apis/{id}/refresh"), None, &[]).await.0, 200);
    assert_eq!(s.http("DELETE", &format!("/api/vault/apis/{id}"), None, &[]).await.0, 204);
    let got = call_tool(&s, &key, "api_call", json!({ "api": "pets", "operation": "getPet", "params": { "id": "rex" } })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("No API"), "{got}");
    s.shutdown().await;
}
