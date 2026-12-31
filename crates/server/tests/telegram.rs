//! Telegram: a bot's owner connects a Telegram bot by its token and pairs their account with a single-use link;
//! that account's words reach the bot like the app's, the answers go back once, strangers are not read, and a
//! revoked token stops the polling; photos and voice notes reach the bot as files, and the bot's files go back.
//! Telegram is played by a small server here.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use common::*;
use protocol::TelegramLink;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "123456789:AAH-abcdefghijklmnopqrstuvwxyz_0123";
const ME: i64 = 555;
const MY_CHAT: i64 = 777;

#[derive(Default)]
struct Fake {
    updates: Vec<Value>,
    /// Every call but `getUpdates`: the method and its body.
    calls: Vec<(String, Value)>,
    revoked: bool,
    /// This many `sendMessage` calls fail before they work again.
    failing_sends: u32,
    /// This many `sendMessage` calls work before `failing_sends` starts failing them.
    sends_before_failing: u32,
    /// HTML in `sendMessage` is refused as Telegram refuses what it cannot read.
    refuse_html: bool,
    /// Updates are not given, as when Telegram fails in itself.
    down: bool,
    /// How long each `getUpdates` asked to be held, in seconds.
    held: Vec<i64>,
    /// Calls with a file in them: the method and the whole multipart body.
    uploads: Vec<(String, String)>,
}

type Shared = Arc<Mutex<Fake>>;

async fn bot_api(State(fake): State<Shared>, Path((bot, method)): Path<(String, String)>, headers: axum::http::HeaderMap, raw: axum::body::Bytes) -> Json<Value> {
    let token = bot.strip_prefix("bot").unwrap_or_default().to_owned();
    if token != TOKEN || fake.lock().unwrap().revoked {
        return Json(json!({ "ok": false, "error_code": 401, "description": "Unauthorized" }));
    }
    if headers.get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("multipart/form-data")) {
        fake.lock().unwrap().uploads.push((method, String::from_utf8_lossy(&raw).into_owned()));
        return Json(json!({ "ok": true, "result": { "message_id": 2 } }));
    }
    let body: Value = serde_json::from_slice(&raw).unwrap();
    if method == "getUpdates" {
        fake.lock().unwrap().held.push(body["timeout"].as_i64().unwrap());
        if fake.lock().unwrap().down {
            return Json(json!({ "ok": false, "error_code": 502, "description": "Bad Gateway" }));
        }
        let offset = body["offset"].as_i64().unwrap_or(0);
        for _ in 0..20 {
            let ready: Vec<Value> = fake.lock().unwrap().updates.iter().filter(|u| u["update_id"].as_i64().unwrap() >= offset).cloned().collect();
            if !ready.is_empty() {
                return Json(json!({ "ok": true, "result": ready }));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        return Json(json!({ "ok": true, "result": [] }));
    }
    {
        let mut f = fake.lock().unwrap();
        if method == "sendMessage" && f.refuse_html && body["parse_mode"] == "HTML" {
            return Json(json!({ "ok": false, "error_code": 400, "description": "Bad Request: can't parse entities: unexpected end tag" }));
        }
        if method == "sendMessage" && f.sends_before_failing > 0 {
            f.sends_before_failing -= 1;
        } else if method == "sendMessage" && f.failing_sends > 0 {
            f.failing_sends -= 1;
            return Json(json!({ "ok": false, "error_code": 500, "description": "Internal Server Error" }));
        }
    }
    fake.lock().unwrap().calls.push((method.clone(), body.clone()));
    let result = match method.as_str() {
        "getMe" => json!({ "id": 42, "is_bot": true, "first_name": "Leaf", "username": "leaf_test_bot" }),
        "sendMessage" => json!({ "message_id": 1 }),
        "getFile" => json!({ "file_id": body["file_id"], "file_path": format!("media/{}", body["file_id"].as_str().unwrap()) }),
        _ => json!(true),
    };
    Json(json!({ "ok": true, "result": result }))
}

/// A file's bytes, only for this bot's token.
async fn download(Path((bot, path)): Path<(String, String)>) -> (axum::http::StatusCode, Vec<u8>) {
    if bot != format!("bot{TOKEN}") {
        return (axum::http::StatusCode::NOT_FOUND, vec![]);
    }
    (axum::http::StatusCode::OK, format!("the bytes of {path}").into_bytes())
}

async fn fake_telegram() -> (String, Shared) {
    let fake = Shared::default();
    let router = Router::new().route("/file/{bot}/{*path}", get(download)).route("/{bot}/{method}", post(bot_api)).with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, fake)
}

fn message(update: i64, id: i64, from: i64, chat: i64, text: &str) -> Value {
    json!({ "update_id": update, "message": {
        "message_id": id,
        "chat": { "id": chat, "type": "private" },
        "from": { "id": from, "first_name": "Ada", "last_name": "L", "language_code": "tr" },
        "text": text,
    } })
}

/// The words sent to `chat` so far.
fn said(fake: &Shared, chat: i64) -> Vec<String> {
    fake.lock()
        .unwrap()
        .calls
        .iter()
        .filter(|(m, b)| m == "sendMessage" && b["chat_id"].as_i64() == Some(chat))
        .map(|(_, b)| b["text"].as_str().unwrap().to_owned())
        .collect()
}

async fn until_said(fake: &Shared, chat: i64, words: &str) {
    for _ in 0..200 {
        if said(fake, chat).iter().any(|s| s.contains(words)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never said {words:?} to {chat}; said {:?}", said(fake, chat));
}

async fn link(s: &Server, bot: &str) -> Option<TelegramLink> {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/telegram"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn the_paired_account_talks_to_the_bot_and_nobody_else_does() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let first = s.chat().await;
    let bot = s.app.hub.chat(&first).await.unwrap().unwrap().bot.id;

    // A token among other words is found; a wrong one is refused before anything is kept.
    let put = |token: &str| json!({ "token": token }).to_string();
    let (status, _) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&put("not a token")), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&put("987654321:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB")), &[]).await;
    assert_eq!(status, 400);
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&put(&format!("Use this token: {TOKEN} keep it"))), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("AAH-"), "the token is never sent back: {body}");
    let l: TelegramLink = serde_json::from_str(&body).unwrap();
    assert_eq!((l.username.as_str(), l.paired.as_deref()), ("leaf_test_bot", None));
    let pair_link = l.pair_link.unwrap();
    let code = pair_link.strip_prefix("https://t.me/leaf_test_bot?start=").unwrap().to_owned();
    assert!(fake.lock().unwrap().calls.iter().any(|(m, _)| m == "deleteWebhook"));

    // A wrong code pairs nobody; the right one pairs the account that opened it, once.
    fake.lock().unwrap().updates.push(message(1, 10, 999, 999, "/start wrongcode"));
    until_said(&fake, 999, "artık geçerli değil").await;
    fake.lock().unwrap().updates.push(message(2, 11, ME, MY_CHAT, &format!("/start {code}")));
    until_said(&fake, MY_CHAT, "Eşlendi").await;
    let l = link(&s, &bot).await.unwrap();
    assert_eq!((l.paired.as_deref(), l.pair_link), (Some("Ada L"), None));

    // The paired account's words reach the bot; the answer comes back.
    fake.lock().unwrap().updates.push(message(3, 12, ME, MY_CHAT, "hello"));
    until_said(&fake, MY_CHAT, "You wrote: hello").await;
    assert!(fake.lock().unwrap().calls.iter().any(|(m, b)| m == "sendChatAction" && b["chat_id"] == MY_CHAT));
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    assert_ne!(chat, first, "the link writes into a chat of its own");

    // The same update read again starts no second turn; a stranger, even with the old code, is not read.
    fake.lock().unwrap().updates.push(message(4, 12, ME, MY_CHAT, "hello"));
    fake.lock().unwrap().updates.push(message(5, 13, 999, 999, &format!("/start {code}")));
    fake.lock().unwrap().updates.push(message(6, 14, 999, 999, "let me in"));
    fake.lock().unwrap().updates.push(message(7, 15, ME, MY_CHAT, "again"));
    until_said(&fake, MY_CHAT, "You wrote: again").await;
    assert_eq!(said(&fake, MY_CHAT).iter().filter(|s| s.contains("You wrote: hello")).count(), 1);
    assert_eq!(said(&fake, 999).len(), 2, "only the two refusals of a pairing: {:?}", said(&fake, 999));
    let strangers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text LIKE '%let me in%'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(strangers, 0);

    // An answer written in the app to the link's chat goes to Telegram too.
    s.send(&chat, "app-1", "from the app").await;
    until_said(&fake, MY_CHAT, "You wrote: from the app").await;

    // A reached limit is said in Telegram, in the account's language.
    let (status, _) = s.http("PATCH", "/api/settings", Some(&json!({ "monthlyLimitUsd": 0.01 }).to_string()), &[]).await;
    assert_eq!(status, 200);
    fake.lock().unwrap().updates.push(message(8, 16, ME, MY_CHAT, "one more"));
    until_said(&fake, MY_CHAT, "harcama sınırına ulaşıldı").await;

    // `/new` moves the account to a new chat; `/stop` answers.
    fake.lock().unwrap().updates.push(message(9, 17, ME, MY_CHAT, "/new"));
    until_said(&fake, MY_CHAT, "Yeni bir sohbet").await;
    assert_ne!(link(&s, &bot).await.unwrap().chat.unwrap(), chat);
    // A goal that waits between two turns ends with it, as nothing else there could end one.
    let its_chat = link(&s, &bot).await.unwrap().chat.unwrap();
    assert_eq!(s.http("PATCH", "/api/settings", Some(&json!({ "monthlyLimitUsd": 0 }).to_string()), &[]).await.0, 200);
    let goal = json!({ "text": "fail", "command": "make test" }).to_string();
    assert_eq!(s.http("POST", &format!("/api/chats/{its_chat}/goal"), Some(&goal), &[]).await.0, 200);
    for _ in 0..500 {
        if s.app.goals.all().iter().any(|g| matches!(g, protocol::ServerMsg::Goal { goal: Some(g), .. } if g.waits)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(s.app.goals.all().len(), 1);
    fake.lock().unwrap().updates.push(message(10, 18, ME, MY_CHAT, "/stop"));
    until_said(&fake, MY_CHAT, "Durduruldu").await;
    assert!(s.app.goals.all().is_empty());

    // Telegram's Start button pressed again sends no code: the account is told how the chat works, not left unanswered.
    let greetings = |fake: &Shared| said(fake, MY_CHAT).iter().filter(|s| s.contains("Eşlendi")).count();
    assert_eq!(greetings(&fake), 1);
    fake.lock().unwrap().updates.push(message(11, 19, ME, MY_CHAT, "/start"));
    for _ in 0..500 {
        if greetings(&fake) == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(greetings(&fake), 2);

    // Disconnected: nothing is kept.
    let (status, _) = s.http("DELETE", &format!("/api/bots/{bot}/telegram"), None, &[]).await;
    assert_eq!(status, 204);
    assert!(link(&s, &bot).await.is_none());
    s.shutdown().await;
}

/// Waits until the link's error is as `is` wants it.
async fn until_error(s: &Server, bot: &str, is: impl Fn(Option<&str>) -> bool) {
    let mut error = None;
    for _ in 0..800 {
        error = link(s, bot).await.unwrap().error;
        if is(error.as_deref()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the link shows {error:?}");
}

/// The person sees that Telegram cannot be reached while it cannot, and no longer once it is back.
#[tokio::test]
async fn an_outage_shows_with_the_link_until_telegram_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&json!({ "token": TOKEN }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    fake.lock().unwrap().down = true;
    until_error(&s, &bot, |e| e.is_some_and(|e| e.contains("Telegram cannot be reached") && e.contains("Bad Gateway"))).await;
    fake.lock().unwrap().down = false;
    until_error(&s, &bot, |e| e.is_none()).await;
    assert!(fake.lock().unwrap().held.contains(&0), "back, it is seen at once");
    s.shutdown().await;
}

/// Another program on the same token is met only by a poll that waits: one answered at once would take the warning back
/// while the two still take each other's messages.
#[tokio::test]
async fn a_conflict_is_taken_back_only_by_a_poll_that_waited() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&json!({ "token": TOKEN }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE telegram_links SET error = 'Another program reads this bot'").execute(&mut conn).await.unwrap();
    until_error(&s, &bot, |e| e.is_none()).await;
    let held = fake.lock().unwrap().held.clone();
    assert!(!held.is_empty() && held.iter().all(|h| *h > 0), "{held:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_revoked_token_stops_the_polling_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&json!({ "token": TOKEN }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    fake.lock().unwrap().revoked = true;
    for _ in 0..200 {
        if let Some(error) = link(&s, &bot).await.unwrap().error {
            assert!(error.contains("Unauthorized"), "{error}");
            // A new pairing link is still given; the token must be connected again to listen.
            let (status, _) = s.http("POST", &format!("/api/bots/{bot}/telegram/pair"), None, &[]).await;
            assert_eq!(status, 200);
            s.shutdown().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the link never said the token was refused");
}

/// Connects and pairs the first bot; its id and the fake Telegram.
async fn paired(s: &Server) -> (String, Shared) {
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&json!({ "token": TOKEN }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let l: TelegramLink = serde_json::from_str(&body).unwrap();
    let code = l.pair_link.unwrap().rsplit('=').next().unwrap().to_owned();
    fake.lock().unwrap().updates.push(message(1, 10, ME, MY_CHAT, &format!("/start {code}")));
    until_said(&fake, MY_CHAT, "Eşlendi").await;
    (bot, fake)
}

#[tokio::test]
async fn an_answer_shows_its_markdown_as_telegram_draws_it_and_goes_plain_when_it_cannot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    fake.lock().unwrap().updates.push(message(50, 50, ME, MY_CHAT, "say \"**Done** with `a<b>`\""));
    until_said(&fake, MY_CHAT, "<b>Done</b> with <code>a&lt;b&gt;</code>").await;
    let sent = fake.lock().unwrap().calls.iter().rev().find(|(m, _)| m == "sendMessage").unwrap().1.clone();
    assert_eq!(sent["parse_mode"], "HTML");
    // What Telegram cannot read goes as it was written.
    fake.lock().unwrap().refuse_html = true;
    fake.lock().unwrap().updates.push(message(51, 51, ME, MY_CHAT, "say \"**Plain** now\""));
    until_said(&fake, MY_CHAT, "**Plain** now").await;
    s.shutdown().await;
}

#[tokio::test]
async fn an_answer_telegram_did_not_take_goes_before_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    fake.lock().unwrap().failing_sends = 1;
    fake.lock().unwrap().updates.push(message(2, 11, ME, MY_CHAT, "first"));
    for _ in 0..200 {
        if fake.lock().unwrap().failing_sends == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!said(&fake, MY_CHAT).iter().any(|w| w.contains("first")));
    fake.lock().unwrap().updates.push(message(3, 12, ME, MY_CHAT, "second"));
    until_said(&fake, MY_CHAT, "You wrote: second").await;
    let answers: Vec<String> = said(&fake, MY_CHAT).into_iter().filter(|w| w.starts_with("You wrote")).collect();
    assert_eq!(answers, vec!["You wrote: first".to_owned(), "You wrote: second".to_owned()]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_long_answer_cut_off_goes_on_from_the_piece_that_did_not_go() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    {
        let mut f = fake.lock().unwrap();
        // The answer goes in two pieces: the first is taken, the second is not.
        f.sends_before_failing = 1;
        f.failing_sends = 1;
    }
    // Telegram counts an emoji as two, so this is past one piece's length with half the letters to stream.
    let long = format!("{}son", "🌿".repeat(2100));
    fake.lock().unwrap().updates.push(message(2, 11, ME, MY_CHAT, &long));
    // The test agent streams a long answer a few letters at a time, so it takes a while.
    for _ in 0..2400 {
        if fake.lock().unwrap().failing_sends == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    fake.lock().unwrap().updates.push(message(3, 12, ME, MY_CHAT, "second"));
    until_said(&fake, MY_CHAT, "You wrote: second").await;
    let said = said(&fake, MY_CHAT);
    assert_eq!(said.iter().filter(|w| w.starts_with("You wrote: 🌿")).count(), 1, "its start went once: {said:?}");
    assert_eq!(said.iter().filter(|w| w.ends_with("son")).count(), 1, "its end went once: {said:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_removed_persons_account_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    let person: String = sqlx::query_scalar("SELECT person FROM telegram_links WHERE bot = ?").bind(&bot).fetch_one(&s.app.hub.read).await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE people SET removed_at = 1 WHERE id = ?").bind(&person).execute(&mut conn).await.unwrap();
    fake.lock().unwrap().updates.push(message(2, 11, ME, MY_CHAT, "still here?"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text LIKE '%still here%'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(taken, 0);
    assert!(!said(&fake, MY_CHAT).iter().any(|w| w.contains("still here")));
    s.shutdown().await;
}

#[tokio::test]
async fn photos_and_voice_notes_reach_the_bot_and_its_files_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_telegram().await;
    s.app.telegram.set_api(&url);
    let first = s.chat().await;
    let bot = s.app.hub.chat(&first).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/telegram"), Some(&json!({ "token": TOKEN }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let code = serde_json::from_str::<TelegramLink>(&body).unwrap().pair_link.unwrap().rsplit('=').next().unwrap().to_owned();
    fake.lock().unwrap().updates.push(message(1, 10, ME, MY_CHAT, &format!("/start {code}")));
    until_said(&fake, MY_CHAT, "Eşlendi").await;

    // A photo with a caption: the largest size is taken, and the caption is the message.
    let mut photo = message(2, 11, ME, MY_CHAT, "");
    photo["message"].as_object_mut().unwrap().remove("text");
    photo["message"]["caption"] = json!("what is this?");
    photo["message"]["photo"] = json!([{ "file_id": "small", "file_size": 10 }, { "file_id": "big", "file_size": 900 }]);
    fake.lock().unwrap().updates.push(photo);
    until_said(&fake, MY_CHAT, "You wrote: what is this?").await;
    let answer = said(&fake, MY_CHAT).into_iter().find(|w| w.starts_with("You wrote: what is this?")).unwrap();
    assert!(answer.contains("photo-11.jpg"), "{answer}");

    // A voice note alone is a message too: the sound file it is; one too large is named, not taken.
    let mut voice = message(3, 12, ME, MY_CHAT, "");
    voice["message"].as_object_mut().unwrap().remove("text");
    voice["message"]["voice"] = json!({ "file_id": "v1", "mime_type": "audio/ogg", "file_size": 30 });
    voice["message"]["document"] = json!({ "file_id": "huge", "file_name": "film.mov", "file_size": 900_000_000 });
    fake.lock().unwrap().updates.push(voice);
    until_said(&fake, MY_CHAT, "voice-12.ogg").await;
    until_said(&fake, MY_CHAT, "film.mov").await;
    let kept: Vec<(String, String)> = sqlx::query_as("SELECT name, mime FROM files ORDER BY created_at").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, [("photo-11.jpg".to_owned(), "image/jpeg".to_owned()), ("voice-12.ogg".to_owned(), "audio/ogg".to_owned())]);
    assert!(!fake.lock().unwrap().calls.iter().any(|(m, b)| m == "getFile" && b["file_id"] == "huge"), "too large to ask for");

    // A picture the bot shows goes back as a photo, anything else as a document.
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    for (name, mime) in [("shot.png", "image/png"), ("report.pdf", "application/pdf")] {
        let saved = server::files::save(&s.app, &row.owner, name, Some(mime), axum::body::Body::from(vec![1u8; 64])).await.ok().unwrap();
        s.app.hub.add_bot_file(&chat, &row.bot, &saved).await.unwrap();
    }
    for _ in 0..200 {
        if fake.lock().unwrap().uploads.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let uploads = fake.lock().unwrap().uploads.clone();
    assert_eq!(uploads.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), ["sendPhoto", "sendDocument"]);
    assert!(uploads[0].1.contains("shot.png") && uploads[0].1.contains(&MY_CHAT.to_string()));
    assert!(uploads[1].1.contains("report.pdf"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_telegram_voice_note_reaches_the_bot_as_the_words_said() {
    use axum::routing::post as post_route;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    // The person's speech-to-text provider, which only answers.
    let router = Router::new().route("/v1/audio/transcriptions", post_route(|| async { Json(json!({ "text": "meet at noon" })) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (status, body) = s.http("PUT", "/api/providers/custom", Some(&json!({ "key": "own-key", "baseUrl": base }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", "/api/voice", Some(&json!({ "transcription": "custom/whisper-1" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");

    let (_, fake) = paired(&s).await;
    let mut voice = message(3, 12, ME, MY_CHAT, "");
    voice["message"].as_object_mut().unwrap().remove("text");
    voice["message"]["voice"] = json!({ "file_id": "v1", "mime_type": "audio/ogg", "file_size": 30 });
    fake.lock().unwrap().updates.push(voice);
    until_said(&fake, MY_CHAT, "meet at noon").await;
    let answer = said(&fake, MY_CHAT).into_iter().find(|w| w.contains("meet at noon")).unwrap();
    assert!(answer.contains("🎤 meet at noon") && answer.contains("voice-12.ogg"), "{answer}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_step_waiting_for_approval_is_asked_with_buttons_and_a_press_answers_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    s.app.hub.update_bot(&bot, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    fake.lock().unwrap().updates.push(message(60, 60, ME, MY_CHAT, "run permit Bash \"git status -s\""));
    let mut asked = None;
    for _ in 0..300 {
        asked = fake.lock().unwrap().calls.iter().find(|(m, b)| m == "sendMessage" && b.get("reply_markup").is_some()).map(|(_, b)| b.clone());
        if asked.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let asked = asked.expect("the question with buttons");
    assert!(asked["text"].as_str().unwrap().contains("git status -s"), "{asked}");
    let rows = asked["reply_markup"]["inline_keyboard"].as_array().unwrap();
    let allow = rows.iter().map(|r| &r[0]).find(|b| b["text"] == "İzin ver" || b["text"] == "Allow").unwrap_or_else(|| panic!("{rows:?}"));
    let data = allow["callback_data"].as_str().unwrap().to_owned();
    // Someone else's press does nothing; the paired account's answers the card.
    let press = |update: i64, from: i64| json!({ "update_id": update, "callback_query": { "id": format!("q{update}"), "from": { "id": from }, "data": data, "message": { "message_id": 9, "chat": { "id": MY_CHAT }, "text": "asked" } } });
    fake.lock().unwrap().updates.push(press(61, 999));
    fake.lock().unwrap().updates.push(press(62, ME));
    until_said(&fake, MY_CHAT, "permit: allowed").await;
    let calls = fake.lock().unwrap().calls.clone();
    assert!(calls.iter().any(|(m, b)| m == "answerCallbackQuery" && b["callback_query_id"] == "q61" && b.get("text").is_none()), "{calls:?}");
    assert!(calls.iter().any(|(m, b)| m == "editMessageText" && b["message_id"] == 9), "{calls:?}");
    // A second press finds it answered.
    fake.lock().unwrap().updates.push(press(63, ME));
    for _ in 0..200 {
        if fake.lock().unwrap().calls.iter().any(|(m, b)| m == "answerCallbackQuery" && b["callback_query_id"] == "q63") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let last = fake.lock().unwrap().calls.iter().rev().find(|(m, b)| m == "answerCallbackQuery" && b["callback_query_id"] == "q63").map(|(_, b)| b.clone()).unwrap();
    assert!(last["text"].as_str().unwrap().contains("cevaplandı") || last["text"].as_str().unwrap().contains("answered"), "{last}");
    s.shutdown().await;
}

/// What a bot is told to do for good is not approved by the part of it a message holds: a long one waits in the app.
#[tokio::test]
async fn a_yes_to_more_than_a_message_holds_is_asked_in_the_app_only() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    fake.lock().unwrap().updates.push(message(70, 70, ME, MY_CHAT, &format!("slowest {}", "word ".repeat(80))));
    let mut running = None;
    for _ in 0..300 {
        let (_, body) = s.http("GET", "/api/state", None, &[]).await;
        let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
        for c in &state.chats {
            if s.app.hub.running(&c.id).await {
                running = Some((c.id.clone(), state.me.id.clone()));
            }
        }
        if running.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (chat, person) = running.expect("the turn the message began");
    let caller = server::mcp::Caller { chat, bot, person };
    let ask = |question: &'static str, detail: String| {
        let (app, caller) = (s.app.clone(), caller.clone());
        tokio::spawn(async move { server::cards::confirm_whole(&app, &caller, question, &detail, i18n::Key::BotSkillAllow.into(), i18n::Key::BotSkillDeny.into()).await })
    };
    let mut feed = s.connect(None).await;
    // One card at a time waits in a chat: the first is skipped before the next is asked.
    for (question, detail, buttons) in [("Uzun beceri?", "kural ".repeat(1000), false), ("Kısa beceri?", "tek kural".to_owned(), true)] {
        let asking = ask(question, detail);
        until_said(&fake, MY_CHAT, question).await;
        let sent = fake.lock().unwrap().calls.iter().find(|(m, b)| m == "sendMessage" && b["text"].as_str().unwrap().contains(question)).unwrap().1.clone();
        assert_eq!(sent.get("reply_markup").is_some(), buttons, "{sent}");
        assert_eq!(sent["text"].as_str().unwrap().contains("uygulamada okuyup"), !buttons, "{sent}");
        let card = loop {
            if let protocol::ServerMsg::Card { card, .. } = feed.next().await
                && card.state == protocol::CardState::Pending
            {
                break card.id;
            }
        };
        assert_eq!(s.http("POST", &format!("/api/cards/{card}/skip"), None, &[]).await.0, 200);
        assert!(matches!(asking.await.unwrap().unwrap(), server::cards::Confirmed::No));
    }
    s.shutdown().await;
}

fn group_message(update: i64, id: i64, from: i64, text: &str, extra: Value) -> Value {
    let mut m = json!({
        "message_id": id,
        "chat": { "id": GROUP, "type": "supergroup", "is_forum": true },
        "from": { "id": from, "first_name": "Ada", "language_code": "tr" },
        "text": text,
    });
    for (k, v) in extra.as_object().unwrap() {
        m[k] = v.clone();
    }
    json!({ "update_id": update, "message": m })
}

const GROUP: i64 = -100_900;

#[tokio::test]
async fn in_a_group_the_bot_answers_the_paired_account_when_spoken_to_in_a_chat_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    let calls_to_group = |fake: &Shared| fake.lock().unwrap().calls.iter().filter(|(m, b)| m == "sendMessage" && b["chat_id"] == GROUP).count();
    fake.lock().unwrap().updates.push(message(59, 59, ME, MY_CHAT, "say \"private first\""));
    until_said(&fake, MY_CHAT, "private first").await;
    let private: String = sqlx::query_scalar("SELECT chat FROM telegram_links").fetch_one(&s.app.hub.read).await.unwrap();

    // Words not for the bot, and someone else naming it, are not read.
    fake.lock().unwrap().updates.push(group_message(60, 60, ME, "lunch at noon?", json!({})));
    fake.lock().unwrap().updates.push(group_message(61, 61, 999, "@leaf_test_bot say \"stranger\"", json!({})));
    // The paired account names the bot in a forum topic: the answer goes to that topic, as a reply to its message.
    fake.lock().unwrap().updates.push(group_message(62, 62, ME, "@leaf_test_bot say \"in the topic\"", json!({ "message_thread_id": 7, "is_topic_message": true })));
    until_said(&fake, GROUP, "in the topic").await;
    let sent = fake.lock().unwrap().calls.iter().rev().find(|(m, b)| m == "sendMessage" && b["chat_id"] == GROUP).unwrap().1.clone();
    assert_eq!(sent["message_thread_id"], 7);
    assert_eq!(sent["reply_parameters"]["message_id"], 62);
    assert!(said(&fake, GROUP).iter().all(|w| !w.contains("stranger") && !w.contains("lunch")), "{:?}", said(&fake, GROUP));
    // The topic has a chat of its own, apart from the private one.
    let topic: String = sqlx::query_scalar("SELECT chat FROM telegram_group_chats WHERE tg_thread = 7").fetch_one(&s.app.hub.read).await.unwrap();
    assert_ne!(topic, private);

    // Answering the bot's message is speaking to it too; outside a topic the group has another chat.
    let reply = json!({ "reply_to_message": { "message_id": 1, "from": { "id": 42, "is_bot": true, "username": "leaf_test_bot" } } });
    fake.lock().unwrap().updates.push(group_message(63, 63, ME, "say \"answered\"", reply));
    until_said(&fake, GROUP, "answered").await;
    let sent = fake.lock().unwrap().calls.iter().rev().find(|(m, b)| m == "sendMessage" && b["chat_id"] == GROUP).unwrap().1.clone();
    assert!(sent.get("message_thread_id").is_none(), "{sent}");
    assert_eq!(sent["reply_parameters"]["message_id"], 63);

    // What is said in the private chat, from the app or from Telegram, is answered there and not in the group.
    let before = calls_to_group(&fake);
    s.send(&private, "from-the-app", "say \"from the app\"").await;
    until_said(&fake, MY_CHAT, "from the app").await;
    fake.lock().unwrap().updates.push(message(64, 64, ME, MY_CHAT, "say \"private again\""));
    until_said(&fake, MY_CHAT, "private again").await;
    let sent = fake.lock().unwrap().calls.iter().rev().find(|(m, b)| m == "sendMessage" && b["chat_id"] == MY_CHAT).unwrap().1.clone();
    assert!(sent.get("message_thread_id").is_none() && sent.get("reply_parameters").is_none(), "{sent}");
    assert_eq!(calls_to_group(&fake), before);
    s.shutdown().await;
}

/// What the routine's runs were given, in the order they started.
async fn given(s: &Server, routine: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT s.output FROM routine_step_runs s JOIN routine_runs r ON r.id = s.run WHERE r.routine = ? AND s.position = 0 AND s.output <> '' ORDER BY r.rowid")
        .bind(routine)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
}

async fn until_given(s: &Server, routine: &str, count: usize) -> Vec<String> {
    for _ in 0..400 {
        let all = given(s, routine).await;
        if all.len() >= count {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{count} runs never came: {:?}", given(s, routine).await);
}

#[tokio::test]
async fn a_message_of_the_group_a_routine_names_starts_it_whoever_wrote_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    let make = |settings: Value| {
        let body = json!({ "name": "Orders", "prompt": "Read it.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings }).to_string();
        let (s, path) = (&s, format!("/api/bots/{bot}/routines"));
        async move { s.http("POST", &path, Some(&body), &[]).await }
    };
    // A person's number and a title are no group.
    for chat in ["555", "Orders", ""] {
        let (status, body) = make(json!({ "telegram": { "chat": chat, "filter": "" } })).await;
        assert_eq!(status, 400, "{chat}: {body}");
    }
    // The group tells its number to the paired account, and to nobody else.
    fake.lock().unwrap().updates.push(group_message(70, 70, 999, "/id@leaf_test_bot", json!({})));
    fake.lock().unwrap().updates.push(group_message(71, 71, ME, "/id@Leaf_Test_Bot", json!({})));
    until_said(&fake, GROUP, &GROUP.to_string()).await;
    assert_eq!(said(&fake, GROUP).len(), 1);

    let (status, body) = make(json!({ "telegram": { "chat": GROUP.to_string(), "filter": "text~=order" } })).await;
    assert_eq!(status, 200, "{body}");
    let routine = serde_json::from_str::<protocol::Routine>(&body).unwrap().id;
    let mut elsewhere = group_message(72, 72, 999, "an order in a group of someone else", json!({}));
    elsewhere["message"]["chat"]["id"] = json!(-100_901);
    fake.lock().unwrap().updates.extend([
        elsewhere,
        group_message(73, 73, 999, "lunch?", json!({})),
        group_message(74, 74, 999, "a new order: 3 boxes", json!({})),
        // The same message read twice, and the bot spoken to by its person, start nothing more.
        group_message(75, 74, 999, "a new order: 3 boxes", json!({})),
        group_message(76, 76, ME, "@leaf_test_bot say \"the order is in\"", json!({})),
    ]);
    until_said(&fake, GROUP, "the order is in").await;
    let runs = until_given(&s, &routine, 1).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].contains("3 boxes") && runs[0].contains("From: Ada") && runs[0].contains("<given>"), "{}", runs[0]);

    // The group is given another number: the routine goes on with it, though a setting of its own would be refused now.
    let mut db: sqlx::SqliteConnection = sqlx::Connection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE routines SET settings = json_set(settings, '$.whatsapp', json('{\"link\":\"gone\",\"filter\":\"\"}')) WHERE id = ?")
        .bind(&routine)
        .execute(&mut db)
        .await
        .unwrap();
    let new = GROUP - 5;
    let mut after = group_message(78, 1, 999, "an order after the move", json!({}));
    after["message"]["chat"]["id"] = json!(new);
    fake.lock().unwrap().updates.extend([json!({ "update_id": 77, "message": { "message_id": 77, "chat": { "id": GROUP, "type": "group" }, "from": { "id": 999 }, "migrate_to_chat_id": new } }), after]);
    let runs = until_given(&s, &routine, 2).await;
    assert!(runs[1].contains("after the move"), "{runs:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_watches_a_telegram_group_only_with_a_telegram_bot_to_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Orders", "prompt": "Read it.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": { "telegram": { "chat": "@leaf_team" } } }).to_string();
    let (status, answer) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body), &[]).await;
    assert!(status == 400 && answer.contains("Telegram"), "{answer}");
    s.shutdown().await;
}
