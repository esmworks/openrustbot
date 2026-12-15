//! The live feed: one WebSocket to the server, opened again whenever it drops, that hands every event to the app.

use crate::Endpoint;
use futures_util::{SinkExt, StreamExt};
use protocol::{ClientMsg, ServerMsg};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

/// How long the feed waits without hearing anything before it takes the connection for dead. The server pings
/// every 25 seconds, so two missed pings mean the connection is gone. A connection can die without closing, for
/// example when the network changes under it (a VPN switched on or off, another Wi-Fi network, a Mac waking
/// up). The app is never told, so it would show "working" under a reply that has long arrived.
const SILENCE: Duration = Duration::from_secs(60);

/// How long opening the connection may take. Opening can hang the same way a connection dies silently.
const OPENING: Duration = Duration::from_secs(30);

/// What the live feed reports to the app.
// Almost every update is an event, moved once from the socket to the store; boxing it would only add an allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Connected,
    Event(ServerMsg),
    /// The connection dropped; the feed tries again by itself.
    Disconnected(String),
    /// The server is found at another address now (it was started again and took another port); the feed goes
    /// on there, and the app should send its requests there too.
    Moved(Endpoint),
}

/// Keeps a WebSocket open and sends every event to the returned channel. `since` starts as the last `rev`
/// the app has; the feed then follows the `rev`s it sees, so a reconnect brings only what was missed.
/// Dropping the receiver ends the feed.
pub fn connect(endpoint: Endpoint, since: Option<u64>) -> mpsc::UnboundedReceiver<Update> {
    connect_following(endpoint, since, || std::future::ready(None))
}

/// [`connect`], asking `find` where the server is after each lost connection. A server started again may
/// listen on another port, where retrying the old address would never reach it; when `find` names another
/// endpoint the feed goes on there and reports [`Update::Moved`]. `None` keeps the address it has.
pub fn connect_following<F, Fut>(endpoint: Endpoint, since: Option<u64>, find: F) -> mpsc::UnboundedReceiver<Update>
where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = Option<Endpoint>> + Send,
{
    follow(endpoint, since, find, Limits { silence: SILENCE, opening: OPENING })
}

/// How long the feed waits on the server before it gives a connection up.
#[derive(Debug, Clone, Copy)]
struct Limits {
    silence: Duration,
    opening: Duration,
}

fn follow<F, Fut>(endpoint: Endpoint, since: Option<u64>, find: F, limits: Limits) -> mpsc::UnboundedReceiver<Update>
where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = Option<Endpoint>> + Send,
{
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut endpoint = endpoint;
        let mut since = since;
        let mut wait = Duration::from_millis(500);
        loop {
            let result = run_once(&endpoint, &mut since, &tx, &mut wait, limits).await;
            if tx.send(Update::Disconnected(format!("{result:#}"))).is_err() {
                return;
            }
            if let Some(found) = find().await
                && found != endpoint
            {
                endpoint = found;
                wait = Duration::from_millis(500);
                if tx.send(Update::Moved(endpoint.clone())).is_err() {
                    return;
                }
                continue;
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(spread(wait)).await;
            wait = (wait * 2).min(Duration::from_secs(10));
        }
    });
    rx
}

/// `wait` made a fifth longer or shorter at random: the devices that lost a server together (it restarted, its
/// network dropped) then come back one after another instead of all in the same instant.
fn spread(wait: Duration) -> Duration {
    wait.mul_f64(rand::random_range(0.8..1.2))
}

/// One connection, until it drops; always ends with why. A connection that opened resets `wait`, so a server
/// restart after a long healthy spell is retried at once rather than after the longest wait.
async fn run_once(
    endpoint: &Endpoint,
    since: &mut Option<u64>,
    tx: &mpsc::UnboundedSender<Update>,
    wait: &mut Duration,
    limits: Limits,
) -> anyhow::Error {
    match connection(endpoint, since, tx, wait, limits).await {
        Ok(()) => anyhow::anyhow!("the server closed the connection"),
        Err(e) => e,
    }
}

async fn connection(
    endpoint: &Endpoint,
    since: &mut Option<u64>,
    tx: &mpsc::UnboundedSender<Update>,
    wait: &mut Duration,
    limits: Limits,
) -> anyhow::Result<()> {
    let ws_url = endpoint.base.replacen("http", "ws", 1) + protocol::WS_PATH;
    let mut req = ws_url.into_client_request()?;
    req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
    let (mut ws, _) = tokio::time::timeout(limits.opening, tokio_tungstenite::connect_async(req))
        .await
        .map_err(|_| anyhow::anyhow!("the server did not open the feed within {} seconds", limits.opening.as_secs()))??;
    let sub = serde_json::to_string(&ClientMsg::Subscribe { since: *since })?;
    ws.send(tungstenite::Message::Text(sub.into())).await?;
    tx.send(Update::Connected)?;
    *wait = Duration::from_millis(500);
    loop {
        // A ping counts as hearing from the server too: the stream yields it (and answers it) like any message.
        let msg = match tokio::time::timeout(limits.silence, ws.next()).await {
            Ok(Some(msg)) => msg?,
            Ok(None) => return Ok(()),
            Err(_) => anyhow::bail!("heard nothing from the server for {} seconds", limits.silence.as_secs()),
        };
        let tungstenite::Message::Text(text) = msg else { continue };
        let event: ServerMsg = serde_json::from_str(text.as_str())?;
        if let Some(rev) = event.rev() {
            *since = Some(since.map_or(rev, |s| s.max(rev)));
        }
        tx.send(Update::Event(event))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    const FAST: Limits = Limits { silence: Duration::from_millis(300), opening: Duration::from_millis(300) };

    /// A change the feed keeps the `rev` of.
    fn change(rev: u64) -> String {
        serde_json::to_string(&ServerMsg::GroupDeleted { rev, id: "g".into() }).unwrap()
    }

    fn hello(rev: u64) -> String {
        serde_json::to_string(&ServerMsg::Hello { rev, min_app: String::new(), server_version: String::new() }).unwrap()
    }

    async fn next_update(rx: &mut mpsc::UnboundedReceiver<Update>) -> Update {
        tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.expect("the feed reported nothing").expect("the feed ended")
    }

    /// The subscription a connection opened with.
    async fn subscription(ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> ClientMsg {
        let Some(Ok(tungstenite::Message::Text(text))) = ws.next().await else { panic!("no subscription") };
        serde_json::from_str(text.as_str()).unwrap()
    }

    #[tokio::test]
    async fn a_connection_that_goes_silent_is_opened_again_from_the_last_rev() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint { base: format!("http://{}", listener.local_addr().unwrap()), key: "k".into() };
        let mut rx = follow(endpoint, None, || std::future::ready(None), FAST);

        // The first connection sends one change and then goes quiet without closing, as a dead network does.
        let (stream, _) = listener.accept().await.unwrap();
        let mut first = tokio_tungstenite::accept_async(stream).await.unwrap();
        assert_eq!(subscription(&mut first).await, ClientMsg::Subscribe { since: None });
        first.send(tungstenite::Message::Text(change(7).into())).await.unwrap();
        assert_eq!(next_update(&mut rx).await, Update::Connected);
        assert!(matches!(next_update(&mut rx).await, Update::Event(ServerMsg::GroupDeleted { rev: 7, .. })));

        let Update::Disconnected(why) = next_update(&mut rx).await else { panic!("the silent connection was kept") };
        assert!(why.contains("heard nothing"), "{why}");

        // The next connection catches up from what the feed had seen.
        let (stream, _) = listener.accept().await.unwrap();
        let mut second = tokio_tungstenite::accept_async(stream).await.unwrap();
        assert_eq!(subscription(&mut second).await, ClientMsg::Subscribe { since: Some(7) });
        drop(first);
    }

    #[tokio::test]
    async fn pings_keep_a_quiet_connection_open() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint { base: format!("http://{}", listener.local_addr().unwrap()), key: "k".into() };
        let mut rx = follow(endpoint, None, || std::future::ready(None), FAST);

        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        subscription(&mut ws).await;
        assert_eq!(next_update(&mut rx).await, Update::Connected);
        // Pings more often than the silence allows, for several times its length: the feed stays.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            ws.send(tungstenite::Message::Ping(Vec::new().into())).await.unwrap();
        }
        ws.send(tungstenite::Message::Text(hello(3).into())).await.unwrap();
        assert!(matches!(next_update(&mut rx).await, Update::Event(ServerMsg::Hello { rev: 3, .. })));
    }

    #[tokio::test]
    async fn an_opening_that_hangs_is_given_up() {
        // Takes the connection but never answers the WebSocket handshake.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint { base: format!("http://{}", listener.local_addr().unwrap()), key: "k".into() };
        let mut rx = follow(endpoint, None, || std::future::ready(None), FAST);
        let (_held, _) = listener.accept().await.unwrap();
        let Update::Disconnected(why) = next_update(&mut rx).await else { panic!("expected the opening to be given up") };
        assert!(why.contains("did not open"), "{why}");
    }
}
