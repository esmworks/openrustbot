//! Filling a form with the person's contact details on a site of ours, in a real headless browser: the details reach
//! the site only after the person allows it, a field of another kind gets nothing, an agreed site is not asked about
//! again, nothing is filled with nobody reading the chat, and nothing is kept in the clear.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<HashMap<String, String>>>>;

const ORDER: &str = r#"<html><head><title>Delivery</title></head><body><h1>Delivery</h1>
<form action="/ordered" method="post">
<input name="first" autocomplete="shipping given-name" placeholder="First name">
<input name="last" placeholder="Last name">
<input type="email" name="mail" placeholder="Email">
<input type="tel" name="tel" placeholder="Phone">
<select name="country" aria-label="Country"><option value="">-</option><option value="DE">Germany</option><option value="TR">Türkiye</option></select>
<input name="card" autocomplete="cc-number" placeholder="Card number">
<input type="password" name="pw" placeholder="Password">
<input name="city" placeholder="City" disabled>
<button>Order</button></form>
<iframe src="FRAME" width="400" height="120"></iframe></body></html>"#;

/// A list in a frame of another site (`localhost` beside the page's `127.0.0.1`).
const FRAMED: &str = r#"<html><body><select name="country" aria-label="Framed country"><option value="">-</option><option value="TR">Türkiye</option></select></body></html>"#;

async fn site(seen: Seen) -> String {
    use axum::response::Html;
    use axum::routing::get;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let page = ORDER.replace("FRAME", &format!("http://localhost:{port}/frame"));
    let app = axum::Router::new().route("/", get(move || async move { Html(page) })).route("/frame", get(|| async { Html(FRAMED) })).route(
        "/ordered",
        axum::routing::post(move |axum::Form(form): axum::Form<HashMap<String, String>>| async move {
            seen.lock().unwrap().push(form);
            Html("<html><head><title>Ordered</title></head><body><p>Thank you.</p></body></html>")
        }),
    );
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

fn call(s: &Server, key: &str, tool: &str, args: Value) -> tokio::task::JoinHandle<(bool, String)> {
    let url = format!("http://{}/mcp", s.addr);
    let key = key.to_owned();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    tokio::spawn(async move {
        let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        (v["result"]["isError"] == true, v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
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
    let body = json!({ "values": [{ "id": "allow", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

fn number_of(page: &str, what: &str) -> u64 {
    let line = page.lines().find(|l| l.starts_with('[') && l.contains(what)).unwrap_or_else(|| panic!("no element {what:?} in\n{page}"));
    line[1..line.find(']').unwrap()].parse().unwrap()
}

/// Reads the form afresh and gives the numbers of its fields by their placeholder or label.
async fn fields(s: &Server, key: &str, base: &str) -> HashMap<&'static str, u64> {
    let (_, page) = call(s, key, "browser_open", json!({ "url": base })).await.unwrap();
    ["First name", "Last name", "Email", "Phone", "Country", "Card number", "Password", "City"].into_iter().map(|w| (w, number_of(&page, w))).collect()
}

#[tokio::test]
async fn a_bot_fills_the_persons_contact_details_only_where_they_allowed_it() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let seen: Seen = Arc::default();
    let base = site(seen.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    // With no details kept, the bot is told so.
    let f = fields(&s, &key, &base).await;
    let (failed, said) = call(&s, &key, "browser_fill_contact", json!({ "fields": [{ "n": f["Email"], "part": "email" }] })).await.unwrap();
    assert!(failed && said.contains("no contact details"), "{said}");

    let record = json!({ "label": "Ev", "parts": { "givenName": "Ada", "familyName": "Lovelace", "emails": ["ada@example.com", "work@example.org"], "phones": ["+90 555 000 00 00"], "country": "Turkiye" } });
    let (status, text) = s.http("POST", "/api/vault/contacts", Some(&record.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");

    // A field of another kind gets nothing, and nobody is asked.
    for (n, part) in [(f["Card number"], "phone"), (f["Password"], "email"), (f["First name"], "family_name")] {
        let (failed, said) = call(&s, &key, "browser_fill_contact", json!({ "fields": [{ "n": n, "part": part }] })).await.unwrap();
        assert!(failed && said.contains("not one the"), "{part}: {said}");
    }
    // Nor does one that cannot be written in: what is typed would go to the field that has the focus.
    let (failed, said) = call(&s, &key, "browser_fill_contact", json!({ "fields": [{ "n": f["City"], "part": "email" }] })).await.unwrap();
    assert!(failed && said.contains("disabled or read-only"), "{said}");

    // A no fills nothing.
    let all = json!({ "fields": [
        { "n": f["First name"], "part": "given_name" }, { "n": f["Last name"], "part": "family_name" },
        { "n": f["Email"], "part": "email", "which": 2 }, { "n": f["Phone"], "part": "phone" },
        { "n": f["Country"], "part": "country" }
    ] });
    let filling = call(&s, &key, "browser_fill_contact", all.clone());
    let card = asked_card(&mut feed).await;
    let shown = serde_json::to_string(&card.spec).unwrap();
    assert!(shown.contains("Ev") && shown.contains("127.0.0.1"), "{shown}");
    press(&s, &card, "no").await;
    let (_, said) = filling.await.unwrap();
    assert!(said.contains("did not allow"), "{said}");

    // Allowed on this site from now on, it is filled, and the next time nobody is asked.
    let filling = call(&s, &key, "browser_fill_contact", all.clone());
    let card = asked_card(&mut feed).await;
    press(&s, &card, "always").await;
    let (failed, said) = filling.await.unwrap();
    assert!(!failed && said.contains("Filled from Ev"), "{said}");
    let f = fields(&s, &key, &base).await;
    let (failed, said) = call(&s, &key, "browser_fill_contact", json!({ "contact": "ev", "fields": [
        { "n": f["First name"], "part": "given_name" }, { "n": f["Last name"], "part": "family_name" },
        { "n": f["Email"], "part": "email", "which": 2 }, { "n": f["Phone"], "part": "phone" },
        { "n": f["Country"], "part": "country" }, { "n": f["Card number"], "part": "organization" }
    ] }))
    .await
    .unwrap();
    assert!(!failed && said.contains("has no organization"), "{said}");
    // A list in a frame of another site is not chosen in, though the page's site is agreed.
    let (_, page) = call(&s, &key, "browser_read", json!({})).await.unwrap();
    let (failed, said) = call(&s, &key, "browser_fill_contact", json!({ "fields": [{ "n": number_of(&page, "Framed country"), "part": "country" }] })).await.unwrap();
    assert!(failed && said.contains("frame is at http://localhost"), "{said}");
    let (_, page) = call(&s, &key, "browser_read", json!({})).await.unwrap();
    let (failed, said) = call(&s, &key, "browser_click", json!({ "n": number_of(&page, "Order") })).await.unwrap();
    assert!(!failed, "{said}");
    let sent = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!((sent["first"].as_str(), sent["last"].as_str(), sent["mail"].as_str()), ("Ada", "Lovelace", "work@example.org"));
    assert_eq!((sent["tel"].as_str(), sent["country"].as_str(), sent["card"].as_str()), ("+90 555 000 00 00", "TR", ""));
    let (_, listed) = s.http("GET", "/api/vault/contacts", None, &[]).await;
    assert!(listed.contains("\"sites\":[\"127.0.0.1\"]") && listed.contains("lastUsedAt"), "{listed}");

    // The details are sealed in the database.
    let raw: Vec<Vec<u8>> = sqlx::query_scalar("SELECT secret FROM contact_details").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(raw.iter().all(|r| !String::from_utf8_lossy(r).contains("Lovelace")));


    // With nobody reading the chat (the turn over, an agent's work going on after it), nothing is filled, even on an
    // agreed site.
    s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap();
    let (failed, said) = call(&s, &key, "browser_fill_contact", all).await.unwrap();
    assert!(failed && said.contains("only while the person reads"), "{said}");

    // Removed, it is gone with its sealed details.
    let id = serde_json::from_str::<Value>(&listed).unwrap()["contacts"][0]["id"].as_str().unwrap().to_owned();
    let (status, text) = s.http("DELETE", &format!("/api/vault/contacts/{id}"), None, &[]).await;
    assert_eq!(status, 204, "{text}");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM contact_details").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(left, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_record_s_note_is_sealed_and_an_older_plain_one_is_sealed_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let record = json!({ "label": "Ev", "parts": { "givenName": "Ada" }, "note": "door code 4411" });
    let (status, text) = s.http("POST", "/api/vault/contacts", Some(&record.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["note"], "door code 4411", "{text}");
    let kept: Vec<Vec<u8>> = sqlx::query_scalar("SELECT note FROM contact_details").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(kept.iter().all(|n| !String::from_utf8_lossy(n).contains("4411")), "the note is kept in the clear");

    // A note an older server kept in plain text still reads, and is sealed by the pass the server runs at its start.
    let id = saved["id"].as_str().unwrap().to_owned();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE contact_details SET note = 'ring twice' WHERE id = ?").bind(&id).execute(&mut conn).await.unwrap();
    drop(conn);
    let (_, listed) = s.http("GET", "/api/vault/contacts", None, &[]).await;
    assert!(listed.contains("\"note\":\"ring twice\""), "{listed}");
    server::contact_details::seal_plain_notes(s.app.clone()).await;
    let kind: String = sqlx::query_scalar("SELECT typeof(note) FROM contact_details").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kind, "blob");
    let (_, listed) = s.http("GET", "/api/vault/contacts", None, &[]).await;
    assert!(listed.contains("\"note\":\"ring twice\""), "{listed}");
    s.shutdown().await;
}
