//! A device and a server meeting at a stand-in relay, over real WebRTC on the loopback.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use futures_util::{SinkExt as _, StreamExt as _};
use relay::SigningKey;
use relay::client::{self, Issued, Refused, Tickets};
use relay::host::{self, Admitted, Gate};
use relay::peer::Options;
use relay::proof::{self, Denial};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Routes {
    host: Option<mpsc::UnboundedSender<String>>,
    clients: HashMap<String, mpsc::UnboundedSender<String>>,
}

/// A relay that passes offers, answers and candidates between one server and its clients, as the real one does.
async fn stand_in_relay() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/signal", listener.local_addr().unwrap());
    let routes = Arc::new(Mutex::new(Routes::default()));
    let next = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let routes = routes.clone();
            let next = next.clone();
            tokio::spawn(async move {
                let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                let (mut sink, mut stream) = ws.split();
                let (tx, mut rx) = mpsc::unbounded_channel::<String>();
                tokio::spawn(async move {
                    while let Some(text) = rx.recv().await {
                        if sink.send(Message::text(text)).await.is_err() {
                            break;
                        }
                    }
                });
                let Some(Ok(Message::Text(hello))) = stream.next().await else { return };
                let hello: Value = serde_json::from_str(&hello).unwrap();
                let role = hello["role"].as_str().unwrap().to_owned();
                let id = format!("connection-{:08}", next.fetch_add(1, Ordering::SeqCst));
                let mut welcome = json!({"type": "welcome", "role": role, "resumeToken": "r", "resumeExpiresAt": 4_000_000_000i64, "iceServers": [], "iceServersExpireAt": 4_000_000_000i64});
                {
                    let mut routes = routes.lock().unwrap();
                    if role == "host" {
                        routes.host = Some(tx.clone());
                        // A device that came first waits for this word, as from the real relay.
                        for client in routes.clients.values() {
                            let _ = client.send(json!({"type": "host-online"}).to_string());
                        }
                    } else {
                        welcome["connectionId"] = json!(id);
                        welcome["hostOnline"] = json!(routes.host.is_some());
                        routes.clients.insert(id.clone(), tx.clone());
                    }
                    // Under the same lock, so a device hears of a server either in its welcome or after it.
                    tx.send(welcome.to_string()).unwrap();
                }
                while let Some(Ok(Message::Text(text))) = stream.next().await {
                    let mut message: Value = serde_json::from_str(&text).unwrap();
                    let routes = routes.lock().unwrap();
                    if role == "host" {
                        let Some(to) = message["connectionId"].as_str().and_then(|c| routes.clients.get(c)) else { continue };
                        message.as_object_mut().unwrap().remove("connectionId");
                        let _ = to.send(message.to_string());
                    } else if let Some(host) = &routes.host {
                        message["connectionId"] = json!(id);
                        let _ = host.send(message.to_string());
                    }
                }
            });
        }
    });
    url
}

/// The server's API: echoes every byte back.
async fn echo_api() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = tcp.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    addr
}

/// A server's API that answers only once the request has ended: reads to the end, waits a little, sends it back.
async fn answers_at_the_end() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut request = vec![];
                if tcp.read_to_end(&mut request).await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    let _ = tcp.write_all(&request).await;
                }
            });
        }
    });
    addr
}

struct TestGate {
    key: SigningKey,
    local: SocketAddr,
    admitted: AtomicUsize,
}

#[async_trait::async_trait]
impl Gate for TestGate {
    async fn host_ticket(&self) -> anyhow::Result<String> {
        Ok("host-ticket".into())
    }
    async fn host_key(&self) -> Option<SigningKey> {
        Some(self.key.clone())
    }
    async fn admit(&self, ticket: &str, jkt: &str, _device: &str, current: Option<&str>) -> Result<Admitted, Denial> {
        // The ticket names the device key it was made for, as the account's does in `cnf.jkt`.
        let Some(for_key) = ticket.strip_prefix("good:") else { return Err(Denial::Ticket) };
        if for_key != jkt {
            return Err(Denial::Proof);
        }
        let n = self.admitted.fetch_add(1, Ordering::SeqCst);
        Ok(Admitted { token: current.map(str::to_owned).unwrap_or_else(|| format!("session-{n}")), refresh_in: 600 })
    }
    async fn holds(&self, _token: &str) -> bool {
        true
    }
    async fn access_changed(&self, _epoch: u64) {}
    fn local(&self) -> SocketAddr {
        self.local
    }
}

struct TestTickets {
    ticket: String,
    host_key: String,
}

#[async_trait::async_trait]
impl Tickets for TestTickets {
    async fn ticket(&self) -> anyhow::Result<Issued> {
        Ok(Issued { ticket: self.ticket.clone(), host_key: self.host_key.clone() })
    }
}

fn loopback() -> Options {
    Options { udp: vec!["127.0.0.1:0".into()], ..Default::default() }
}

async fn server(url: &str) -> (Arc<TestGate>, watch::Sender<bool>) {
    server_at(url, echo_api().await).await
}

/// A server at the relay whose streams go to the API at `local`.
async fn server_at(url: &str, local: SocketAddr) -> (Arc<TestGate>, watch::Sender<bool>) {
    let gate = Arc::new(TestGate { key: SigningKey::from_bytes(&[3; 32]), local, admitted: AtomicUsize::new(0) });
    let (stop_tx, stop) = watch::channel(false);
    tokio::spawn(host::serve(url.to_owned(), gate.clone(), loopback(), stop));
    // Lets the server say hello before the device asks for it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    (gate, stop_tx)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_reaches_the_servers_api_through_the_relay() {
    let url = stand_in_relay().await;
    let (gate, _stop) = server(&url).await;
    let device = SigningKey::from_bytes(&[9; 32]);
    let tickets = Arc::new(TestTickets {
        ticket: format!("good:{}", proof::thumbprint(&proof::public_key(&device))),
        host_key: proof::public_key(&gate.key),
    });
    let tunnel = tokio::time::timeout(Duration::from_secs(30), client::connect(&url, device, "test", tickets, &loopback())).await.unwrap().unwrap();
    assert_eq!(tunnel.token(), "session-0");

    // A large body comes back whole and in order, whatever the channel's message size.
    let body: Vec<u8> = (0..5 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", tunnel.port)).await.unwrap();
    let (mut r, mut w) = tcp.split();
    let send = async {
        w.write_all(&body).await.unwrap();
    };
    let mut back = vec![0u8; body.len()];
    let read = async {
        r.read_exact(&mut back).await.unwrap();
    };
    tokio::time::timeout(Duration::from_secs(60), async { tokio::join!(send, read) }).await.unwrap();
    assert!(back == body, "the echo differs");
    drop(tcp);

    // Connections one after another, each its own channel, as an app makes requests.
    for i in 0..200 {
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", tunnel.port)).await.unwrap();
        let line = format!("request {i}\n");
        tcp.write_all(line.as_bytes()).await.unwrap();
        let mut got = vec![0u8; line.len()];
        tokio::time::timeout(Duration::from_secs(10), tcp.read_exact(&mut got)).await.unwrap().unwrap();
        assert_eq!(got, line.as_bytes());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_connection_that_stops_writing_still_reads_the_whole_answer() {
    let url = stand_in_relay().await;
    let (gate, _stop) = server_at(&url, answers_at_the_end().await).await;
    let device = SigningKey::from_bytes(&[9; 32]);
    let tickets = Arc::new(TestTickets {
        ticket: format!("good:{}", proof::thumbprint(&proof::public_key(&device))),
        host_key: proof::public_key(&gate.key),
    });
    let tunnel = tokio::time::timeout(Duration::from_secs(30), client::connect(&url, device, "test", tickets, &loopback())).await.unwrap().unwrap();
    for _ in 0..5 {
        // The request, then the writing side shut, as a client that has said all it will: the answer still comes.
        let body: Vec<u8> = (0..300 * 1024u32).map(|i| (i % 253) as u8).collect();
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", tunnel.port)).await.unwrap();
        tcp.write_all(&body).await.unwrap();
        tcp.shutdown().await.unwrap();
        let mut back = vec![];
        tokio::time::timeout(Duration::from_secs(20), tcp.read_to_end(&mut back)).await.unwrap().unwrap();
        assert!(back == body, "{} of {} bytes came back", back.len(), body.len());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ticket_the_server_refuses_gets_no_tunnel() {
    let url = stand_in_relay().await;
    let (gate, _stop) = server(&url).await;
    let tickets = Arc::new(TestTickets { ticket: "spent".into(), host_key: proof::public_key(&gate.key) });
    let refused = client::connect(&url, SigningKey::from_bytes(&[9; 32]), "test", tickets, &loopback()).await.err().unwrap();
    assert!(matches!(refused.downcast_ref::<Refused>(), Some(Refused::Denied(Denial::Ticket))), "{refused:#}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ticket_for_another_device_key_is_refused() {
    let url = stand_in_relay().await;
    let (gate, _stop) = server(&url).await;
    let other = SigningKey::from_bytes(&[8; 32]);
    let tickets = Arc::new(TestTickets {
        ticket: format!("good:{}", proof::thumbprint(&proof::public_key(&other))),
        host_key: proof::public_key(&gate.key),
    });
    let refused = client::connect(&url, SigningKey::from_bytes(&[9; 32]), "test", tickets, &loopback()).await.err().unwrap();
    assert!(matches!(refused.downcast_ref::<Refused>(), Some(Refused::Denied(Denial::Proof))), "{refused:#}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_end_without_the_servers_key_is_not_trusted() {
    let url = stand_in_relay().await;
    let (_gate, _stop) = server(&url).await;
    let device = SigningKey::from_bytes(&[9; 32]);
    // The account says the server's key is another than the one this end signs with.
    let tickets = Arc::new(TestTickets {
        ticket: format!("good:{}", proof::thumbprint(&proof::public_key(&device))),
        host_key: proof::public_key(&SigningKey::from_bytes(&[4; 32])),
    });
    let refused = client::connect(&url, device, "test", tickets, &loopback()).await.err().unwrap();
    assert!(matches!(refused.downcast_ref::<Refused>(), Some(Refused::NotTheServer)), "{refused:#}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_not_at_the_relay_is_offline() {
    let url = stand_in_relay().await;
    let tickets = Arc::new(TestTickets { ticket: "good:x".into(), host_key: String::new() });
    let started = tokio::time::Instant::now();
    let refused = client::connect(&url, SigningKey::from_bytes(&[9; 32]), "test", tickets, &loopback()).await.err().unwrap();
    assert!(matches!(refused.downcast_ref::<Refused>(), Some(Refused::Offline)), "{refused:#}");
    assert!(started.elapsed() >= Duration::from_secs(19));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_kept_tunnel_comes_back_after_the_server_restarts() {
    use relay::keeper::{self, State};
    let url = stand_in_relay().await;
    let (gate, stop) = server(&url).await;
    let device = SigningKey::from_bytes(&[9; 32]);
    let tickets = Arc::new(TestTickets {
        ticket: format!("good:{}", proof::thumbprint(&proof::public_key(&device))),
        host_key: proof::public_key(&gate.key),
    });
    let kept = keeper::keep(url.clone(), device, "test".into(), tickets, loopback());
    let (first, _) = tokio::time::timeout(Duration::from_secs(30), kept.first()).await.unwrap().unwrap();

    // The server goes away; the same server, with the same key, comes back to the relay.
    stop.send_replace(true);
    let mut states = kept.watch();
    tokio::time::timeout(Duration::from_secs(60), states.wait_for(|s| matches!(s, State::Down(_)))).await.unwrap().unwrap();
    let (_again, _stop) = server(&url).await;
    let up = tokio::time::timeout(Duration::from_secs(90), states.wait_for(|s| matches!(s, State::Up { .. }))).await.unwrap().unwrap().clone();
    let State::Up { base, .. } = up else { unreachable!() };
    assert_ne!(base, first, "a new tunnel listens on a port of its own");
    let port: u16 = base.rsplit(':').next().unwrap().parse().unwrap();
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    tcp.write_all(b"back\n").await.unwrap();
    let mut got = [0u8; 5];
    tokio::time::timeout(Duration::from_secs(10), tcp.read_exact(&mut got)).await.unwrap().unwrap();
    assert_eq!(&got, b"back\n");
}

/// Refuses the first ticket, then holds every later ask: the second try stays under way.
struct OnceRefused {
    asked: AtomicUsize,
}

#[async_trait::async_trait]
impl Tickets for OnceRefused {
    async fn ticket(&self) -> anyhow::Result<Issued> {
        if self.asked.fetch_add(1, Ordering::SeqCst) == 0 {
            anyhow::bail!("not now");
        }
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_kept_tunnel_says_it_is_connecting_again_while_it_tries_again() {
    use relay::keeper::{self, State};
    let tickets = Arc::new(OnceRefused { asked: AtomicUsize::new(0) });
    let kept = keeper::keep("ws://127.0.0.1:9".into(), SigningKey::from_bytes(&[9; 32]), "test".into(), tickets.clone(), loopback());
    assert!(matches!(kept.first().await, Err(keeper::Trouble::Failed(_))));
    let mut states = kept.watch();
    // The next try comes after a second or so; while it is under way, an app asking waits for it.
    tokio::time::timeout(Duration::from_secs(5), states.wait_for(|s| *s == State::Connecting)).await.unwrap().unwrap();
    assert_eq!(tickets.asked.load(Ordering::SeqCst), 2);
}
