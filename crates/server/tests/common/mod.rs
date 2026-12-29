//! What the server tests share: a server on a free port with the script engine, plain HTTP and the feed.
#![allow(dead_code)]

pub mod managers;

use futures_util::{SinkExt, StreamExt};
use protocol::{ChatMessage, Part, ServerMsg};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

pub const KEY: &str = "0123456789abcdef0123456789abcdef-test";

pub struct Server {
    pub app: Arc<server::App>,
    pub addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    pub async fn start(dir: &Path) -> Server {
        Server::start_with(dir, |_| {}).await
    }

    /// With some settings changed.
    pub async fn start_with(dir: &Path, change: impl FnOnce(&mut server::Config)) -> Server {
        Server::start_prepared(dir, change, |_| {}).await
    }

    /// With some settings changed and the app readied (a fake given) before it serves and starts its listeners.
    pub async fn start_prepared(dir: &Path, change: impl FnOnce(&mut server::Config), prepare: impl FnOnce(&Arc<server::App>)) -> Server {
        let mut config = server::Config {
            data_dir: dir.to_owned(),
            listen: "127.0.0.1:0".parse().unwrap(),
            engine: server::EngineChoice::Script,
            extra_hosts: vec![],
            idle_close: Duration::from_secs(60),
            access_key: Some(KEY.into()),
            codezal: engine::codezal::CodezalConfig { bin: "/nonexistent/codezal".into(), transcript: None, hidden: vec![] },
            codex: engine::codex::CodexConfig { bin: "/nonexistent/codex".into(), login_home: None, transcript: None, own_sandbox: true, hidden: vec![] },
            // Not the one on the PATH, which holds the sign-ins of whoever runs the tests.
            agents: engine::agents::AgentsConfig { bins: [("opencode".to_owned(), "/nonexistent/opencode".into())].into(), ..Default::default() },
            secret_key: None,
            public_url: None,
            access_poll: Duration::from_secs(60),
            card_waits: Default::default(),
            reaction_wait: Duration::from_secs(3600),
            live_origin: None,
            assistants: false,
            local: false,
            relay: None,
            reports: None,
        };
        change(&mut config);
        let app = server::open(config).await.unwrap();
        // Every bot has a computer where docker answers; a test that wants one gives its own docker, and the others
        // do not reach the Docker of the machine they run on.
        app.computers.use_docker("/nonexistent/docker".into());
        // The sites the tests open are on the loopback, which a server's browser is otherwise kept from.
        app.exits.reach_this_machine_for_tests();
        prepare(&app);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let served = app.clone();
        let task = tokio::spawn(async move {
            server::serve_on(served, listener, async {
                let _ = rx.await;
            })
            .await
            .unwrap();
        });
        Server { app, addr, stop: Some(tx), task }
    }

    pub async fn shutdown(mut self) {
        let _ = self.stop.take().unwrap().send(());
        // A connection a test leaves open keeps a graceful stop waiting; past the wait the server is stopped outright.
        match tokio::time::timeout(Duration::from_secs(15), &mut self.task).await {
            Ok(stopped) => stopped.unwrap(),
            Err(_) => self.task.abort(),
        }
    }

    pub async fn chat(&self) -> String {
        let (status, body) = self.http("GET", "/api/state", None, &[]).await;
        assert_eq!(status, 200, "{body}");
        let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
        state.chats[0].id.clone()
    }

    pub async fn send(&self, chat: &str, nonce: &str, text: &str) -> protocol::Sent {
        let body = serde_json::json!({ "clientNonce": nonce, "text": text }).to_string();
        let (status, body) = self.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    /// A plain HTTP/1.1 request with the access key; extra headers replace the defaults of the same name.
    pub async fn http(&self, method: &str, path: &str, body: Option<&str>, extra: &[(&str, &str)]) -> (u16, String) {
        let mut headers = vec![("Host", format!("127.0.0.1:{}", self.addr.port())), ("Authorization", format!("Bearer {KEY}"))];
        for (k, v) in extra {
            headers.retain(|(h, _)| !h.eq_ignore_ascii_case(k));
            if !v.is_empty() {
                headers.push((k, v.to_string()));
            }
        }
        let body = body.unwrap_or("");
        let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        let mut stream = tokio::net::TcpStream::connect(self.addr).await.unwrap();
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).await.unwrap();
        let status = out[9..12].parse().unwrap();
        let body = out.split_once("\r\n\r\n").map(|(_, b)| b.to_owned()).unwrap_or_default();
        (status, body)
    }

    pub async fn connect(&self, since: Option<u64>) -> Feed {
        self.connect_as(KEY, since).await
    }

    /// The feed for whoever `key` belongs to: the access key or a device's token.
    pub async fn connect_as(&self, key: &str, since: Option<u64>) -> Feed {
        let mut req = format!("ws://127.0.0.1:{}{}", self.addr.port(), protocol::WS_PATH).into_client_request().unwrap();
        req.headers_mut().insert("Authorization", format!("Bearer {key}").parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let sub = serde_json::to_string(&protocol::ClientMsg::Subscribe { since }).unwrap();
        ws.send(tungstenite::Message::Text(sub.into())).await.unwrap();
        Feed { ws }
    }
}

/// The words of each bot's message in `chat`, with whether the apps are told it is no news for the person.
#[allow(dead_code)]
pub async fn told_as_no_news(s: &Server, chat: &str) -> Vec<(String, bool)> {
    let (events, _) = s.app.hub.subscribe(Some(0)).await.unwrap();
    events
        .iter()
        .filter_map(|e| match e {
            ServerMsg::Message { message, hushed, .. } if message.chat == chat && matches!(message.author, protocol::Author::Bot { .. }) => {
                Some((server::runner::answer_text(message).trim().to_owned(), *hushed))
            }
            _ => None,
        })
        .collect()
}

pub struct Feed {
    pub ws: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
}

impl Feed {
    pub async fn next(&mut self) -> ServerMsg {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(10), self.ws.next()).await.expect("event in time").unwrap().unwrap();
            if let tungstenite::Message::Text(t) = msg {
                return serde_json::from_str(t.as_str()).unwrap();
            }
        }
    }

    /// Reads until a saved bot message arrives; returns everything read.
    pub async fn until_bot_message(&mut self) -> (Vec<ServerMsg>, ChatMessage) {
        let mut seen = vec![];
        loop {
            let msg = self.next().await;
            if let ServerMsg::Message { message, .. } = &msg
                && matches!(message.author, protocol::Author::Bot { .. })
            {
                return (seen, message.clone());
            }
            seen.push(msg);
        }
    }
}

/// A time zone where it is noon now, so what is held to a person's hours comes whenever the test runs.
pub fn noon_zone() -> String {
    let ahead = 12 - (server::now_ms() / 3_600_000 % 24);
    if ahead >= 0 { format!("Etc/GMT-{ahead}") } else { format!("Etc/GMT+{}", -ahead) }
}

pub fn text_of(m: &ChatMessage) -> String {
    m.parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

