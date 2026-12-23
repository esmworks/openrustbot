//! A bot uses the screen of the server's own machine only while the desktop app there offers it and in a turn the
//! person's own message started: the app takes each step and sends the screen back, a bot not offered or a chat of
//! someone else's gets none of the tools, a turn the person did not start gets refused, and a link that closes takes
//! them away. On a server elsewhere only an app that asks the person itself is taken, and each person's is their own. The bot's own computer is not started for it. The app is played by a WebSocket of the test's own.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use base64::Engine;
use common::*;
use futures_util::{SinkExt, StreamExt};
use protocol::computer::{MacAlways, MacAsk, MacStep, MacTell, THIS_MAC_PATH};
use protocol::{Card, CardSpec, CardState, ServerMsg};
use serde_json::{Value, json};
use sha2::Digest;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(s: &Server) -> Result<Socket, tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{}{THIS_MAC_PATH}", s.addr.port()).into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {KEY}").parse().unwrap());
    tokio_tungstenite::connect_async(req).await.map(|(ws, _)| ws)
}

async fn tell(ws: &mut Socket, what: &MacTell) {
    ws.send(tungstenite::Message::Text(serde_json::to_string(what).unwrap().into())).await.unwrap();
}

async fn caller(s: &Server, person: Option<&str>) -> (String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller {
        chat,
        bot: row.bot.id.clone(),
        person: person.map_or(row.owner.clone(), str::to_owned),
    });
    (key, row.bot.id.clone())
}

async fn rpc(s: &Server, key: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn mac_tools(s: &Server, key: &str) -> Vec<String> {
    let r = rpc(s, key, "tools/list", json!({})).await;
    r["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).filter(|n| n.starts_with("mac_")).map(str::to_owned).collect()
}

/// Waits until the server's tools for `key` are `want`, as an offer or a closed link is taken in.
async fn tools_become(s: &Server, key: &str, want: bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while mac_tools(s, key).await.is_empty() == want {
        assert!(Instant::now() < end, "the screen's tools did not {}", if want { "come" } else { "go" });
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn next_text(ws: &mut Socket) -> String {
    loop {
        if let tungstenite::Message::Text(t) = ws.next().await.unwrap().unwrap() {
            return t.to_string();
        }
    }
}

async fn next_ask(ws: &mut Socket) -> MacAsk {
    serde_json::from_str(&next_text(ws).await).unwrap()
}

/// Takes the next step the app is sent, as a look, and answers it with a small picture.
async fn look_taken(ws: &mut Socket) {
    let ask = next_ask(ws).await;
    assert_eq!(ask.step, MacStep::Look);
    let png = base64::engine::general_purpose::STANDARD.encode(b"png");
    tell(ws, &MacTell::Done { id: ask.id, png, width: 10, height: 10 }).await;
}

async fn pending(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn answer(s: &Server, card: &Card, choice: &str) {
    let body = json!({ "values": [{ "id": "allow", "values": [choice] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

fn asked(card: &Card) -> String {
    match &card.spec {
        CardSpec::Question { questions } => questions[0].question.clone(),
        other => panic!("not a question: {other:?}"),
    }
}

/// A docker that only notes it was called, so a test sees whether a bot's own computer was started.
fn noting_docker(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let (bin, called) = (dir.join("docker"), dir.join("docker-called"));
    std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", called.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    (bin, called)
}

async fn turn_runs(s: &Server, chat: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !s.app.hub.running(chat).await {
        assert!(Instant::now() < end, "the person's turn did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn refused(s: &Server, key: &str, name: &str, args: Value) -> String {
    let r = rpc(s, key, "tools/call", json!({ "name": name, "arguments": args })).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    r["result"]["content"][0]["text"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_bot_offered_by_the_app_takes_steps_on_its_screen_only_in_the_persons_own_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    let (docker, docker_called) = noting_docker(dir.path());
    s.app.computers.use_docker(docker);
    let (key, bot) = caller(&s, None).await;
    let chat = s.chat().await;
    let (stranger, _) = caller(&s, Some("someone-else")).await;
    assert!(mac_tools(&s, &key).await.is_empty(), "nothing is offered before the app is");

    let mut app = open(&s).await.unwrap();
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone(), "not-the-persons-bot".into()], ask: false, here: false }).await;
    tools_become(&s, &key, true).await;
    assert_eq!(mac_tools(&s, &key).await, ["mac_screenshot", "mac_click", "mac_type", "mac_key", "mac_scroll", "mac_drag"]);
    assert!(mac_tools(&s, &stranger).await.is_empty(), "a chat of someone the bot is shared with gets none");
    let between = refused(&s, &key, "mac_screenshot", json!({})).await;
    assert!(between.contains("only in a turn their own message"), "no turn runs: {between}");

    s.send(&chat, "n1", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    let call = rpc(&s, &key, "tools/call", json!({ "name": "mac_click", "arguments": { "x": 30, "y": 40, "double": true } }));
    let answer = async {
        let ask = next_ask(&mut app).await;
        assert_eq!(ask.bot, bot);
        assert!(matches!(ask.step, MacStep::Click { x: 30, y: 40, count: 2, .. }), "{:?}", ask.step);
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG picture");
        tell(&mut app, &MacTell::Done { id: ask.id, png, width: 1440, height: 900 }).await;
    };
    let (clicked, ()) = tokio::join!(call, answer);
    let content = &clicked["result"]["content"];
    assert_eq!(content[0]["text"], "The person's screen (1440x900 pixels).", "{clicked}");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap(), b"\x89PNG picture");

    let refuse = async {
        let failed = next_ask(&mut app).await;
        tell(&mut app, &MacTell::Failed { id: failed.id, why: "The app has no leave to move the mouse.".into() }).await;
    };
    let (said, ()) = tokio::join!(rpc(&s, &key, "tools/call", json!({ "name": "mac_key", "arguments": { "key": "return" } })), refuse);
    assert_eq!(said["result"]["isError"], true);
    assert!(said["result"]["content"][0]["text"].as_str().unwrap().contains("no leave"), "{said}");

    assert!(!refused(&s, &stranger, "mac_screenshot", json!({})).await.is_empty());
    // A page's message that comes while the person's own turn runs waits for a turn of its own and leaves this one
    // the person's.
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let owner = s.app.hub.person(&row.owner).await.unwrap().unwrap();
    let paged = s.app.hub.add_person_message_with(&chat, &owner, "page-1", "slowest from a page", &[], None).await.unwrap();
    s.app.this_mac.page_spoke(&chat, &paged.message.id);
    s.app.runners.send(&row, server::runner::Command::Said { text: "slowest from a page".into(), message: paged.message.id.clone(), steer: false }).await;
    let (still, ()) = tokio::join!(rpc(&s, &key, "tools/call", json!({ "name": "mac_screenshot", "arguments": {} })), look_taken(&mut app));
    assert_ne!(still["result"]["isError"], true, "the person's turn is still theirs: {still}");
    // The turn it starts is the page's, and words the person adds to it leave it so.
    s.app.runners.stop(&chat).await;
    let end = Instant::now() + Duration::from_secs(10);
    while !(s.app.runners.woken_by_page(&chat) && s.app.hub.running(&chat).await) {
        assert!(Instant::now() < end, "the page's turn did not start");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let paged = refused(&s, &key, "mac_screenshot", json!({})).await;
    assert!(paged.contains("a page's"), "a page's words started the turn: {paged}");
    s.send(&chat, "n2", "and this").await;
    let joined = refused(&s, &key, "mac_screenshot", json!({})).await;
    assert!(joined.contains("a page's"), "words joining a page's turn leave it the page's: {joined}");
    let calls = std::fs::read_to_string(&docker_called).unwrap_or_default();
    assert!(!calls.lines().any(|l| l.starts_with("run") || l.starts_with("start") || l.starts_with("create")), "the bot's own computer was not started for steps on this screen: {calls}");

    tell(&mut app, &MacTell::Offer { bots: vec![], ask: false, here: false }).await;
    tools_become(&s, &key, false).await;
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone()], ask: false, here: false }).await;
    tools_become(&s, &key, true).await;
    app.close(None).await.unwrap();
    tools_become(&s, &key, false).await;
    s.shutdown().await;
}

/// Whoever runs a server elsewhere could answer a card for the person, so there a yes counts only when their own app
/// asked for it, on their machine.
#[tokio::test]
async fn on_a_server_elsewhere_only_an_app_that_asks_the_person_itself_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, bot) = caller(&s, None).await;
    let chat = s.chat().await;
    let (stranger, _) = caller(&s, Some("someone-else")).await;
    let mut feed = s.connect(None).await;
    let mut app = open(&s).await.unwrap();
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone()], ask: true, here: false }).await;
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone()], ask: false, here: true }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(mac_tools(&s, &key).await.is_empty(), "the server is not left the asking");
    tell(&mut app, &MacTell::Offer { bots: vec![], ask: true, here: true }).await;
    tools_become(&s, &key, true).await;
    assert!(mac_tools(&s, &stranger).await.is_empty(), "another member's bots do not reach this machine");
    assert!(refused_text(&s, &key).await.contains("only in a turn their own message"));

    s.send(&chat, "e1", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    let look = rpc(&s, &key, "tools/call", json!({ "name": "mac_screenshot", "arguments": {} }));
    let (seen, ()) = tokio::join!(look, look_taken(&mut app));
    assert_ne!(seen["result"]["isError"], true, "{seen}");
    while let Ok(told) = tokio::time::timeout(Duration::from_millis(300), feed.next()).await {
        assert!(!matches!(told, ServerMsg::Card { .. }), "no card asks in the chat: {told:?}");
    }
    s.app.hub.set_together(&chat, true).await.unwrap();
    assert!(refused_text(&s, &key).await.contains("someone other than the person writes too"));
    app.close(None).await.unwrap();
    tools_become(&s, &key, false).await;
    s.shutdown().await;
}

/// Two machines of one person stay linked side by side, or each would throw the other out as it links again; on the
/// server of one of them the other's app asks for itself.
#[tokio::test]
async fn the_newest_of_a_persons_machines_is_used_and_the_other_stays_linked() {
    for local in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start_with(dir.path(), |c| c.local = local).await;
        let (key, _) = caller(&s, None).await;
        let chat = s.chat().await;
        let offer = MacTell::Offer { bots: vec![], ask: true, here: true };
        let mut desk = open(&s).await.unwrap();
        tell(&mut desk, &offer).await;
        tools_become(&s, &key, true).await;
        s.send(&chat, "t1", &format!("slowest {}", "word ".repeat(80))).await;
        turn_runs(&s, &chat).await;
        let look = || rpc(&s, &key, "tools/call", json!({ "name": "mac_screenshot", "arguments": {} }));
        let (seen, ()) = tokio::join!(look(), look_taken(&mut desk));
        assert_ne!(seen["result"]["isError"], true, "{seen}");

        // Linked but not offering yet: the other one is still used.
        let mut lap = open(&s).await.unwrap();
        let (seen, ()) = tokio::join!(look(), look_taken(&mut desk));
        assert_ne!(seen["result"]["isError"], true, "{seen}");
        tell(&mut lap, &offer).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let blind = refused(&s, &key, "mac_click", json!({ "x": 1, "y": 1 })).await;
        assert!(blind.contains("Look at it first"), "a press meant for one screen does not land on another: {blind}");
        let (seen, ()) = tokio::join!(look(), look_taken(&mut lap));
        assert_ne!(seen["result"]["isError"], true, "{seen}");

        lap.close(None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (seen, ()) = tokio::join!(look(), look_taken(&mut desk));
        assert_ne!(seen["result"]["isError"], true, "the older link was kept: {seen}");
        s.shutdown().await;
    }
}

#[tokio::test]
async fn a_bot_asks_on_a_card_once_a_turn_and_always_is_kept_by_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    let (key, bot) = caller(&s, None).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let mut app = open(&s).await.unwrap();
    tell(&mut app, &MacTell::Offer { bots: vec![], ask: true, here: false }).await;
    tools_become(&s, &key, true).await;
    let look = || rpc(&s, &key, "tools/call", json!({ "name": "mac_screenshot", "arguments": {} }));

    s.send(&chat, "a1", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    let said_no = async {
        let card = pending(&mut feed).await;
        assert!(asked(&card).contains("wants to use this Mac's screen"), "{}", asked(&card));
        answer(&s, &card, "no").await;
    };
    let (refused, ()) = tokio::join!(look(), said_no);
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let again = refused_text(&s, &key).await;
    assert!(again.contains("Do not ask again"), "no second card in the same turn: {again}");

    s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    let end = Instant::now() + Duration::from_secs(10);
    while s.app.hub.running(&chat).await {
        assert!(Instant::now() < end, "the turn did not stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    s.send(&chat, "a2", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    let said_once = async {
        let card = pending(&mut feed).await;
        answer(&s, &card, "once").await;
        look_taken(&mut app).await;
    };
    let (first, ()) = tokio::join!(look(), said_once);
    assert_ne!(first["result"]["isError"], true, "{first}");
    let (second, ()) = tokio::join!(look(), look_taken(&mut app));
    assert_ne!(second["result"]["isError"], true, "the same turn asks once: {second}");

    s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    while s.app.hub.running(&chat).await {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    s.send(&chat, "a3", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    let said_always = async {
        let card = pending(&mut feed).await;
        answer(&s, &card, "always").await;
        let kept: MacAlways = serde_json::from_str(&next_text(&mut app).await).unwrap();
        assert_eq!(kept.always, bot);
        look_taken(&mut app).await;
    };
    let (allowed, ()) = tokio::join!(look(), said_always);
    assert_ne!(allowed["result"]["isError"], true, "{allowed}");
    s.shutdown().await;
}

async fn refused_text(s: &Server, key: &str) -> String {
    refused(s, key, "mac_screenshot", json!({})).await
}

/// Asks for the owner's screen while a turn runs in a chat others write in too: no step may reach the app.
async fn stays_away(s: &Server, key: &str, app: &mut Socket) {
    let look = rpc(s, key, "tools/call", json!({ "name": "mac_screenshot", "arguments": {} }));
    let (said, reached) = tokio::join!(look, tokio::time::timeout(Duration::from_secs(2), look_taken(app)));
    assert!(reached.is_err(), "the step reached the owner's Mac: {said}");
    assert!(said["result"]["content"][0]["text"].as_str().unwrap().contains("someone other than the person writes too"), "{said}");
}

/// Others write also into a turn the owner started, so a bot let use the screen for good does not use it there.
#[tokio::test]
async fn a_chat_others_write_in_does_not_reach_the_owners_screen() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    let (key, bot) = caller(&s, None).await;
    let chat = s.chat().await;
    let mut app = open(&s).await.unwrap();
    tell(&mut app, &MacTell::Offer { bots: vec![bot], ask: false, here: false }).await;
    tools_become(&s, &key, true).await;
    s.app.hub.set_together(&chat, true).await.unwrap();
    s.send(&chat, "t1", &format!("slowest {}", "word ".repeat(40))).await;
    turn_runs(&s, &chat).await;
    stays_away(&s, &key, &mut app).await;
    s.shutdown().await;
}

/// A turn someone the bot is shared with starts counts as a person's, though the owner wrote nothing and may be away.
#[tokio::test]
async fn someone_the_bot_is_shared_with_does_not_reach_the_owners_screen_alone() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let (key, bot) = caller(&s, None).await;
    let chat = s.chat().await;
    let share = json!({ "shares": [{ "person": "p-ada", "level": "talk" }], "together": true }).to_string();
    let (status, text) = s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(&share), &[]).await;
    assert_eq!(status, 200, "{text}");
    let mut app = open(&s).await.unwrap();
    tell(&mut app, &MacTell::Offer { bots: vec![bot], ask: false, here: false }).await;
    tools_become(&s, &key, true).await;
    let words = json!({ "clientNonce": "a1", "text": format!("slowest {}", "word ".repeat(40)) }).to_string();
    let (status, text) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&words), &[("Authorization", "Bearer d-ada.ada-secret")]).await;
    assert_eq!(status, 200, "{text}");
    turn_runs(&s, &chat).await;
    stays_away(&s, &key, &mut app).await;
    s.shutdown().await;
}
