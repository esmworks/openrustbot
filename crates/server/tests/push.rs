//! Notices end to end: a server linked to its account service registers a phone there, and a bot's answer, a card
//! and failed work reach a fake APNs through the relay, sealed so only the phone's key opens them; the phone's
//! level and a muted bot hold notices back; a Live Activity ends with its turn.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{KEY, Server};
use openrustbot_account::mail::Memory;
use protocol::account::{LinkToken, SignedIn};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug)]
struct Delivered {
    token: String,
    push_type: String,
    payload: Value,
}

/// Apple, played by one HTTP/2 server for both environments: every token is taken.
async fn fake_apns() -> (String, Arc<Mutex<Vec<Delivered>>>) {
    use axum::extract::{Path, State};
    use axum::http::HeaderMap;
    let seen: Arc<Mutex<Vec<Delivered>>> = Arc::default();
    let app = axum::Router::new()
        .route(
            "/3/device/{token}",
            axum::routing::post(
                |State(seen): State<Arc<Mutex<Vec<Delivered>>>>, Path(token): Path<String>, headers: HeaderMap, axum::Json(payload): axum::Json<Value>| async move {
                    let push_type = headers.get("apns-push-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
                    seen.lock().unwrap().push(Delivered { token, push_type, payload });
                    axum::Json(json!({}))
                },
            ),
        )
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, seen)
}

async fn account_service(apns: &str) -> (String, Arc<Memory>, tempfile::TempDir) {
    use p256::pkcs8::EncodePrivateKey;
    let dir = tempfile::tempdir().unwrap();
    let key = p256::ecdsa::SigningKey::from_slice(&[5u8; 32]).unwrap();
    let mail = Arc::new(Memory::default());
    let app = openrustbot_account::open(openrustbot_account::Config {
        data_dir: dir.path().to_owned(),
        issuer: "https://account.example.com".into(),
        mailer: mail.clone(),
        clock: openrustbot_account::system_clock(),
        apns: Some(openrustbot_account::push::ApnsConfig {
            key_pem: key.to_pkcs8_pem(p256::pkcs8::LineEnding::LF).unwrap().to_string(),
            key_id: "K".into(),
            team_id: "T".into(),
            topic: "com.openrustbot.phone".into(),
            production: apns.into(),
            sandbox: apns.into(),
        }),
        caller_header: axum::http::HeaderName::from_static("x-forwarded-for"),
    })
    .await
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(openrustbot_account::serve(app, listener, std::future::pending()));
    (url, mail, dir)
}

async fn call(url: &str, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (u16, String) {
    let mut req = reqwest::Client::new().request(method.parse().unwrap(), format!("{url}{path}"));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let r = req.send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

async fn until<F: AsyncFnMut() -> bool>(what: &str, mut check: F) {
    for _ in 0..200 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("waited too long for {what}");
}

fn alerts(seen: &Mutex<Vec<Delivered>>) -> Vec<Delivered> {
    seen.lock().unwrap().iter().filter(|d| d.push_type == "alert").cloned().collect()
}

#[tokio::test]
async fn answers_cards_and_failures_reach_the_phone_sealed_for_it_alone() {
    let (apns, seen) = fake_apns().await;
    let (account, mail, _account_dir) = account_service(&apns).await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let base = format!("http://{}", s.addr);
    let key = Some(KEY);

    // Without a link the server says it cannot send.
    let (_, text) = call(&base, "GET", "/api/push", key, None).await;
    let state: protocol::PushDevices = serde_json::from_str(&text).unwrap();
    assert!(!state.available && state.reason.is_some());

    // The owner makes the server at the account service and links it.
    link_server(&account, &mail, &base).await;
    let (_, text) = call(&base, "GET", "/api/push", key, None).await;
    let state: protocol::PushDevices = serde_json::from_str(&text).unwrap();
    assert!(state.available, "{text}");

    // The phone gives its APNs token and a key it made for this server.
    let phone_key = [3u8; 32];
    let seal_key = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, phone_key);
    let (status, text) = call(&base, "PUT", "/api/push/device", key, Some(json!({ "token": "ab".repeat(32), "sealKey": "short" }))).await;
    assert_eq!(status, 400, "{text}");
    let (status, text) = call(&base, "PUT", "/api/push/device", key, Some(json!({ "token": "ab".repeat(32), "sealKey": seal_key, "name": "iPhone", "lang": "tr" }))).await;
    assert_eq!(status, 200, "{text}");
    let device: protocol::PushDevice = serde_json::from_str(&text).unwrap();
    assert!(!device.id.contains(&"ab".repeat(32)), "the server keeps the relay's name for the phone, not its token");
    let kept: Vec<u8> = sqlx::query_scalar("SELECT seal FROM push_devices").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains(&seal_key), "the phone's key is sealed at rest");

    // A test notice.
    let (_, text) = call(&base, "POST", "/api/push/test", key, None).await;
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["sent"], 1, "{text}");

    // A bot's answer: the relay's words in the alert, the bot's only in the sealed part.
    let chat = s.chat().await;
    s.send(&chat, "n-1", "merhaba").await;
    until("the answer's notice", async || alerts(&seen).iter().any(|d| d.payload["kind"] == "reply")).await;
    let reply = alerts(&seen).into_iter().find(|d| d.payload["kind"] == "reply").unwrap();
    assert_eq!(reply.token, "ab".repeat(32));
    assert_eq!(reply.payload["aps"]["alert"]["body"], "Yeni bir cevap var");
    assert_eq!(reply.payload["chat"], chat.as_str());
    assert!(!reply.payload.to_string().contains("You wrote"), "the relay never sees the bot's words");
    let opened = server::push::open(&phone_key, reply.payload["sealed"].as_str().unwrap()).unwrap();
    assert_eq!(opened["b"], "You wrote: merhaba");
    assert_eq!(opened["c"], chat.as_str());
    assert!(server::push::open(&[4u8; 32], reply.payload["sealed"].as_str().unwrap()).is_none());

    // An answer to another bot's question is that bot's to tell, not the phone's; the person's own message in that chat
    // still is.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let asked = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap().bot;
    let mcp_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let before = alerts(&seen).len();
    let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "bot_ask", "arguments": { "bot": "Bora", "message": "Kaç fatura var?" } } });
    let (status, text) = s.http("POST", "/mcp", Some(&ask.to_string()), &[("Authorization", &format!("Bearer {mcp_key}"))]).await;
    assert!(status == 200 && text.contains("You wrote"), "{text}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(alerts(&seen).len(), before, "no notice for a bot's question to another, nor for its answer");
    let between = s.app.hub.exchange_chat(&row.owner, &asked, &row.bot).await.unwrap();
    s.send(&between.id, "x-1", "and from me").await;
    until("the notice of an answer to the person there", async || alerts(&seen).len() > before).await;

    // Failed work.
    s.send(&chat, "n-2", "please fail").await;
    until("the failure's notice", async || alerts(&seen).iter().any(|d| d.payload["kind"] == "error")).await;

    // In a group chat a bot fails at its desk, which the person does not see: they hear of it once, from the chat.
    let new = json!({ "title": "Ekip", "bots": [row.bot.id], "people": [] }).to_string();
    let (_, text) = s.http("POST", "/api/group-chats", Some(&new), &[]).await;
    let group = serde_json::from_str::<Value>(&text).unwrap()["id"].as_str().unwrap().to_owned();
    let failures = || alerts(&seen).into_iter().filter(|d| d.payload["kind"] == "error").map(|d| d.payload["chat"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>();
    let before = failures().len();
    s.send(&group, "g-1", "please fail").await;
    until("the group's notice", async || failures().contains(&group)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(failures().get(before..), Some(&[group][..]));

    // A bot that goes on by itself with work it left is told of with the answer it stops at, not with each part.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    s.app.hub.set_shares(&row.bot.id, &[("p-ada".into(), protocol::ShareLevel::Talk)]).await.unwrap();
    let new = json!({ "title": "Birlikte", "bots": [row.bot.id], "people": ["p-ada"] }).to_string();
    let (_, text) = s.http("POST", "/api/group-chats", Some(&new), &[]).await;
    let group = serde_json::from_str::<Value>(&text).unwrap()["id"].as_str().unwrap().to_owned();
    let answers = || alerts(&seen).iter().filter(|d| d.payload["kind"] == "reply" && d.payload["chat"] == group.as_str()).count();
    s.send(&group, "g-2", "say \"parça MORE_TO_DO\"").await;
    until("three parts", async || {
        let done: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE chat = ? AND status = 'done'").bind(&group).fetch_one(&s.app.hub.read).await.unwrap();
        done >= 3
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(answers(), 0, "no notice for a part");
    s.send(&group, "g-3", "say \"tamam\"").await;
    until("the notice of the last answer", async || answers() > 0).await;

    // "Only what needs me": answers stop, cards still come.
    let (status, _) = call(&base, "PATCH", &format!("/api/push/devices/{}", device.id), key, Some(json!({ "level": "needsYou" }))).await;
    assert_eq!(status, 204);
    // The phone registers again on its next start; the level the person chose stays.
    let (status, text) = call(&base, "PUT", "/api/push/device", key, Some(json!({ "token": "ab".repeat(32), "sealKey": seal_key, "name": "iPhone" }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(serde_json::from_str::<protocol::PushDevice>(&text).unwrap().level, protocol::PushLevel::NeedsYou);
    // A level a newer app names and this server does not know keeps the one the person chose.
    let (status, _) = call(&base, "PATCH", &format!("/api/push/devices/{}", device.id), key, Some(json!({ "level": "quiet" }))).await;
    assert_eq!(status, 204);
    let (status, text) = call(&base, "PUT", "/api/push/device", key, Some(json!({ "token": "ab".repeat(32), "sealKey": seal_key, "name": "iPhone", "level": "quiet" }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(serde_json::from_str::<protocol::PushDevice>(&text).unwrap().level, protocol::PushLevel::NeedsYou);
    let before = alerts(&seen).len();
    s.send(&chat, "n-3", "bir daha").await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    feed.until_bot_message().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(alerts(&seen).len(), before, "no notice for an answer at needsYou");

    let turn = s.app.hub.start_turn(&row, &[]).await.unwrap();
    let mcp_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let url = format!("http://{}/mcp", s.addr);
    let ask = tokio::spawn(async move {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "ask_user", "arguments": { "questions": [{ "question": "Hangi gün?" }] } } });
        reqwest::Client::new().post(url).bearer_auth(mcp_key).json(&body).send().await.map(|_| ())
    });
    until("the card's notice", async || alerts(&seen).iter().any(|d| d.payload["kind"] == "needsYou")).await;
    let card = alerts(&seen).into_iter().find(|d| d.payload["kind"] == "needsYou").unwrap();
    let opened = server::push::open(&phone_key, card.payload["sealed"].as_str().unwrap()).unwrap();
    assert_eq!(opened["b"], "Hangi gün?");
    ask.abort();
    let _ = turn;

    // A muted bot sends no answers even at "all".
    call(&base, "PATCH", &format!("/api/push/devices/{}", device.id), key, Some(json!({ "level": "all" }))).await;
    let mut open = s.connect(None).await;
    let (status, _) = call(&base, "PUT", &format!("/api/push/mutes/{}", row.bot.id), key, None).await;
    assert_eq!(status, 204);
    let told = async { while !matches!(open.next().await, protocol::ServerMsg::NoticeChoicesChanged { .. }) {} };
    tokio::time::timeout(Duration::from_secs(5), told).await.expect("the person's other open apps hear of the mute");
    s.app.runners.close_all().await;
    let before = alerts(&seen).len();
    s.send(&chat, "n-4", "sessiz").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(alerts(&seen).len(), before, "a muted bot's answer sends nothing");
    let (_, text) = call(&base, "GET", "/api/push", key, None).await;
    assert_eq!(serde_json::from_str::<protocol::PushDevices>(&text).unwrap().mutes.len(), 1);
    call(&base, "DELETE", &format!("/api/push/mutes/{}", row.bot.id), key, None).await;
    let told = async { while !matches!(open.next().await, protocol::ServerMsg::NoticeChoicesChanged { .. }) {} };
    tokio::time::timeout(Duration::from_secs(5), told).await.expect("the person's other open apps hear that it is unmuted");
    drop(open);

    // A Live Activity follows the next turn and ends with it.
    let (_, text) = call(&base, "PUT", &format!("/api/chats/{chat}/activity"), key, Some(json!({ "token": "cd".repeat(32), "since": 1 }))).await;
    assert_eq!(serde_json::from_str::<protocol::ActivityStarted>(&text).unwrap(), protocol::ActivityStarted { pushing: true });
    s.send(&chat, "n-5", "son").await;
    until("the activity's end", async || seen.lock().unwrap().iter().any(|d| d.push_type == "liveactivity" && d.payload["aps"]["event"] == "end")).await;
    let end = seen.lock().unwrap().iter().find(|d| d.push_type == "liveactivity").cloned().unwrap();
    assert_eq!((end.token.as_str(), end.payload["aps"]["content-state"]["phase"].as_str()), ("cd".repeat(32).as_str(), Some("done")));

    // A token that arrives after its turn already ended ends the activity at once.
    let ended = |token: &str| seen.lock().unwrap().iter().any(|d| d.token == token && d.payload["aps"]["event"] == "end");
    call(&base, "PUT", &format!("/api/chats/{chat}/activity"), key, Some(json!({ "token": "ef".repeat(32), "since": 1 }))).await;
    until("the late activity's end", async || ended(&"ef".repeat(32))).await;

    // Answers turned off for all bots, then this bot made an exception; a question still comes throughout.
    let choose = async |choice: Value| {
        let (status, text) = call(&base, "PUT", "/api/push/choices", key, Some(choice)).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str::<Vec<protocol::NoticeChoice>>(&text).unwrap()
    };
    let mut feed = s.connect(None).await;
    let kept = choose(json!({ "kind": "reply", "on": false })).await;
    // The person's open apps are told, as they go by the choices themselves.
    let told = async { while !matches!(feed.next().await, protocol::ServerMsg::NoticeChoicesChanged { .. }) {} };
    tokio::time::timeout(Duration::from_secs(5), told).await.expect("the apps hear that the choices changed");
    assert_eq!(kept, [protocol::NoticeChoice { kind: protocol::NoticeKind::Reply, bot: None, on: false }]);
    let before = alerts(&seen).len();
    s.send(&chat, "k-1", "kapalı").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(alerts(&seen).len(), before, "answers are turned off");
    choose(json!({ "kind": "reply", "bot": row.bot.id, "on": true })).await;
    s.send(&chat, "k-2", "bu bottan gelsin").await;
    until("the exception's notice", async || alerts(&seen).len() > before).await;
    choose(json!({ "kind": "error", "bot": row.bot.id, "on": false })).await;
    let before = alerts(&seen).len();
    s.send(&chat, "k-3", "please fail").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(alerts(&seen).len(), before, "this bot's failures are turned off");
    let kept = choose(json!({ "kind": "error", "bot": row.bot.id })).await;
    assert_eq!(kept.len(), 2, "taken back, the bot is as all are: {kept:?}");
    let (status, _) = call(&base, "PUT", "/api/push/choices", key, Some(json!({ "kind": "weather", "on": false }))).await;
    assert_eq!(status, 400, "a kind this server does not know is refused");
    let (status, _) = call(&base, "PUT", "/api/push/choices", key, Some(json!({ "kind": "reply", "bot": "nobody", "on": false }))).await;
    assert_eq!(status, 404);

    // The phone is removed; the relay forgets it too.
    let (status, _) = call(&base, "DELETE", &format!("/api/push/devices/{}", device.id), key, None).await;
    assert_eq!(status, 204);
    let (_, text) = call(&base, "POST", "/api/push/test", key, None).await;
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["sent"], 0);
    s.shutdown().await;
}

#[tokio::test]
async fn each_phone_hears_in_its_own_language_and_the_last_used_speaks_for_the_person() {
    let (apns, seen) = fake_apns().await;
    let (account, mail, _account_dir) = account_service(&apns).await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let base = format!("http://{}", s.addr);
    link_server(&account, &mail, &base).await;
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;

    // Two phones of the same person, each signed in with a device session of its own.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    for id in ["d-tr", "d-ar"] {
        use sha2::Digest;
        let hash: String = sha2::Sha256::digest(format!("{id}-secret")).iter().map(|b| format!("{b:02x}")).collect();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, 'iPhone', 0, 0)")
            .bind(id)
            .bind(&owner)
            .bind(hash)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    drop(conn);
    let from = |session: &str, lang: &str, method: &str, path: &str, body: Option<Value>| {
        let mut req = reqwest::Client::new()
            .request(method.parse().unwrap(), format!("{base}{path}"))
            .bearer_auth(format!("{session}.{session}-secret"))
            .header("Accept-Language", lang);
        if let Some(b) = body {
            req = req.json(&b);
        }
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.text().await.unwrap())
        }
    };
    let keys = [("d-tr", "tr", [6u8; 32], "ab"), ("d-ar", "ar", [7u8; 32], "cd")];
    for (session, lang, phone_key, token) in keys {
        let seal_key = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, phone_key);
        let body = json!({ "token": token.repeat(32), "sealKey": seal_key, "name": session });
        let (status, text) = from(session, lang, "PUT", "/api/push/device", Some(body)).await;
        assert_eq!(status, 200, "{text}");
    }

    // The test notice, asked from the browser, reaches each phone in the language that phone asks in.
    let (_, text) = call(&base, "POST", "/api/push/test", Some(KEY), None).await;
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["sent"], 2, "{text}");
    until("both notices", async || alerts(&seen).len() >= 2).await;
    for (_, _, phone_key, token) in keys {
        let sent = alerts(&seen).into_iter().find(|d| d.token == token.repeat(32)).unwrap();
        let opened = server::push::open(&phone_key, sent.payload["sealed"].as_str().unwrap()).unwrap();
        let expected = if token == "ab" { "Bildirimler çalışıyor." } else { "الإشعارات تعمل." };
        assert_eq!(opened["b"], expected, "{opened}");
    }

    // The Turkish phone is used last: the person's language is Turkish, before and after a restart, and each phone
    // keeps its own.
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(from("d-tr", "tr", "GET", "/api/push", None).await.0, 200);
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Tr));
    // A computer in use in some other app says nothing of the language the person uses this one in.
    let (status, text) = from("d-ar", "ar", "POST", "/api/push/computer", Some(json!({ "idleSeconds": 0, "shows": "all" }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Tr), "still the phone's");
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Tr), "the device used last names the person's language");
    let before = alerts(&seen).len();
    let (_, text) = call(&base_of(&s), "POST", "/api/push/test", Some(KEY), None).await;
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["sent"], 2, "{text}");
    until("both notices again", async || alerts(&seen).len() >= before + 2).await;
    let again = alerts(&seen).split_off(before);
    let arabic = again.iter().find(|d| d.token == "cd".repeat(32)).unwrap();
    let opened = server::push::open(&[7u8; 32], arabic.payload["sealed"].as_str().unwrap()).unwrap();
    assert_eq!(opened["b"], "الإشعارات تعمل.", "the Arabic phone is still sent Arabic after the restart");
    s.shutdown().await;
}

#[tokio::test]
async fn a_phone_stays_quiet_while_its_person_is_at_a_computer_that_shows_the_news() {
    let (apns, seen) = fake_apns().await;
    let (account, mail, _account_dir) = account_service(&apns).await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let base = base_of(&s);
    link_server(&account, &mail, &base).await;
    let key = Some(KEY);
    let seal_key = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, [3u8; 32]);
    let at = async |idle: u32, shows: &str| -> bool {
        let (status, text) = call(&base, "POST", "/api/push/computer", key, Some(json!({ "idleSeconds": idle, "shows": shows }))).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str::<protocol::AtComputerKept>(&text).unwrap().phones
    };
    assert!(!at(0, "all").await, "there is no phone to keep quiet");
    let (status, text) = call(&base, "PUT", "/api/push/device", key, Some(json!({ "token": "ab".repeat(32), "sealKey": seal_key }))).await;
    assert_eq!(status, 200, "{text}");
    let (_, text) = call(&base, "GET", "/api/push", key, None).await;
    assert_eq!(serde_json::from_str::<protocol::PushDevices>(&text).unwrap().away, Some(protocol::PushAway { after_seconds: Some(30) }));
    let chat = s.chat().await;
    let told = || alerts(&seen).len();
    // One connection for all: a new one is first told of the answers there already are, and would not wait for the next.
    let mut feed = s.connect(None).await;
    let mut answered = async |nonce: &str| {
        s.send(&chat, nonce, "selam").await;
        feed.until_bot_message().await;
    };

    // A touch may be heard of five seconds late, so 35 seconds without one is away. Two seconds short of it: the answer waits, and as nobody touched the computer after it, it goes then.
    assert!(at(33, "all").await);
    answered("q-1").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(told(), 0, "the person may still be there");
    until("the answer once they are away", async || told() == 1).await;

    // A touch after the answer says they were there for it.
    at(28, "all").await;
    answered("q-2").await;
    tokio::time::sleep(Duration::from_millis(5500)).await;
    at(0, "all").await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(told(), 1, "an answer they were there for");

    // One they wrote on after, from the phone, is no news either.
    at(32, "all").await;
    answered("q-5").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    answered("q-6").await;
    until("the last answer", async || told() >= 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(told(), 2, "the answer before what they wrote");

    // A question goes once they are away, unless it was answered meanwhile. One of the bot's own turns asks both.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.runners.close_all().await;
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let mcp_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let ask = |question: &'static str| {
        let (url, mcp_key) = (format!("{base}/mcp"), mcp_key.clone());
        tokio::spawn(async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "ask_user", "arguments": { "questions": [{ "question": question }] } } });
            reqwest::Client::new().post(url).bearer_auth(mcp_key).json(&body).send().await.map(|_| ())
        })
    };
    let waiting = async || s.app.hub.waiting_cards(&chat).await.unwrap();
    at(32, "needsYou").await;
    let first = ask("Hangi gün?");
    until("the first question", async || !waiting().await.is_empty()).await;
    let card = waiting().await.remove(0);
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let answer = json!({ "values": [{ "id": questions[0].id, "values": ["salı"] }] });
    let (status, text) = call(&base, "POST", &format!("/api/cards/{}/answer", card.id), key, Some(answer)).await;
    assert_eq!(status, 200, "{text}");
    first.await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert_eq!(told(), 2, "a question answered at the computer");
    at(33, "needsYou").await;
    let second = ask("Saat kaçta?");
    until("the second question", async || !waiting().await.is_empty()).await;
    assert_eq!(told(), 2);
    until("the question still waiting once they are away", async || told() == 3).await;
    second.abort();
    s.app.runners.close_all().await;

    // A computer that shows only questions leaves answers to the phones, one that shows nothing leaves all of them.
    let other = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap().chat.id;
    for (n, shows) in ["needsYou", "off"].into_iter().enumerate() {
        at(0, shows).await;
        s.send(&other, &format!("q-3{n}"), "selam").await;
        until("an answer the computer does not show", async || told() == 4 + n).await;
    }

    // Asked for, the phones hear at once whatever the person is at; a wait nobody could mean is held to its bounds.
    let choose = async |after: Value| call(&base, "PUT", "/api/push/away", key, Some(json!({ "afterSeconds": after }))).await.1;
    assert_eq!(serde_json::from_str::<protocol::PushAway>(&choose(json!(5)).await).unwrap().after_seconds, Some(30));
    assert_eq!(serde_json::from_str::<protocol::PushAway>(&choose(json!(null)).await).unwrap().after_seconds, None);
    assert!(!at(0, "all").await, "the computer keeps no phone quiet");
    s.send(&other, "q-4", "selam").await;
    until("the answer at once", async || told() == 6).await;

    // Two computers opened with the access key are two: one that shows nothing does not speak for the other.
    choose(json!(30)).await;
    let named = async |idle: u32, shows: &str, name: &str| {
        let body = json!({ "idleSeconds": idle, "shows": shows, "computer": name });
        assert_eq!(call(&base, "POST", "/api/push/computer", key, Some(body)).await.0, 200);
    };
    at(0, "off").await;
    named(0, "all", "mac").await;
    named(0, "off", "pc").await;
    s.send(&other, "q-7", "selam").await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(told(), 6, "the person is at the other computer");

    // Nothing waits past the server's end.
    s.shutdown().await;
    assert_eq!(told(), 7, "the answer that waited");
}

fn base_of(s: &Server) -> String {
    format!("http://{}", s.addr)
}

/// Makes the server at the account service as its signed-in owner and links it with the owner's access key.
async fn link_server(account: &str, mail: &Memory, server: &str) {
    let (status, _) = call(account, "POST", "/v1/signin/start", None, Some(json!({ "email": "ada@example.com" }))).await;
    assert_eq!(status, 204);
    let code = mail.last_to("ada@example.com").unwrap().subject.split(' ').next().unwrap().to_owned();
    let (_, text) = call(account, "POST", "/v1/signin/finish", None, Some(json!({ "email": "ada@example.com", "code": code, "device": "Mac" }))).await;
    let ada: SignedIn = serde_json::from_str(&text).unwrap();
    let (_, text) = call(account, "POST", "/v1/servers", Some(&ada.token), Some(json!({ "name": "Ev" }))).await;
    let link: LinkToken = serde_json::from_str(&text).unwrap();
    let (status, text) = call(server, "POST", "/api/link", Some(KEY), Some(json!({ "service": account, "token": link.token }))).await;
    assert_eq!(status, 200, "{text}");
}
