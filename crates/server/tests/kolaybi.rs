//! KolayBi's API against a fake one: the key and the channel it takes, what is read, and what is sent, deleted or
//! booked only once the person agreed on a card that names the record.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use base64::Engine;
use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const KEY: &str = "kb-key-123456";
const CHANNEL: &str = "acme-channel";

#[derive(Default)]
struct Fake {
    /// What was asked, as `METHOD path?query`, with the body's words.
    asked: Vec<(String, String)>,
    /// How many tokens were given; only the last is taken.
    tokens: usize,
    total: f64,
    /// Changes are made, and answered as a gateway that waited no longer answers.
    gateway: bool,
}

type Shared = Arc<Mutex<Fake>>;

async fn api(State(f): State<Shared>, method: Method, uri: Uri, headers: HeaderMap, body: String) -> Response {
    let said = |status: StatusCode, message: &str| (status, axum::Json(json!({ "data": [], "message": message, "description": message, "success": false }))).into_response();
    let header = |name: &str| headers.get(name).and_then(|h| h.to_str().ok()).unwrap_or_default().to_owned();
    let mut f = f.lock().unwrap();
    if header("channel") != CHANNEL {
        return said(StatusCode::BAD_REQUEST, "Kanal zorunludur.");
    }
    if uri.path() == "/v1/access_token" {
        if serde_json::from_str::<Value>(&body).unwrap()["api_key"] != KEY {
            return said(StatusCode::BAD_REQUEST, "API anahtarı geçersiz.");
        }
        f.tokens += 1;
        return axum::Json(json!({ "data": format!("token-{}", f.tokens) })).into_response();
    }
    if header("authorization") != format!("Bearer token-{}", f.tokens) {
        return said(StatusCode::UNAUTHORIZED, "Yetkisiz erişim.");
    }
    f.asked.push((format!("{method} {}", uri.to_string().trim_start_matches("/v1/")), body));
    if f.gateway && method != Method::GET {
        return (StatusCode::GATEWAY_TIMEOUT, "<html>").into_response();
    }
    let ok = |v: Value| axum::Json(json!({ "data": v, "success": true })).into_response();
    match (method.as_str(), uri.path().trim_start_matches("/v1/")) {
        ("GET", "companies") => ok(json!([{ "name": "ACME", "logo": "iVBOR" }])),
        ("GET", "invoices/18") => ok(json!({
            "document_id": 18, "serial_no": "KBI2024000000018", "commercial_doc_type": { "description": "Satış Faturası" },
            "associate": { "full_name": "ACME LTD" }, "issue_date": "2024-01-15", "grand_total": f.total, "currency": "try",
        })),
        ("GET", "invoices/e-document/view") => ok(json!({ "src": base64::engine::general_purpose::STANDARD.encode("%PDF-1.4"), "output_type": "pdf" })),
        ("GET", "online_bank/transactions/66d0") => ok(json!({ "receipt_date": "2026-09-05", "receipt_amount": 15000.5, "currency": "TRY", "explanation": "ACME EFT" })),
        ("DELETE", "invoices/18") => axum::Json(json!({ "success": true })).into_response(),
        ("GET", "associates/1") => ok(json!({ "full_name": "ACME LTD", "code": "CAR1" })),
        ("GET", "associates/2") => ok(json!({ "full_name": "Beta AŞ", "code": "CAR2" })),
        ("GET", "vaults/12") => ok(json!({ "name": "Ana Banka" })),
        ("POST", "invoices/e-document/create") => ok(json!({ "document_id": 18, "status": "sent_to_receiver" })),
        ("POST", "online_bank/transactions/66d0/map") => ok(json!({ "id": "66d0", "mapped_transaction_id": 90312 })),
        ("GET", path) if path.starts_with("online_bank/banks/") => ok(json!([])),
        _ => said(StatusCode::NOT_FOUND, "Kayıt bulunamadı."),
    }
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

fn detail(card: &Card) -> String {
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    questions[0].detail.clone().unwrap_or_default()
}

async fn press(s: &Server, card: &Card, value: &str) {
    let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

/// A tool of the connection called as the agent calls it: its answer, or the words of its refusal.
fn call(s: &Server, key: &str, name: &str, args: Value) -> tokio::task::JoinHandle<Result<Value, String>> {
    let (url, key) = (format!("http://{}/mcp/c/kolaybi_api", s.addr), key.to_owned());
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    tokio::spawn(async move {
        let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{v}")).to_owned();
        if v["result"]["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap()) }
    })
}

async fn started(dir: &std::path::Path) -> (Server, Shared) {
    let s = Server::start(dir).await;
    let shared: Shared = Arc::new(Mutex::new(Fake { total: 2160.0, ..Default::default() }));
    let app = axum::Router::new().fallback(any(api)).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    s.app.connections.set_kolaybi_api(&format!("http://{}/v1", listener.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (s, shared)
}

async fn connect(s: &Server, key: &str, channel: Option<&str>) -> (u16, Value) {
    let headers: Vec<Value> = channel.iter().map(|c| json!({ "name": "Channel", "value": c })).collect();
    let body = json!({ "catalog": "kolaybi-api", "token": key, "headers": headers }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    (status, serde_json::from_str(&text).unwrap())
}

/// A server with KolayBi's API connected, a turn running, and a bot with full access: the cards below come all the same.
async fn connected(dir: &std::path::Path) -> (Server, Shared, server::hub::ChatRow, String) {
    let (s, f) = started(dir).await;
    let (status, made) = connect(&s, KEY, Some(CHANNEL)).await;
    assert_eq!((status, &made["status"]), (200, &json!("connected")), "{made}");
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: row.bot.id.clone(), person: row.owner.clone() });
    f.lock().unwrap().asked.clear();
    (s, f, row, key)
}

#[tokio::test]
async fn kolaybi_wants_a_key_and_a_channel() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f) = started(dir.path()).await;
    let (status, why) = connect(&s, KEY, None).await;
    assert!(status == 400 && why.to_string().contains("API channel"), "{why}");
    assert_eq!(f.lock().unwrap().tokens, 0, "nothing is asked of KolayBi without it");
    for (key, channel, why) in [("wrong-key-1", CHANNEL, "API anahtarı geçersiz."), (KEY, "another", "Kanal zorunludur.")] {
        let (status, made) = connect(&s, key, Some(channel)).await;
        assert!(status == 200 && made["status"] == "error" && made["error"].as_str().unwrap().contains(why), "{made}");
    }
    let (_, made) = connect(&s, KEY, Some(CHANNEL)).await;
    assert_eq!(made["status"], "connected", "{made}");
    assert!(made["tools"].as_array().unwrap().iter().any(|t| t["name"] == "send_e_document"), "{made}");
    s.shutdown().await;
}

#[tokio::test]
async fn kolaybi_is_read_without_asking_and_a_renewed_token_is_fetched_once() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, _, key) = connected(dir.path()).await;
    let company = call(&s, &key, "get_company", json!({})).await.unwrap().unwrap();
    assert_eq!(company, json!({ "data": [{ "name": "ACME" }] }));

    // The token ended at KolayBi: another is asked for, and the call made again.
    let before = {
        let mut f = f.lock().unwrap();
        f.tokens += 1;
        f.tokens
    };
    let args = json!({ "bank_id": "64e7", "direction": "in", "is_mapped": false });
    call(&s, &key, "list_online_bank_transactions", args).await.unwrap().unwrap();
    {
        let f = f.lock().unwrap();
        assert_eq!(f.tokens, before + 1);
        let asked = &f.asked.last().unwrap().0;
        assert!(asked.starts_with("GET online_bank/banks/64e7/transactions?") && asked.contains("is_mapped=0") && asked.contains("per_page=25"), "{asked}");
    }

    let kept = call(&s, &key, "save_e_document_file", json!({ "uuid": "f46d5a8d-7726" })).await.unwrap().unwrap();
    let path = kept["path"].as_str().unwrap();
    assert!(path.ends_with("f46d5a8d-7726.pdf"), "{path}");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "%PDF-1.4");
    let refused = call(&s, &key, "get_invoice", json!({ "document_id": 404 })).await.unwrap().unwrap_err();
    assert!(refused.contains("Kayıt bulunamadı."), "{refused}");
    s.shutdown().await;
}

#[tokio::test]
async fn kolaybi_sends_and_books_only_what_the_person_agreed_to() {
    let dir = tempfile::tempdir().unwrap();
    let (s, f, _, key) = connected(dir.path()).await;
    let mut feed = s.connect(None).await;
    let changed = |f: &Shared| f.lock().unwrap().asked.iter().filter(|(a, _)| !a.starts_with("GET")).cloned().collect::<Vec<_>>();

    let sent = call(&s, &key, "send_e_document", json!({ "document_id": 18 }));
    let card = asked_card(&mut feed).await;
    assert_eq!(detail(&card), "KBI2024000000018 · Satış Faturası · ACME LTD · 2024-01-15 · 2160.0 · try");
    press(&s, &card, "no").await;
    assert_eq!(sent.await.unwrap().unwrap()["status"], "not done");
    assert!(changed(&f).is_empty());

    // The invoice changed while the card waited: what the person saw is not what would go.
    let sent = call(&s, &key, "send_e_document", json!({ "document_id": 18 }));
    let card = asked_card(&mut feed).await;
    f.lock().unwrap().total = 9999.0;
    press(&s, &card, "yes").await;
    assert!(sent.await.unwrap().unwrap()["note"].as_str().unwrap().contains("changed"));
    assert!(changed(&f).is_empty());

    let sent = call(&s, &key, "send_e_document", json!({ "document_id": 18, "prefix": "KBI" }));
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).ends_with("prefix: KBI"), "{}", detail(&card));
    press(&s, &card, "yes").await;
    assert_eq!(sent.await.unwrap().unwrap()["data"]["status"], "sent_to_receiver");
    assert_eq!(changed(&f), [("POST invoices/e-document/create".to_owned(), "document_id=18&prefix=KBI".to_owned())]);

    // A bank movement's card names the movement, the account and each invoice with its share.
    let args = json!({ "transaction_id": "66d0", "vault_id": 12, "invoices": [{ "id": 18, "amount": 9999 }] });
    let booked = call(&s, &key, "map_online_bank_transaction", args);
    let card = asked_card(&mut feed).await;
    assert_eq!(detail(&card), "2026-09-05 · 15000.5 · TRY · ACME EFT\nAna Banka\nKBI2024000000018 · ACME LTD: 9999");
    press(&s, &card, "yes").await;
    assert_eq!(booked.await.unwrap().unwrap()["data"]["mapped_transaction_id"], 90312);
    assert_eq!(serde_json::from_str::<Value>(&changed(&f)[1].1).unwrap(), json!({ "vault_id": 12, "invoices": [{ "id": 18, "amount": 9999 }] }));

    // A change answered with nothing says it was done, and a transfer's card says which way it goes.
    let gone = call(&s, &key, "delete_invoice", json!({ "document_id": 18 }));
    press(&s, &asked_card(&mut feed).await, "yes").await;
    assert_eq!(gone.await.unwrap().unwrap(), json!({ "status": "done" }));
    for (way, words) in [(-1, "ACME LTD · CAR1 → Beta AŞ · CAR2"), (1, "Beta AŞ · CAR2 → ACME LTD · CAR1")] {
        let args = json!({ "associate_id": 1, "destination_associate_id": 2, "amount": 10, "currency": "try", "cash_flow_direction": way });
        let moved = call(&s, &key, "transfer_between_associates", args);
        let card = asked_card(&mut feed).await;
        assert_eq!(detail(&card), format!("{words}\namount: 10\ncurrency: try"));
        press(&s, &card, "no").await;
        moved.await.unwrap().unwrap();
    }

    // Where the document goes is not on the sending card, so preparing it with an address asks; without one it does not.
    let refused = call(&s, &key, "prepare_e_document", json!({ "document_id": 18 })).await.unwrap().unwrap_err();
    assert!(refused.contains("Kayıt bulunamadı."), "{refused}");
    let prepared = call(&s, &key, "prepare_e_document", json!({ "document_id": 18, "receiver_email": "a@example.com" }));
    let card = asked_card(&mut feed).await;
    assert!(detail(&card).ends_with("try\nreceiver_email: a@example.com"), "{}", detail(&card));
    press(&s, &card, "no").await;
    prepared.await.unwrap().unwrap();

    // What a card cannot show whole is not asked about.
    let args = json!({ "description": "x".repeat(7000), "associate_id": 1, "destination_associate_id": 2, "amount": 10, "currency": "try", "cash_flow_direction": 1 });
    let refused = call(&s, &key, "transfer_between_associates", args).await.unwrap().unwrap_err();
    assert!(refused.contains("does not fit"), "{refused}");

    // A gateway's answer does not say whether the change was made.
    f.lock().unwrap().gateway = true;
    let sent = call(&s, &key, "send_e_document", json!({ "document_id": 18 }));
    press(&s, &asked_card(&mut feed).await, "yes").await;
    let unsure = sent.await.unwrap().unwrap_err();
    assert!(unsure.contains("may have been done") && !unsure.contains("refused"), "{unsure}");

    // A record that cannot be shown is not asked about, and nothing is done.
    let refused = call(&s, &key, "delete_invoice", json!({ "document_id": 7 })).await.unwrap().unwrap_err();
    assert!(refused.contains("nothing was done"), "{refused}");
    assert_eq!(changed(&f).len(), 5);
    s.shutdown().await;
}
