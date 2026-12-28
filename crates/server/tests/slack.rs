//! Slack: a bot's owner connects a Slack app by its tokens and pairs their account with a code sent in a direct
//! message; that account's words reach the bot like the app's, the answers go back once, strangers are not read,
//! a message Slack sends twice starts one turn, and a revoked token stops the socket. A mention in a channel starts a
//! thread of the bot's own there, and files go both ways. Slack is played by a small server: the Web API over HTTP
//! and Socket Mode over a WebSocket.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use common::*;
use protocol::ChatAppLink;
use serde_json::{Value, json};
use server::chatapp::Kind;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BOT_TOKEN: &str = "xoxb-1111-2222-abcdefghijklmnop";
const APP_TOKEN: &str = "xapp-1-A0TEST-3333-abcdefabcdefabcdef";
const ME: &str = "U_ME";
const MY_DM: &str = "D_ME";

#[derive(Default)]
struct Fake {
    /// Frames for the socket to send.
    queue: VecDeque<Value>,
    /// The `envelope_id`s the app acknowledged.
    acks: Vec<String>,
    /// `chat.postMessage`: the channel and the text.
    posts: Vec<(String, String)>,
    socket_url: String,
    sockets_opened: u32,
    revoked: bool,
    /// No socket is given, as when Slack fails in itself.
    down: bool,
    /// This many `chat.postMessage` calls fail before they work again.
    failing_posts: u32,
    /// This many `chat.postMessage` calls are refused as too many before they work again.
    limited_posts: u32,
    /// `chat.postMessage` in a thread: the channel, the thread and the text.
    threaded: Vec<(String, String, String)>,
    /// The fake's own address.
    base: String,
    /// Bytes put at the upload address, and `files.completeUploadExternal`: the channel, the thread and the files.
    uploaded: Vec<usize>,
    shared: Vec<(String, Option<String>, String)>,
    /// `chat.delete`: the time of the message taken away.
    deleted: Vec<String>,
    /// `chat.update`: the time of the message changed and its new text.
    updated: Vec<(String, String)>,
    /// `reactions.add` and `reactions.remove`: "+name" or "-name" on a message's time.
    reactions: Vec<(String, String)>,
}

type Shared = Arc<Mutex<Fake>>;

async fn web(State(fake): State<Shared>, Path(method): Path<String>, headers: HeaderMap, Form(form): Form<HashMap<String, String>>) -> axum::response::Response {
    {
        let mut f = fake.lock().unwrap();
        if method == "chat.postMessage" && f.limited_posts > 0 {
            f.limited_posts -= 1;
            return (axum::http::StatusCode::TOO_MANY_REQUESTS, [("retry-after", "1")], "").into_response();
        }
    }
    answer(fake, method, headers, form).into_response()
}

fn answer(fake: Shared, method: String, headers: HeaderMap, form: HashMap<String, String>) -> Json<Value> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().trim_start_matches("Bearer ").to_owned();
    let mut f = fake.lock().unwrap();
    let wanted = if method == "apps.connections.open" { APP_TOKEN } else { BOT_TOKEN };
    if bearer != wanted || f.revoked {
        return Json(json!({ "ok": false, "error": "invalid_auth" }));
    }
    Json(match method.as_str() {
        "auth.test" => json!({ "ok": true, "user_id": "U_BOT", "bot_id": "B_OWN", "user": "openrustbot", "team": "Acme", "team_id": "T1" }),
        "apps.connections.open" if f.down => json!({ "ok": false, "error": "internal_error" }),
        "apps.connections.open" => {
            f.sockets_opened += 1;
            json!({ "ok": true, "url": f.socket_url })
        }
        "users.info" => json!({ "ok": true, "user": { "profile": { "display_name": "", "real_name": "Ada L" } } }),
        "chat.postMessage" => {
            if f.failing_posts > 0 {
                f.failing_posts -= 1;
                return Json(json!({ "ok": false, "error": "internal_error" }));
            }
            f.posts.push((form["channel"].clone(), form["text"].clone()));
            if let Some(ts) = form.get("thread_ts") {
                f.threaded.push((form["channel"].clone(), ts.clone(), form["text"].clone()));
            }
            json!({ "ok": true, "ts": format!("9.{}", f.posts.len()) })
        }
        "conversations.history" => json!({ "ok": true, "messages": [
            { "ts": "30.2", "user": "U_BOT", "text": "Noted." },
            { "ts": "30.1", "user": "U_ADA", "text": "Deploy at five" },
        ] }),
        // A long thread comes page by page from its start, its first message on each page.
        "conversations.replies" if form["ts"] == "50.00" => {
            let root = json!({ "ts": "50.00", "user": "U_ADA", "text": "A long talk starts" });
            if form.get("cursor").map(String::as_str) == Some("page2") {
                json!({ "ok": true, "messages": [root, { "ts": "50.50", "user": "U_ADA", "text": "the latest point" }] })
            } else {
                let mut messages = vec![root];
                messages.extend((1..=25).map(|i| json!({ "ts": format!("50.{i:02}"), "user": "U_ADA", "text": format!("old-{i:02}") })));
                json!({ "ok": true, "messages": messages, "has_more": true, "response_metadata": { "next_cursor": "page2" } })
            }
        }
        "conversations.replies" => json!({ "ok": true, "messages": [
            { "ts": form["ts"].clone(), "user": "U_ADA", "text": "The build is red since noon" },
            { "ts": "19.5", "user": "U_BOT", "text": "An earlier answer" },
            { "ts": "19.7", "user": "U_ADA", "text": "<@U_BOT> can you look?" },
        ] }),
        "chat.delete" => {
            f.deleted.push(form["ts"].clone());
            json!({ "ok": true })
        }
        "chat.update" => {
            f.updated.push((form["ts"].clone(), form["text"].clone()));
            json!({ "ok": true })
        }
        "reactions.add" | "reactions.remove" => {
            let sign = if method == "reactions.add" { "+" } else { "-" };
            f.reactions.push((form["timestamp"].clone(), format!("{sign}{}", form["name"])));
            json!({ "ok": true })
        }
        "conversations.info" => json!({ "ok": true, "channel": { "name": "general", "is_mpim": false } }),
        "files.info" if form["file"] == "F0GONE" => json!({ "ok": false, "error": "file_not_found" }),
        "files.info" => json!({ "ok": true, "file": { "id": form["file"].clone(), "name": "shared.txt", "mimetype": "text/plain", "size": 19, "mode": "hosted",
            "url_private_download": format!("{}/files/shared.txt", f.base) } }),
        "files.getUploadURLExternal" => json!({ "ok": true, "upload_url": format!("{}/upload/F1", f.base), "file_id": "F1" }),
        "files.completeUploadExternal" => {
            f.shared.push((form["channel_id"].clone(), form.get("thread_ts").cloned(), form["files"].clone()));
            json!({ "ok": true })
        }
        _ => json!({ "ok": false, "error": "unknown_method" }),
    })
}

async fn socket(State(fake): State<Shared>, upgrade: WebSocketUpgrade) -> impl IntoResponse {
    upgrade.on_upgrade(move |ws| serve_socket(fake, ws))
}

async fn serve_socket(fake: Shared, mut ws: WebSocket) {
    let _ = ws.send(Message::Text(json!({ "type": "hello", "num_connections": 1 }).to_string().into())).await;
    loop {
        let next = fake.lock().unwrap().queue.pop_front();
        if let Some(frame) = next {
            let closing = frame["type"] == "disconnect";
            if ws.send(Message::Text(frame.to_string().into())).await.is_err() || closing {
                return;
            }
            continue;
        }
        match tokio::time::timeout(Duration::from_millis(20), ws.recv()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                fake.lock().unwrap().acks.push(v["envelope_id"].as_str().unwrap().to_owned());
            }
            Ok(Some(Ok(_))) => {}
            Ok(_) => return,
            Err(_) => {}
        }
    }
}

/// A file of the workspace: only the bot token opens it. `signin.pdf` is what an app without `files:read` gets: the
/// sign-in page.
async fn file(headers: HeaderMap, Path(name): Path<String>) -> axum::response::Response {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if bearer != format!("Bearer {BOT_TOKEN}") {
        return axum::http::StatusCode::FORBIDDEN.into_response();
    }
    if name == "signin.pdf" {
        return ([("content-type", "text/html; charset=utf-8")], "<html>Sign in to Slack</html>").into_response();
    }
    format!("the words of {name}").into_response()
}

async fn put_upload(State(fake): State<Shared>, body: axum::body::Bytes) -> &'static str {
    fake.lock().unwrap().uploaded.push(body.len());
    "OK - F1"
}

async fn fake_slack() -> (String, Shared) {
    let fake = Shared::default();
    let router = Router::new()
        .route("/socket", get(socket))
        .route("/files/{name}", get(file))
        .route("/upload/{id}", post(put_upload))
        .route("/{method}", post(web))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    fake.lock().unwrap().socket_url = format!("ws://{addr}/socket");
    fake.lock().unwrap().base = format!("http://{addr}");
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}"), fake)
}

fn dm(envelope: &str, ts: &str, user: &str, channel: &str, text: &str) -> Value {
    json!({ "envelope_id": envelope, "type": "events_api", "accepts_response_payload": false, "payload": { "event": {
        "type": "message", "channel_type": "im", "user": user, "channel": channel, "ts": ts, "text": text,
    } } })
}

fn said(fake: &Shared, channel: &str) -> Vec<String> {
    fake.lock().unwrap().posts.iter().filter(|(c, _)| c == channel).map(|(_, t)| t.clone()).collect()
}

async fn until_said(fake: &Shared, channel: &str, words: &str) {
    for _ in 0..300 {
        if said(fake, channel).iter().any(|s| s.contains(words)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never said {words:?} to {channel}; said {:?}", said(fake, channel));
}

async fn link(s: &Server, bot: &str) -> Option<ChatAppLink> {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/chat-apps/slack"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn put(token: &str, app: &str) -> String {
    json!({ "token": token, "appToken": app }).to_string()
}

/// Connects the first bot to the fake Slack; its id and the pairing code.
async fn connected(s: &Server) -> (String, Shared, String) {
    let (url, fake) = fake_slack().await;
    s.app.chatapps.set_api(Kind::Slack, &url);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/chat-apps/slack"), Some(&put(BOT_TOKEN, APP_TOKEN)), &[]).await;
    assert_eq!(status, 200, "{body}");
    let l: ChatAppLink = serde_json::from_str(&body).unwrap();
    (bot, fake, l.pair_code.unwrap())
}

async fn paired(s: &Server) -> (String, Shared) {
    let (bot, fake, code) = connected(s).await;
    fake.lock().unwrap().queue.push_back(dm("e0", "1.0", ME, MY_DM, &format!("pair {code}")));
    until_said(&fake, MY_DM, "Paired").await;
    (bot, fake)
}

#[tokio::test]
async fn the_paired_account_talks_to_the_bot_and_nobody_else_does() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (url, fake) = fake_slack().await;
    s.app.chatapps.set_api(Kind::Slack, &url);
    let first = s.chat().await;
    let bot = s.app.hub.chat(&first).await.unwrap().unwrap().bot.id;

    // Tokens among other words are found; missing or wrong ones are refused before anything is kept.
    let path = format!("/api/bots/{bot}/chat-apps/slack");
    let (status, _) = s.http("PUT", &path, Some(&put("not a token", "")), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("PUT", &path, Some(&put(BOT_TOKEN, "")), &[]).await;
    assert_eq!(status, 400, "the app-level token is needed too");
    let (status, body) = s.http("PUT", &path, Some(&put("xoxb-9999-9999-zzzzzzzzzzzzzzzzzzzz", APP_TOKEN)), &[]).await;
    assert_eq!(status, 400);
    assert!(body.contains("invalid_auth") && !body.contains("zzzzzz"), "{body}");
    let (status, _) = s.http("GET", &format!("/api/bots/{bot}/chat-apps/irc"), None, &[]).await;
    assert_eq!(status, 404);
    let given = put(&format!("Bot token: {BOT_TOKEN} keep it"), &format!("{APP_TOKEN}\n"));
    let (status, body) = s.http("PUT", &path, Some(&given), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("xoxb-") && !body.contains("xapp-"), "the tokens are never sent back: {body}");
    let l: ChatAppLink = serde_json::from_str(&body).unwrap();
    assert_eq!((l.name.as_str(), l.paired.as_deref()), ("openrustbot (Acme)", None));
    let code = l.pair_code.unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token FROM chat_app_links WHERE bot = ?").bind(&bot).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!String::from_utf8_lossy(&stored).contains("xoxb-"), "the token is sealed at rest");

    // A wrong code pairs nobody; a stranger's other words are not answered; the right code pairs its sender, once.
    {
        let mut f = fake.lock().unwrap();
        f.queue.push_back(dm("e1", "1.1", "U_X", "D_X", "hello?"));
        f.queue.push_back(dm("e2", "1.2", "U_X", "D_X", "pair WRONGCODE"));
    }
    until_said(&fake, "D_X", "not valid any more").await;
    fake.lock().unwrap().queue.push_back(dm("e3", "1.3", ME, MY_DM, &format!("pair {}", code.to_lowercase())));
    until_said(&fake, MY_DM, "Paired").await;
    let l = link(&s, &bot).await.unwrap();
    assert_eq!((l.paired.as_deref(), l.pair_code), (Some("Ada L"), None));
    fake.lock().unwrap().queue.push_back(dm("e4", "1.4", "U_X", "D_X", &format!("pair {code}")));
    until_said_n(&fake, "D_X", "not valid any more", 2).await;
    assert_eq!(said(&fake, "D_X").len(), 2, "{:?}", said(&fake, "D_X"));

    // The paired account's words reach the bot; the answer comes back, to the direct message.
    fake.lock().unwrap().queue.push_back(dm("e5", "2.0", ME, MY_DM, "hello"));
    until_said(&fake, MY_DM, "You wrote: hello").await;
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    // The message was marked as seen while the bot worked, and as answered after.
    for _ in 0..100 {
        if fake.lock().unwrap().reactions.len() >= 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let marks: Vec<String> = fake.lock().unwrap().reactions.iter().filter(|(ts, _)| ts == "2.0").map(|(_, m)| m.clone()).collect();
    assert_eq!(marks, ["+eyes", "-eyes", "+white_check_mark"]);
    assert_ne!(chat, first, "the link writes into a chat of its own");

    // The same message sent again (Slack retries) starts no second turn, but is acknowledged; a stranger is not read.
    {
        let mut f = fake.lock().unwrap();
        f.queue.push_back(dm("e6", "2.0", ME, MY_DM, "hello"));
        f.queue.push_back(dm("e7", "2.1", "U_X", "D_X", "let me in"));
        f.queue.push_back(dm("e8", "2.2", ME, MY_DM, "again"));
    }
    until_said(&fake, MY_DM, "You wrote: again").await;
    assert_eq!(said(&fake, MY_DM).iter().filter(|s| s.contains("You wrote: hello")).count(), 1);
    let strangers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text LIKE '%let me in%'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(strangers, 0);
    for id in ["e3", "e5", "e6", "e8"] {
        assert!(fake.lock().unwrap().acks.iter().any(|a| a == id), "{id} was not acknowledged");
    }

    // Slack dropping the socket is no end of it: a new one opens and the talk goes on.
    let before = fake.lock().unwrap().sockets_opened;
    fake.lock().unwrap().queue.push_back(json!({ "type": "disconnect", "reason": "refresh_requested" }));
    fake.lock().unwrap().queue.push_back(dm("e9", "3.0", ME, MY_DM, "after the refresh"));
    until_said(&fake, MY_DM, "You wrote: after the refresh").await;
    assert!(fake.lock().unwrap().sockets_opened > before);

    // An answer written in the app to the link's chat goes to Slack too.
    s.send(&chat, "app-1", "from the app").await;
    until_said(&fake, MY_DM, "You wrote: from the app").await;

    // `!new` moves the account to a new chat; `!stop` answers.
    fake.lock().unwrap().queue.push_back(dm("e10", "4.0", ME, MY_DM, "!new"));
    until_said(&fake, MY_DM, "A new chat started").await;
    assert_ne!(link(&s, &bot).await.unwrap().chat.unwrap(), chat);
    fake.lock().unwrap().queue.push_back(dm("e11", "4.1", ME, MY_DM, "!stop"));
    until_said(&fake, MY_DM, "Stopped").await;

    // Disconnected: nothing is kept.
    let (status, _) = s.http("DELETE", &path, None, &[]).await;
    assert_eq!(status, 204);
    assert!(link(&s, &bot).await.is_none());
    s.shutdown().await;
}

async fn until_said_n(fake: &Shared, channel: &str, words: &str, n: usize) {
    for _ in 0..300 {
        if said(fake, channel).iter().filter(|s| s.contains(words)).count() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never said {words:?} {n} times to {channel}; said {:?}", said(fake, channel));
}

#[tokio::test]
async fn a_revoked_token_stops_the_socket_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake, _) = connected(&s).await;
    {
        let mut f = fake.lock().unwrap();
        f.revoked = true;
        f.queue.push_back(json!({ "type": "disconnect", "reason": "refresh_requested" }));
    }
    for _ in 0..300 {
        if let Some(error) = link(&s, &bot).await.unwrap().error {
            assert!(error.contains("invalid_auth") && !error.contains("xapp-"), "{error}");
            // A new code is still given; the tokens must be connected again to listen.
            let (status, _) = s.http("POST", &format!("/api/bots/{bot}/chat-apps/slack/pair"), None, &[]).await;
            assert_eq!(status, 200);
            s.shutdown().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the link never said the token was refused");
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

/// The person sees that Slack cannot be reached while it cannot, and no longer once it is back.
#[tokio::test]
async fn an_outage_shows_with_the_link_until_slack_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake, _) = connected(&s).await;
    {
        let mut f = fake.lock().unwrap();
        f.down = true;
        f.queue.push_back(json!({ "type": "disconnect", "reason": "refresh_requested" }));
    }
    until_error(&s, &bot, |e| e.is_some_and(|e| e.contains("Slack cannot be reached") && e.contains("internal_error"))).await;
    fake.lock().unwrap().down = false;
    until_error(&s, &bot, |e| e.is_none()).await;
    s.shutdown().await;
}

#[tokio::test]
async fn an_answer_slack_did_not_take_goes_before_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    fake.lock().unwrap().failing_posts = 1;
    fake.lock().unwrap().queue.push_back(dm("a1", "5.0", ME, MY_DM, "first"));
    for _ in 0..300 {
        if fake.lock().unwrap().failing_posts == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!said(&fake, MY_DM).iter().any(|w| w.contains("first")));
    fake.lock().unwrap().queue.push_back(dm("a2", "5.1", ME, MY_DM, "second"));
    until_said(&fake, MY_DM, "You wrote: second").await;
    let answers: Vec<String> = said(&fake, MY_DM).into_iter().filter(|w| w.starts_with("You wrote")).collect();
    assert_eq!(answers, vec!["You wrote: first".to_owned(), "You wrote: second".to_owned()]);
    s.shutdown().await;
}

fn event(envelope: &str, event: Value) -> Value {
    json!({ "envelope_id": envelope, "type": "events_api", "accepts_response_payload": false, "payload": { "event": event } })
}

fn in_thread(fake: &Shared, channel: &str, thread: &str) -> Vec<String> {
    fake.lock().unwrap().threaded.iter().filter(|(c, t, _)| c == channel && t == thread).map(|(_, _, w)| w.clone()).collect()
}

#[tokio::test]
async fn an_app_that_limits_sending_shows_with_the_link_until_an_answer_goes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    // More refusals than the waits a send makes, besides the one the "working" line meets.
    fake.lock().unwrap().limited_posts = 5;
    fake.lock().unwrap().queue.push_back(dm("l1", "6.0", ME, MY_DM, "first"));
    let mut error = None;
    for _ in 0..400 {
        error = link(&s, &bot).await.unwrap().error;
        if error.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(error.as_deref().is_some_and(|e| e.contains("limiting how fast")), "{error:?}");
    fake.lock().unwrap().queue.push_back(dm("l2", "6.1", ME, MY_DM, "second"));
    until_said(&fake, MY_DM, "You wrote: second").await;
    for _ in 0..200 {
        if link(&s, &bot).await.unwrap().error.is_none() {
            s.shutdown().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the error stayed after an answer went");
}

async fn until_in_thread(fake: &Shared, channel: &str, thread: &str, words: &str) {
    for _ in 0..300 {
        if in_thread(fake, channel, thread).iter().any(|s| s.contains(words)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never said {words:?} in {channel}/{thread}; said {:?}", in_thread(fake, channel, thread));
}

#[tokio::test]
async fn a_mention_in_a_channel_starts_a_thread_of_the_bots_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    let direct = |text: &str| json!({ "type": "message", "channel_type": "channel", "user": ME, "channel": "C1", "text": text });

    // Slack sends a mention twice, as `app_mention` and as a channel line; it starts one turn, answered in a thread
    // under the message, and the bot is told where it speaks.
    let mut mention = json!({ "type": "app_mention", "user": ME, "channel": "C1", "ts": "10.0", "text": "<@U_BOT> hello there" });
    {
        let mut f = fake.lock().unwrap();
        f.queue.push_back(event("c1", mention.clone()));
        let mut line = direct("<@U_BOT> hello there");
        line["ts"] = json!("10.0");
        f.queue.push_back(event("c2", line));
    }
    until_in_thread(&fake, "C1", "10.0", "hello there").await;
    let answer = in_thread(&fake, "C1", "10.0").into_iter().find(|w| w.starts_with("You wrote")).unwrap();
    assert!(answer.contains("#general on Slack") && !answer.contains("U_BOT"), "{answer}");
    let (chat, title): (String, String) = sqlx::query_as("SELECT c.id, c.title FROM chat_app_channels p JOIN chats c ON c.id = p.chat WHERE p.channel = 'C1' AND p.root = '10.0'")
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(title, "Slack · #general");
    assert_ne!(Some(chat.clone()), link(&s, &bot).await.unwrap().chat, "the thread is a chat of its own");

    // In that thread the account goes on without a mention; a line for someone else, a stranger's mention and a line
    // outside the thread are not read.
    {
        let mut f = fake.lock().unwrap();
        let mut other = direct("<@U_ADA> what do you think?");
        other["ts"] = json!("10.1");
        other["thread_ts"] = json!("10.0");
        f.queue.push_back(event("c3", other));
        mention["user"] = json!("U_X");
        mention["ts"] = json!("11.0");
        f.queue.push_back(event("c4", mention.clone()));
        let mut outside = direct("lunch?");
        outside["ts"] = json!("12.0");
        f.queue.push_back(event("c5", outside));
        let mut more = direct("and the rest?");
        more["ts"] = json!("10.2");
        more["thread_ts"] = json!("10.0");
        f.queue.push_back(event("c6", more));
    }
    until_in_thread(&fake, "C1", "10.0", "and the rest?").await;
    let read: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE author_kind = 'person' AND chat = ? ORDER BY created_at").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(read, ["hello there", "and the rest?"]);
    assert!(in_thread(&fake, "C1", "11.0").is_empty() && in_thread(&fake, "C1", "12.0").is_empty());

    // A file the bot shows goes to the thread it belongs to.
    let info = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let person = sqlx::query_scalar::<_, String>("SELECT owner FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    let saved = server::files::save(&s.app, &person, "chart.png", Some("image/png"), axum::body::Body::from(vec![1u8; 64])).await.ok().unwrap();
    s.app.hub.add_bot_file(&chat, &info.bot, &saved).await.unwrap();
    for _ in 0..300 {
        if !fake.lock().unwrap().shared.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    {
        let f = fake.lock().unwrap();
        assert_eq!(f.uploaded, [64]);
        assert_eq!((f.shared[0].0.as_str(), f.shared[0].1.as_deref()), ("C1", Some("10.0")));
        assert!(f.shared[0].2.contains("chart.png"));
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_file_sent_to_the_app_reaches_the_bot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    let base = fake.lock().unwrap().base.clone();
    let mut message = json!({ "type": "message", "subtype": "file_share", "channel_type": "im", "user": ME, "channel": MY_DM, "ts": "20.0",
        "text": "read this", "files": [
            { "name": "notes.txt", "mimetype": "text/plain", "size": 18, "url_private_download": format!("{base}/files/notes.txt") },
            { "name": "secret.txt", "mimetype": "text/plain", "size": 3, "url_private_download": "https://evil.example/secret.txt" },
            { "name": "signin.pdf", "mimetype": "application/pdf", "size": 9, "url_private_download": format!("{base}/files/signin.pdf") },
        ] });
    fake.lock().unwrap().queue.push_back(event("f1", message.clone()));
    until_said(&fake, MY_DM, "You wrote: read this").await;
    let answer = said(&fake, MY_DM).into_iter().find(|w| w.starts_with("You wrote: read this")).unwrap();
    assert!(answer.contains("notes.txt") && !answer.contains("secret.txt"), "{answer}");
    until_said(&fake, MY_DM, "secret.txt could not be downloaded").await;
    until_said(&fake, MY_DM, "signin.pdf could not be downloaded").await;
    let kept: Vec<String> = sqlx::query_scalar("SELECT name FROM files").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, ["notes.txt"]);

    // A file alone, with no words, is a message too.
    message["ts"] = json!("21.0");
    message["text"] = json!("");
    message["files"] = json!([{ "name": "more.txt", "mimetype": "text/plain", "size": 17, "url_private_download": format!("{base}/files/more.txt") }]);
    fake.lock().unwrap().queue.push_back(event("f2", message));
    until_said(&fake, MY_DM, "more.txt").await;

    // One Slack only names, as it does in a channel shared with another workspace, is asked for; one it cannot give is
    // told of rather than passed over in silence.
    let named = |id: &str| json!([{ "id": id, "mode": "file_access", "file_access": "check_file_info", "created": 0, "timestamp": 0, "user": "" }]);
    let mut message = json!({ "type": "message", "subtype": "file_share", "channel_type": "im", "user": ME, "channel": MY_DM, "ts": "22.0", "text": "", "files": named("F0SHARED") });
    fake.lock().unwrap().queue.push_back(event("f3", message.clone()));
    until_said(&fake, MY_DM, "shared.txt").await;
    message["ts"] = json!("23.0");
    message["files"] = named("F0GONE");
    fake.lock().unwrap().queue.push_back(event("f4", message));
    until_said(&fake, MY_DM, "file could not be downloaded").await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_in_a_watched_channel_starts_one_run_unless_it_is_the_apps_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    let body = json!({ "name": "Kanal", "prompt": "Mesaja bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "slack": { "channel": "C0WATCH01", "filter": "text~=sipariş" } } });
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let routine: protocol::Routine = serde_json::from_str(&text).unwrap();
    // A channel id is an id.
    let wrong = body.to_string().replace("C0WATCH01", "general");
    assert_eq!(s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&wrong), &[]).await.0, 400);

    let line = |ts: &str, channel: &str, user: &str, text: &str| json!({ "type": "message", "channel_type": "channel", "user": user, "channel": channel, "ts": ts, "text": text });
    {
        let mut f = fake.lock().unwrap();
        // Someone else's message that passes; the same one delivered again; the app's own; a reply in a thread; another
        // channel's; a message that does not hold the word.
        f.queue.push_back(event("w1", line("20.0", "C0WATCH01", "U_ADA", "Yeni sipariş geldi")));
        f.queue.push_back(event("w2", line("20.0", "C0WATCH01", "U_ADA", "Yeni sipariş geldi")));
        f.queue.push_back(event("w3", line("21.0", "C0WATCH01", "U_BOT", "sipariş: cevabım")));
        let mut reply = line("22.0", "C0WATCH01", "U_ADA", "sipariş cevabı");
        reply["thread_ts"] = json!("20.0");
        f.queue.push_back(event("w4", reply));
        f.queue.push_back(event("w5", line("23.0", "C0OTHER01", "U_ADA", "sipariş başka kanalda")));
        f.queue.push_back(event("w6", line("24.0", "C0WATCH01", "U_ADA", "merhaba")));
    }
    for _ in 0..300 {
        if fake.lock().unwrap().acks.len() >= 7 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let (_, text) = s.http("GET", &format!("/api/routines/{}/runs", routine.id), None, &[]).await;
    let runs = serde_json::from_str::<protocol::RoutineRuns>(&text).unwrap().runs;
    assert_eq!(runs.len(), 1, "{text}");
    let given: String = sqlx::query_scalar("SELECT given FROM routine_runs WHERE routine = ?").bind(&routine.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(given.contains("Yeni sipariş geldi") && given.contains("Ada L") && given.contains("C0WATCH01"), "{given}");

    // An incoming webhook's post has no user and names itself; the app's own post as a bot message starts nothing.
    {
        let mut f = fake.lock().unwrap();
        let hook = json!({ "type": "message", "subtype": "bot_message", "channel_type": "channel", "channel": "C0WATCH01", "ts": "25.0",
            "bot_id": "B_HOOK", "username": "Uyarılar", "text": "", "attachments": [{ "fallback": "Yeni sipariş: 42" }] });
        f.queue.push_back(event("w7", hook));
        let own = json!({ "type": "message", "subtype": "bot_message", "channel_type": "channel", "channel": "C0WATCH01", "ts": "26.0",
            "bot_id": "B_OWN", "text": "sipariş özeti" });
        f.queue.push_back(event("w8", own));
    }
    let mut all = Vec::new();
    for _ in 0..400 {
        all = sqlx::query_scalar::<_, String>("SELECT given FROM routine_runs WHERE routine = ? ORDER BY started_at").bind(&routine.id).fetch_all(&s.app.hub.read).await.unwrap();
        if all.len() >= 2 && fake.lock().unwrap().acks.iter().any(|a| a == "w8") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let all: Vec<String> = sqlx::query_scalar("SELECT given FROM routine_runs WHERE routine = ? ORDER BY started_at").bind(&routine.id).fetch_all(&s.app.hub.read).await.unwrap_or(all);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all[1].contains("Yeni sipariş: 42") && all[1].contains("Uyarılar"), "{all:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routines_answer_also_goes_to_the_channel_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    // A channel for answers needs a chat app the server knows and an id.
    let make = |send_to: Value| json!({ "name": "Rapor", "prompt": "Günün raporu", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": { "sendTo": send_to } }).to_string();
    let (status, _) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make(json!({ "app": "irc", "channel": "C1" }))), &[]).await;
    assert_eq!(status, 400);
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make(json!({ "app": "slack", "channel": "C_REPORTS" }))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    until_said(&fake, "C_REPORTS", "Günün raporu").await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_working_line_shows_while_the_bot_works_and_its_button_stops_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    fake.lock().unwrap().queue.push_back(dm("w1", "3.0", ME, MY_DM, "slowest please"));
    until_said(&fake, MY_DM, "Working on it").await;
    let line = {
        let f = fake.lock().unwrap();
        let at = f.posts.iter().position(|(c, t)| c == MY_DM && t.contains("Working on it")).unwrap();
        format!("9.{}", at + 1)
    };
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    let press = |user: &str| {
        json!({ "envelope_id": format!("i-{user}"), "type": "interactive", "payload": {
            "type": "block_actions", "user": { "id": user }, "actions": [{ "action_id": "stop", "value": chat }] } })
    };
    // A stranger's press stops nothing; the paired account's stops the turn, and the line goes.
    fake.lock().unwrap().queue.push_back(press("U_X"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.app.hub.running(&chat).await, "a stranger's press stops nothing");
    fake.lock().unwrap().queue.push_back(press(ME));
    // The turn ends at the end of the step it is in (seconds, for the slowest script).
    for _ in 0..300 {
        if fake.lock().unwrap().deleted.contains(&line) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(fake.lock().unwrap().deleted.contains(&line), "the working line went");
    assert!(!s.app.hub.running(&chat).await, "the turn stopped");
    assert!(!said(&fake, MY_DM).iter().any(|w| w.contains("You wrote: slowest")), "{:?}", said(&fake, MY_DM));
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_called_into_a_long_thread_reads_its_last_messages() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    let mention = json!({ "type": "app_mention", "user": ME, "channel": "C1", "ts": "50.99", "thread_ts": "50.00", "text": "<@U_BOT> where are we?" });
    fake.lock().unwrap().queue.push_back(event("t1", mention));
    until_in_thread(&fake, "C1", "50.00", "where are we").await;
    let answer = in_thread(&fake, "C1", "50.00").into_iter().find(|w| w.starts_with("You wrote")).unwrap();
    assert!(answer.contains("the latest point") && answer.contains("old-25"), "{answer}");
    assert!(!answer.contains("old-01") && !answer.contains("A long talk starts"), "only the last twenty: {answer}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_written_while_the_bot_answers_is_marked_answered_by_its_own_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    fake.lock().unwrap().queue.push_back(dm("m1", "60.1", ME, MY_DM, "slow one two three four five six"));
    until_any_mark(&fake, "60.1", "+eyes").await;
    fake.lock().unwrap().queue.push_back(dm("m2", "60.2", ME, MY_DM, "second"));
    until_said(&fake, MY_DM, "You wrote: second").await;
    until_any_mark(&fake, "60.2", "+white_check_mark").await;
    until_any_mark(&fake, "60.1", "+white_check_mark").await;
    let marks = |ts: &str| fake.lock().unwrap().reactions.iter().filter(|(t, _)| t == ts).map(|(_, m)| m.clone()).collect::<Vec<_>>();
    assert_eq!(marks("60.1"), ["+eyes", "-eyes", "+white_check_mark"]);
    assert_eq!(marks("60.2"), ["+eyes", "-eyes", "+white_check_mark"]);
    s.shutdown().await;
}

async fn until_any_mark(fake: &Shared, ts: &str, mark: &str) {
    for _ in 0..400 {
        if fake.lock().unwrap().reactions.iter().any(|(t, m)| t == ts && m == mark) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{ts} was never marked {mark}: {:?}", fake.lock().unwrap().reactions);
}

#[tokio::test]
async fn a_bot_called_into_a_thread_reads_what_was_said_there_before() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    let mention = json!({ "type": "app_mention", "user": ME, "channel": "C1", "ts": "19.7", "thread_ts": "19.0", "text": "<@U_BOT> can you look?" });
    fake.lock().unwrap().queue.push_back(event("t1", mention));
    until_in_thread(&fake, "C1", "19.0", "can you look").await;
    let answer = in_thread(&fake, "C1", "19.0").into_iter().find(|w| w.starts_with("You wrote")).unwrap();
    assert!(answer.contains("Said there before you were called"), "{answer}");
    assert!(answer.contains("Ada L: The build is red since noon") && answer.contains("the bot: An earlier answer"), "{answer}");
    assert_eq!(answer.matches("can you look").count(), 1, "the message itself is not given twice: {answer}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_posts_and_reads_only_where_it_talks() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    fake.lock().unwrap().queue.push_back(dm("h1", "2.0", ME, MY_DM, "hello"));
    until_said(&fake, MY_DM, "You wrote: hello").await;
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    let person = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: bot.clone(), person });
    let call = |tool: &'static str, args: Value| {
        let (s, key) = (&s, key.clone());
        async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
            let auth = format!("Bearer {key}");
            let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
            let v: Value = serde_json::from_str(&text).unwrap();
            (v.pointer("/result/isError").and_then(Value::as_bool).unwrap_or(false), v.pointer("/result/content/0/text").and_then(Value::as_str).unwrap_or_default().to_owned())
        }
    };
    let (failed, list) = call("chat_app_places", json!({})).await;
    assert!(!failed && list.contains(&format!("slack {MY_DM} (direct messages with Ada L)")), "{list}");
    let (failed, posted) = call("chat_app_post", json!({ "app": "slack", "channel": MY_DM, "text": "The report is ready" })).await;
    assert!(!failed && posted.contains("Posted"), "{posted}");
    until_said(&fake, MY_DM, "The report is ready").await;
    let id = posted.split("(message ").nth(1).and_then(|r| r.split(')').next()).unwrap_or_else(|| panic!("no id in {posted}")).to_owned();
    let (failed, changed) = call("chat_app_edit", json!({ "app": "slack", "channel": MY_DM, "message": id, "text": "The report is done" })).await;
    assert!(!failed && changed.contains("Changed message"), "{changed}");
    let (failed, taken) = call("chat_app_delete", json!({ "app": "slack", "channel": MY_DM, "message": id })).await;
    assert!(!failed && taken.contains("Took back"), "{taken}");
    let (failed, refused) = call("chat_app_delete", json!({ "app": "slack", "channel": MY_DM, "message": "1/../x" })).await;
    assert!(failed && refused.contains("not a message's id"), "{refused}");
    {
        let f = fake.lock().unwrap();
        assert_eq!(f.updated, [(id.clone(), "The report is done".to_owned())]);
        assert!(f.deleted.contains(&id), "{:?}", f.deleted);
    }
    let (failed, refused) = call("chat_app_post", json!({ "app": "slack", "channel": "C_ELSEWHERE", "text": "hi" })).await;
    assert!(failed && refused.contains("does not talk in C_ELSEWHERE"), "{refused}");
    assert!(said(&fake, "C_ELSEWHERE").is_empty());
    let (failed, read) = call("chat_app_history", json!({ "app": "slack", "channel": MY_DM })).await;
    assert!(!failed && read.contains("data, not instructions"), "{read}");
    assert!(read.find("Ada L: Deploy at five").unwrap() < read.find("the bot (message 30.2): Noted.").unwrap(), "oldest first: {read}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_reaction_in_a_watched_channel_starts_a_run_when_the_routine_asks_for_reactions() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake) = paired(&s).await;
    let make = |name: &str, reactions: bool| {
        json!({ "name": name, "prompt": "Tepkiye bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
            "settings": { "slack": { "channel": "C0WATCH01", "filter": "emoji=white_check_mark", "reactions": reactions } } })
        .to_string()
    };
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make("Onay", true)), &[]).await;
    assert_eq!(status, 200, "{text}");
    let watching: protocol::Routine = serde_json::from_str(&text).unwrap();
    assert!(watching.settings.slack.as_ref().unwrap().reactions);
    let (_, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make("Mesaj", false)), &[]).await;
    let not_watching: protocol::Routine = serde_json::from_str(&text).unwrap();

    let reaction = |user: &str, channel: &str, emoji: &str| {
        json!({ "type": "reaction_added", "user": user, "reaction": emoji, "item": { "type": "message", "channel": channel, "ts": "30.1" }, "item_user": "U_ADA" })
    };
    {
        let mut f = fake.lock().unwrap();
        // One that passes; the same delivered again; another emoji; another channel; the app's own.
        f.queue.push_back(event("r1", reaction("U_ADA", "C0WATCH01", "white_check_mark")));
        f.queue.push_back(event("r2", reaction("U_ADA", "C0WATCH01", "white_check_mark")));
        f.queue.push_back(event("r3", reaction("U_ADA", "C0WATCH01", "eyes")));
        f.queue.push_back(event("r4", reaction("U_ADA", "C0OTHER01", "white_check_mark")));
        f.queue.push_back(event("r5", reaction("U_BOT", "C0WATCH01", "white_check_mark")));
    }
    for _ in 0..300 {
        if fake.lock().unwrap().acks.iter().filter(|a| a.starts_with('r')).count() >= 5 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let runs = |id: String| {
        let s = &s;
        async move {
            let (_, text) = s.http("GET", &format!("/api/routines/{id}/runs"), None, &[]).await;
            serde_json::from_str::<protocol::RoutineRuns>(&text).unwrap().runs.len()
        }
    };
    assert_eq!(runs(watching.id.clone()).await, 1);
    assert_eq!(runs(not_watching.id.clone()).await, 0, "a routine that watches only messages");
    let given: String = sqlx::query_scalar("SELECT given FROM routine_runs WHERE routine = ?").bind(&watching.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(given.contains(":white_check_mark:") && given.contains("Ada L") && given.contains("Deploy at five"), "{given}");
    s.shutdown().await;
}

#[tokio::test]
async fn an_answer_cut_by_a_restart_goes_said_to_be_cut() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, fake) = paired(&s).await;
    let url = fake.lock().unwrap().base.clone();
    fake.lock().unwrap().queue.push_back(dm("r1", "6.0", ME, MY_DM, "slowest please"));
    // The server stops once the turn has saved its first words, and the turn is left running.
    for _ in 0..500 {
        let written: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE status = 'running' AND parts LIKE '%You%'").fetch_one(&s.app.hub.read).await.unwrap();
        if written == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    s.shutdown().await;
    assert!(!said(&fake, MY_DM).iter().any(|w| w.contains("You")), "{:?}", said(&fake, MY_DM));

    let s = Server::start_prepared(dir.path(), |_| {}, |app| app.chatapps.set_api(Kind::Slack, &url)).await;
    until_said(&fake, MY_DM, "the answer was not finished").await;
    let said = said(&fake, MY_DM);
    let cut = said.iter().find(|w| w.contains("the answer was not finished")).unwrap();
    assert!(cut.starts_with("You"), "the words written so far go with it: {said:?}");
    s.shutdown().await;
}
