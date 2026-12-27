//! A person's computer as the way out for their bots' browsers, end to end: the desktop app's link to a real server,
//! and the computer service asking that server for one connection of a bot's computer.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use client::{Api, Endpoint};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};

const KEY: &str = "client-test-key-0123456789abcdef0123";

fn config(dir: &std::path::Path) -> server::Config {
    server::Config {
        data_dir: dir.to_owned(),
        listen: "127.0.0.1:0".parse().unwrap(),
        engine: server::EngineChoice::Script,
        extra_hosts: vec![],
        idle_close: Duration::from_secs(60),
        access_key: Some(KEY.into()),
        codezal: engine::codezal::CodezalConfig { bin: "/nonexistent/codezal".into(), transcript: None, hidden: vec![] },
        codex: engine::codex::CodexConfig { bin: "/nonexistent/codex".into(), login_home: None, transcript: None, own_sandbox: true, hidden: vec![] },
        agents: engine::agents::AgentsConfig::default(),
        secret_key: None,
        public_url: None,
        access_poll: Duration::from_secs(60),
        card_waits: Default::default(),
        reaction_wait: server::reactions::WAIT,
        live_origin: None,
        assistants: false,
        local: false,
        relay: None,
        reports: None,
    }
}

/// Asks the server's door, as the computer service does when a computer starts, which time zone it keeps.
async fn zone(door: &std::path::Path, computer: &str) -> String {
    let mut s = UnixStream::connect(door).await.unwrap();
    let line = serde_json::json!({ "computer": computer, "zone": true }).to_string() + "\n";
    s.write_all(line.as_bytes()).await.unwrap();
    let mut answer = String::new();
    s.read_to_string(&mut answer).await.unwrap();
    answer.trim().to_owned()
}

/// Asks the server's door as the computer service does; its answer line, and the stream after it.
async fn ask(door: &std::path::Path, computer: &str) -> (String, UnixStream) {
    let mut s = UnixStream::connect(door).await.unwrap();
    let line = serde_json::json!({ "computer": computer, "host": "example.com", "port": 443 }).to_string() + "\n";
    s.write_all(line.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    loop {
        let b = s.read_u8().await.unwrap();
        if b == b'\n' {
            break;
        }
        answer.push(b);
    }
    (String::from_utf8(answer).unwrap(), s)
}

#[tokio::test]
async fn a_bots_computer_reaches_the_web_through_its_owners_computer_once_it_is_offered() {
    let dir = tempfile::tempdir().unwrap();
    // The server opens its door beside the computer service's socket; this test is the only one in its process.
    unsafe { std::env::set_var("OPENRUSTBOT_COMPUTER_SOCKET", dir.path().join("sock")) };
    let door = dir.path().join("egress");
    let app = server::open(config(&dir.path().join("data"))).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        server::serve_on(app, listener, async {
            let _ = stopped.await;
        })
        .await
        .unwrap();
    });
    let api = Api::new(Endpoint { base, key: KEY.into() });
    let bot = api.state().await.unwrap().bots[0].id.clone();
    let computer = format!("openrustbot-{bot}");

    for _ in 0..50 {
        if door.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Nobody offers a computer yet: the service is told to connect from itself, and the computer keeps the server's
    // chosen zone.
    assert_eq!(ask(&door, &computer).await.0, "unavailable");
    api.edit_server_settings(&protocol::EditServerSettings { timezone: Some("America/Lima".into()), ..Default::default() }).await.unwrap();
    assert_eq!(zone(&door, &computer).await, "America/Lima");

    // The "site", which the person's computer reaches in place of the one asked for.
    let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site_port = site.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = site.accept().await.unwrap();
        let mut buf = [0u8; 5];
        s.read_exact(&mut buf).await.unwrap();
        s.write_all(&buf.to_ascii_uppercase()).await.unwrap();
    });
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = asked.clone();
    let dial: egress::Dial = Arc::new(move |host, port| {
        heard.lock().unwrap().push((host, port));
        Box::pin(async move { tokio::net::TcpStream::connect(("127.0.0.1", site_port)).await.map_err(|_| egress::Code::Failed) })
    });
    let offer = api.clone();
    let link = tokio::spawn(async move { offer.serve_egress(dial, || {}).await });

    let mut answer = String::new();
    let mut through = None;
    for _ in 0..50 {
        let (a, s) = ask(&door, &computer).await;
        answer = a;
        if answer == "ok" {
            through = Some(s);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(answer, "ok");
    let mut through = through.unwrap();
    through.write_all(b"hello").await.unwrap();
    let mut back = [0u8; 5];
    through.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"HELLO");
    assert_eq!(asked.lock().unwrap().as_slice(), &[("example.com".to_owned(), 443)]);
    // While the person's computer is the way out, the bot's computer keeps that computer's clock.
    if let Some(here) = jiff::tz::TimeZone::system().iana_name().filter(|z| *z != "America/Lima") {
        assert_eq!(zone(&door, &computer).await, here);
    }

    // A computer whose bot this server does not know goes out from the service itself.
    assert_eq!(ask(&door, "openrustbot-nobody").await.0, "unavailable");

    link.abort();
    let _ = stop.send(());
    task.await.unwrap();
}
