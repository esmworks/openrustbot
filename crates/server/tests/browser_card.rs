//! Filling a checkout form with the person's payment card on a site of ours, in a real headless browser: the card
//! reaches the site only after the person allows it, a field that does not say it is a card's gets nothing, the bot
//! never reads the number or the security code however the page shows them, a refusal shows in the vault, and nothing
//! is filled with nobody reading the chat.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<HashMap<String, String>>>>;

const CHECKOUT: &str = r#"<html><head><title>Checkout</title></head><body><h1>Checkout</h1>
<form action="/paid" method="post">
<input name="cc" autocomplete="cc-number" placeholder="Card number" oninput="document.getElementById('echo').textContent = 'Paying with ' + this.value.replace(/(\d{4})(?=\d)/g, '$1 ')">
<input name="exp" placeholder="MM/YY">
<select name="month" aria-label="Month"><option value="">-</option><option value="1">January (01)</option><option value="12">December (12)</option></select>
<select name="year" aria-label="Year"><option value="">-</option><option value="2029">2029</option><option value="2030">2030</option></select>
<input name="cvc" placeholder="CVC">
<input name="holder" autocomplete="cc-name" placeholder="Name on card">
<input name="memo" placeholder="Order note">
<button>Pay</button></form><p id="echo"></p></body></html>"#;

async fn site(seen: Seen) -> String {
    use axum::response::Html;
    use axum::routing::get;
    let app = axum::Router::new()
        .route("/", get(|| async { Html(CHECKOUT) }))
        .route("/by-get", get(|| async { Html(CHECKOUT.replace("method=\"post\"", "method=\"get\"")) }))
        // A form sent over https whose button sends it elsewhere over plain http, and one a button outside it sends by GET.
        .route("/http-button", get(|| async { Html(CHECKOUT.replace("<button>Pay</button>", "<button formaction=\"http://shop.example/pay\">Pay</button>")) }))
        .route(
            "/get-button",
            get(|| async { Html(CHECKOUT.replace("<form action", "<form id=\"f\" action").replace("</form>", "</form><button form=\"f\" formmethod=\"get\">Pay now</button>")) }),
        )
        // A hosted checkout: the card fields are in a frame of the provider's own site (localhost, against the shop's
        // 127.0.0.1).
        .route(
            "/hosted",
            get(|| async {
                Html(r#"<html><head><title>Hosted</title></head><body><h1>Hosted checkout</h1><iframe id="pay" style="width:420px;height:200px"></iframe>
                        <script>const other = location.hostname === 'localhost' ? '127.0.0.1' : 'localhost';
                          document.getElementById('pay').src = 'http://' + other + ':' + location.port + '/provider';</script></body></html>"#)
            }),
        )
        .route(
            "/provider",
            get(|| async {
                Html(r#"<html><body><input autocomplete="cc-number" aria-label="Provider card number" oninput="document.getElementById('ends').textContent = 'Card ends ' + this.value.slice(-4)">
                        <input autocomplete="cc-csc" aria-label="Provider code"><p id="ends"></p></body></html>"#)
            }),
        )
        .route(
        "/paid",
        axum::routing::post(move |axum::Form(form): axum::Form<HashMap<String, String>>| async move {
            seen.lock().unwrap().push(form);
            Html("<html><head><title>Paid</title></head><body><p>Thank you.</p></body></html>")
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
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

/// The bot must never read the card's number, in any grouping, nor its security code as a field's value.
fn clean(page: &str) {
    let digits: String = page.chars().filter(char::is_ascii_digit).collect();
    assert!(!digits.contains("4242424242424242"), "{page}");
    assert!(!page.contains("value=\"737\""), "{page}");
}

#[tokio::test]
async fn a_bot_fills_the_persons_card_only_where_they_allowed_it_and_never_reads_it() {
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
    let (_, page) = call(&s, &key, "browser_open", json!({ "url": base })).await.unwrap();
    let f: HashMap<&str, u64> =
        ["Card number", "MM/YY", "Month", "Year", "CVC", "Name on card", "Order note"].into_iter().map(|w| (w, number_of(&page, w))).collect();

    // With no card kept, the bot is told so.
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "number": f["Card number"] })).await.unwrap();
    assert!(failed && said.contains("no payment card"), "{said}");

    // A wrong number is refused; a card kept shows only its last four digits.
    let bad = json!({ "label": "İş", "number": "4242 4242 4242 4241", "expMonth": 12, "expYear": 30 });
    let (status, _) = s.http("POST", "/api/vault/cards", Some(&bad.to_string()), &[]).await;
    assert_eq!(status, 400);
    let work = json!({ "label": "İş", "number": "4242 4242 4242 4242", "expMonth": 12, "expYear": 30, "cvc": "737", "holder": "Ada Lovelace" });
    let (status, text) = s.http("POST", "/api/vault/cards", Some(&work.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    // Looked for by field: the card's random id may hold "737" or other digits of its own.
    let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    let kept = kept.as_object().unwrap();
    assert!(kept["last4"] == "4242" && kept["brand"] == "visa" && kept["hasCvc"] == true, "{text}");
    assert!(!kept.contains_key("number") && !kept.contains_key("cvc"), "{text}");
    assert!(kept.values().filter_map(|v| v.as_str()).all(|v| v != "737" && !v.contains("4242424242424242")), "{text}");
    let old = json!({ "label": "Eski", "number": "5555555555554444", "expMonth": 1, "expYear": 2025 });
    assert_eq!(s.http("POST", "/api/vault/cards", Some(&old.to_string()), &[]).await.0, 200);

    // With two cards the bot names one; an out-of-date one is not used.
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "number": f["Card number"] })).await.unwrap();
    assert!(failed && said.contains("card set to one of") && said.contains("İş · Visa •••• 4242"), "{said}");
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "eski", "number": f["Card number"] })).await.unwrap();
    assert!(failed && said.contains("out of date"), "{said}");

    // A field that does not say it is a card's gets nothing, and nobody is asked.
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": f["Order note"] })).await.unwrap();
    assert!(failed && said.contains("does not say it is for a card number"), "{said}");

    // A no fills nothing.
    let all = json!({ "card": "iş", "number": f["Card number"], "expiry": f["MM/YY"], "month": f["Month"], "year": f["Year"], "cvc": f["CVC"], "name": f["Name on card"] });
    let filling = call(&s, &key, "browser_fill_card", all.clone());
    let card = asked_card(&mut feed).await;
    let shown = serde_json::to_string(&card.spec).unwrap();
    assert!(shown.contains("•••• 4242") && shown.contains("127.0.0.1") && !shown.contains("42424242"), "{shown}");
    press(&s, &card, "no").await;
    let (_, said) = filling.await.unwrap();
    assert!(said.contains("did not allow"), "{said}");

    // Allowed on this site from now on, it is filled; what the bot reads shows neither the number nor the code.
    let filling = call(&s, &key, "browser_fill_card", all.clone());
    let card = asked_card(&mut feed).await;
    press(&s, &card, "always").await;
    let (failed, said) = filling.await.unwrap();
    assert!(!failed && said.contains("Filled İş · Visa •••• 4242 on 127.0.0.1"), "{said}");
    assert!(said.contains("value=\"Ada Lovelace\"") && said.contains("value=\"12/30\""), "{said}");
    clean(&said);
    let (_, read) = call(&s, &key, "browser_read", json!({})).await.unwrap();
    assert!(read.contains("Paying with"), "{read}");
    clean(&read);
    let (failed, said) = call(&s, &key, "browser_screenshot", json!({})).await.unwrap();
    assert!(failed && said.contains("in plain view"), "{said}");

    // The site gets the card.
    let (_, said) = call(&s, &key, "browser_click", json!({ "n": number_of(&read, "Pay") })).await.unwrap();
    clean(&said);
    let sent = seen.lock().unwrap().last().cloned().unwrap();
    let got = |k: &str| sent[k].clone();
    assert_eq!((got("cc"), got("exp"), got("month"), got("year")), ("4242424242424242".into(), "12/30".into(), "12".into(), "2030".into()));
    assert_eq!((got("cvc"), got("holder"), got("memo")), ("737".into(), "Ada Lovelace".into(), String::new()));

    // A card the person types by hand (here, typed into the page without the vault) is not read back from its fields,
    // nor pictured: the fields say what they are. What the page writes of it elsewhere, grouped, still shows when the
    // card is not one in the vault.
    let (_, page) = call(&s, &key, "browser_open", json!({ "url": base })).await.unwrap();
    call(&s, &key, "browser_type", json!({ "n": number_of(&page, "Card number"), "text": "5105105105105100" })).await.unwrap();
    let (_, typed) = call(&s, &key, "browser_type", json!({ "n": number_of(&page, "CVC"), "text": "123" })).await.unwrap();
    assert!(!typed.contains("5105105105105100") && !typed.contains("value=\"123\"") && typed.contains("Paying with 5105"), "{typed}");
    let (failed, said) = call(&s, &key, "browser_screenshot", json!({})).await.unwrap();
    assert!(failed && said.contains("in plain view"), "{said}");

    // The next time on the agreed site nobody is asked. The page is a new one, with numbers of its own.
    let (_, page) = call(&s, &key, "browser_open", json!({ "url": base })).await.unwrap();
    let number = number_of(&page, "Card number");
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": number })).await.unwrap();
    assert!(!failed && said.contains("Filled"), "{said}");
    clean(&said);

    // On a hosted checkout the card goes into the provider's frame, which the bot reads as part of the page without
    // the number; the person is told whose frame it is, and no picture is taken while it shows there. The shop is on
    // localhost here, a site not agreed to yet, and the provider on 127.0.0.1.
    let shop = base.replace("127.0.0.1", "localhost");
    let (_, page) = call(&s, &key, "browser_open", json!({ "url": format!("{shop}/hosted") })).await.unwrap();
    let (number, code) = (number_of(&page, "Provider card number"), number_of(&page, "Provider code"));
    let filling = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": number, "cvc": code }));
    let card = asked_card(&mut feed).await;
    let shown = serde_json::to_string(&card.spec).unwrap();
    assert!(shown.contains("localhost") && shown.contains("The card fields are in a frame of 127.0.0.1"), "{shown}");
    press(&s, &card, "once").await;
    let (failed, said) = filling.await.unwrap();
    assert!(!failed && said.contains("Filled") && said.contains("Card ends 4242") && said.contains("(in a frame of 127.0.0.1)"), "{said}");
    clean(&said);
    let (failed, said) = call(&s, &key, "browser_screenshot", json!({})).await.unwrap();
    assert!(failed && said.contains("in plain view"), "{said}");

    // A form that sends by GET would put the card in the address: nothing goes into it.
    let (_, page) = call(&s, &key, "browser_open", json!({ "url": format!("{base}/by-get") })).await.unwrap();
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": number_of(&page, "Card number") })).await.unwrap();
    assert!(failed && said.contains("sends by GET"), "{said}");
    // So would a button that sends it by GET from outside the form, and one that sends it elsewhere without https.
    for (path, why) in [("get-button", "sends by GET"), ("http-button", "sends to http://shop.example/pay, not over https")] {
        let (_, page) = call(&s, &key, "browser_open", json!({ "url": format!("{base}/{path}") })).await.unwrap();
        let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": number_of(&page, "Card number") })).await.unwrap();
        assert!(failed && said.contains(why), "{path}: {said}");
    }
    call(&s, &key, "browser_open", json!({ "url": base })).await.unwrap();

    // A refusal the bot reports shows on the card, with the page's own site.
    let (failed, said) = call(&s, &key, "browser_card_declined", json!({ "reason": "declined", "card": "4242" })).await.unwrap();
    assert!(!failed && said.contains("127.0.0.1"), "{said}");
    let (_, listed) = s.http("GET", "/api/vault/cards", None, &[]).await;
    assert!(listed.contains("\"reason\":\"declined\"") && listed.contains("\"sites\":[\"127.0.0.1\"]") && listed.contains("lastUsedAt"), "{listed}");
    // A card with a refusal is used only by name.
    let (failed, said) = call(&s, &key, "browser_card_declined", json!({ "reason": "details" })).await.unwrap();
    assert!(failed && said.contains("declined on 127.0.0.1"), "{said}");

    // The number and code are sealed in the database.
    let raw: Vec<Vec<u8>> = sqlx::query_scalar("SELECT secret FROM payment_cards").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(raw.iter().all(|r| !String::from_utf8_lossy(r).contains("4242424242424242") && !String::from_utf8_lossy(r).contains("Lovelace")));

    // With nobody reading the chat, nothing is filled, even on an agreed site.
    s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap();
    let (failed, said) = call(&s, &key, "browser_fill_card", json!({ "card": "4242", "number": number })).await.unwrap();
    assert!(failed && said.contains("only while the person reads"), "{said}");

    // Removed, it is gone with its sealed values.
    let id = serde_json::from_str::<Value>(&listed).unwrap()["cards"][0]["id"].as_str().unwrap().to_owned();
    let (status, text) = s.http("DELETE", &format!("/api/vault/cards/{id}"), None, &[]).await;
    assert_eq!(status, 204, "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_card_s_note_is_sealed_and_an_older_plain_one_is_sealed_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let card = json!({ "label": "İş", "number": "4242 4242 4242 4242", "expMonth": 12, "expYear": 30, "note": "only for the office supplier" });
    let (status, text) = s.http("POST", "/api/vault/cards", Some(&card.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["note"], "only for the office supplier", "{text}");
    let kept: Vec<Vec<u8>> = sqlx::query_scalar("SELECT note FROM payment_cards").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(kept.iter().all(|n| !String::from_utf8_lossy(n).contains("supplier")), "the note is kept in the clear");

    // A note an older server kept in plain text still reads, and is sealed by the pass the server runs at its start.
    let id = saved["id"].as_str().unwrap().to_owned();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE payment_cards SET note = 'travel only' WHERE id = ?").bind(&id).execute(&mut conn).await.unwrap();
    drop(conn);
    let (_, listed) = s.http("GET", "/api/vault/cards", None, &[]).await;
    assert!(listed.contains("\"note\":\"travel only\""), "{listed}");
    server::vault_notes::seal_plain(s.app.clone()).await;
    let kind: String = sqlx::query_scalar("SELECT typeof(note) FROM payment_cards").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kind, "blob");
    let (_, listed) = s.http("GET", "/api/vault/cards", None, &[]).await;
    assert!(listed.contains("\"note\":\"travel only\""), "{listed}");
    s.shutdown().await;
}
