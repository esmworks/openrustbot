//! A bot uses the screen of the server's own machine only while the desktop app there offers it and in a turn the
//! person's own message started: the app takes each step and sends the screen back, a bot not offered or a chat of
//! someone else's gets none of the tools, a turn the person did not start gets refused, and a link that closes takes
//! them away. The bot's own computer is not started for it. The app is played by a WebSocket of the test's own.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use base64::Engine;
use common::*;
use futures_util::{SinkExt, StreamExt};
use protocol::computer::{MacAsk, MacStep, MacTell, THIS_MAC_PATH};
use serde_json::{Value, json};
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

async fn next_ask(ws: &mut Socket) -> MacAsk {
    loop {
        match ws.next().await.unwrap().unwrap() {
            tungstenite::Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            _ => continue,
        }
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
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone(), "not-the-persons-bot".into()] }).await;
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
    s.app.this_mac.page_spoke(&chat);
    let paged = refused(&s, &key, "mac_screenshot", json!({})).await;
    assert!(paged.contains("a page's"), "a page's words woke the chat: {paged}");
    s.send(&chat, "n2", "and this").await;
    let joined = refused(&s, &key, "mac_screenshot", json!({})).await;
    assert!(joined.contains("a page's"), "words joining a page's turn leave it the page's: {joined}");
    s.app.this_mac.person_spoke(&chat);
    let calls = std::fs::read_to_string(&docker_called).unwrap_or_default();
    assert!(!calls.lines().any(|l| l.starts_with("run") || l.starts_with("start") || l.starts_with("create")), "the bot's own computer was not started for steps on this screen: {calls}");

    tell(&mut app, &MacTell::Offer { bots: vec![] }).await;
    tools_become(&s, &key, false).await;
    tell(&mut app, &MacTell::Offer { bots: vec![bot.clone()] }).await;
    tools_become(&s, &key, true).await;
    app.close(None).await.unwrap();
    tools_become(&s, &key, false).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_server_elsewhere_offers_no_machine_screen() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    assert!(open(&s).await.is_err(), "only the desktop app's own server takes the link");
    s.shutdown().await;
}
