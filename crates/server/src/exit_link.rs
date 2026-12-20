//! A person's own computer as the way out to the web for their bots' browsers. Sites behind some bot guards refuse a
//! data centre's address before the page even loads, a person's click included, and let the same browser in from a
//! home connection. The desktop app offers its computer over `GET /api/egress` while its setting is on; a bot's
//! connections then leave through its owner's computer, never another person's. Without one they leave from here as
//! before: a connection is never refused for lack of the computer.
//!
//! The computer service asks for each connection of a computer's browser over a Unix socket beside its own (see
//! [`spawn_computer_door`]): a line naming the computer and where to connect, `ok` back and the bytes after it, or the
//! reason there is no way through the person's computer, upon which the service connects from itself.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use egress::{Code, Mux};
use tokio::io::DuplexStream;
use tokio::sync::oneshot;

use crate::App;
use std::sync::Arc;

type AppState = Arc<App>;
use crate::access::Caller;

/// The WebSocket the desktop app offers its computer on.
pub const PATH: &str = protocol::computer::EGRESS_PATH;
/// The socket the computer service asks on, in the folder the two share.
#[cfg(unix)]
const DOOR: &str = "egress";
/// A link that has carried nothing this long is asked whether it is still there.
const PING: Duration = Duration::from_secs(20);
/// A link that heard nothing, not even an answer to a ping, this long is let go: a computer that went to sleep closes
/// nothing, and its owner's bots would otherwise wait on it for every page.
const SILENCE: Duration = Duration::from_secs(50);
/// A frame the link cannot take in this long means it is not there.
const SEND: Duration = Duration::from_secs(10);

struct Link {
    id: u64,
    mux: Mux,
    /// The time zone that computer keeps, when it said.
    zone: Option<String>,
    /// Ends that link's socket when another computer of the same person takes over.
    stop: Option<oneshot::Sender<()>>,
}

/// The computers people offer, one per person: the last one to connect.
#[derive(Default)]
pub struct Exits {
    links: Mutex<HashMap<String, Link>>,
    next: AtomicU64,
    /// Lets connections made from here reach this machine: for tests, whose sites are on the loopback.
    this_machine: AtomicBool,
}

impl Exits {
    fn attach(&self, person: &str, mux: Mux, stop: oneshot::Sender<()>, zone: Option<String>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let before = self.links.lock().unwrap_or_else(PoisonError::into_inner).insert(person.to_owned(), Link { id, mux, stop: Some(stop), zone });
        if let Some(mut before) = before {
            before.mux.close();
            if let Some(stop) = before.stop.take() {
                let _ = stop.send(());
            }
        }
        id
    }

    /// Offers `mux` as `person`'s computer, as a desktop app's link does.
    #[cfg(test)]
    pub(crate) fn attach_for_tests(&self, person: &str, mux: Mux) {
        let (stop, _) = oneshot::channel();
        self.attach(person, mux, stop, None);
    }

    /// Lets the bots' browsers reach this machine and its network from here, which a server never does: for tests,
    /// which serve their sites on the loopback.
    pub fn reach_this_machine_for_tests(&self) {
        self.this_machine.store(true, Ordering::Relaxed);
    }

    /// Whether connections made from here may reach this machine and its network (`reach_this_machine_for_tests`).
    pub(crate) fn reaches_this_machine(&self) -> bool {
        self.this_machine.load(Ordering::Relaxed)
    }

    fn detach(&self, person: &str, id: u64) {
        let mut links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        if links.get(person).is_some_and(|l| l.id == id) {
            links.remove(person);
        }
    }

    /// Whether this person's computer is offered now.
    pub fn offered(&self, person: &str) -> bool {
        self.links.lock().unwrap_or_else(PoisonError::into_inner).contains_key(person)
    }

    /// The time zone of the computer `person` offers now, when it named one.
    pub fn zone(&self, person: &str) -> Option<String> {
        self.links.lock().unwrap_or_else(PoisonError::into_inner).get(person).and_then(|l| l.zone.clone())
    }

    /// A connection to `host:port` through `person`'s computer; [`Code::Unavailable`] when they offer none.
    pub async fn dial(&self, person: &str, host: &str, port: u16) -> Result<DuplexStream, Code> {
        let mux = self.links.lock().unwrap_or_else(PoisonError::into_inner).get(person).map(|l| l.mux.clone());
        match mux {
            Some(mux) => mux.open(host, port).await,
            None => Err(Code::Unavailable),
        }
    }
}

/// `GET /api/egress`: the caller's desktop app offers its computer, as a WebSocket of binary frames (see `egress`).
pub async fn socket(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    headers: axum::http::HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let zone = headers
        .get(protocol::computer::EGRESS_ZONE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|z| crate::schedule::time_zone(z).is_ok())
        .map(str::to_owned);
    upgrade.on_upgrade(move |socket| async move {
        let person = caller.person.id.clone();
        let (mux, frames) = Mux::new(None);
        let (stop, stopped) = oneshot::channel();
        let id = app.exits.attach(&person, mux.clone(), stop, zone);
        tracing::info!(person, "a person's computer is the way out for their bots' browsers");
        carry(socket, &mux, frames, stopped).await;
        mux.close();
        app.exits.detach(&person, id);
        tracing::info!(person, "a person's computer is no longer the way out");
    })
}

async fn carry(mut socket: WebSocket, mux: &Mux, mut frames: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>, mut stopped: oneshot::Receiver<()>) {
    let mut ping = tokio::time::interval(PING);
    ping.tick().await;
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            msg = socket.recv() => match msg {
                Some(Ok(WsMessage::Binary(f))) => {
                    heard = tokio::time::Instant::now();
                    mux.receive(&f);
                }
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => heard = tokio::time::Instant::now(),
            },
            f = frames.recv() => match f {
                Some(f) => {
                    if !matches!(tokio::time::timeout(SEND, socket.send(WsMessage::Binary(f.into()))).await, Ok(Ok(()))) {
                        return;
                    }
                }
                None => return,
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE {
                    return;
                }
                if !matches!(tokio::time::timeout(SEND, socket.send(WsMessage::Ping(Vec::new().into()))).await, Ok(Ok(()))) {
                    return;
                }
            }
            _ = &mut stopped => {
                let _ = socket.send(WsMessage::Close(None)).await;
                return;
            }
        }
    }
}

/// Where the computer service asks, when this server's computers run in one: beside the service's own socket.
/// Names the computer service's socket where this server's computers run in one (`orb-docker`).
pub(crate) const COMPUTER_SOCKET_ENV: &str = "OPENRUSTBOT_COMPUTER_SOCKET";

/// Opens the door the computer service asks through, where its computers run in one; none otherwise. The service
/// runs only where there are Unix sockets, so a server on Windows has no door to open.
#[cfg(unix)]
pub fn spawn_computer_door(app: AppState) -> Option<tokio::task::JoinHandle<()>> {
    door::spawn(app)
}

#[cfg(not(unix))]
pub fn spawn_computer_door(_app: AppState) -> Option<tokio::task::JoinHandle<()>> {
    None
}

#[cfg(unix)]
mod door {
    use super::{AppState, COMPUTER_SOCKET_ENV, Code, DOOR};
    use std::path::PathBuf;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    /// What the computer service asks: a way through for one connection of a computer's browser, or, as a computer
    /// starts, the time zone it is to keep (`zone`).
    #[derive(serde::Deserialize)]
    struct Ask {
        /// The computer, as the service names it: `openrustbot-<bot>`.
        computer: String,
        #[serde(default)]
        host: String,
        #[serde(default)]
        port: u16,
        #[serde(default)]
        zone: bool,
    }

    fn door_path() -> Option<PathBuf> {
        let socket = std::env::var_os(COMPUTER_SOCKET_ENV)?;
        Some(PathBuf::from(socket).parent()?.join(DOOR))
    }

    pub(super) fn spawn(app: AppState) -> Option<tokio::task::JoinHandle<()>> {
        let path = door_path()?;
        let _ = std::fs::remove_file(&path);
        let listener = match tokio::net::UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(path = %path.display(), "the computers' browsers cannot be offered the way out through a person's computer: {e}");
                return None;
            }
        };
        // The computer service asks through it: on a server without Docker it runs as a user of its own in this
        // server's group, so the group may connect; nobody else may.
        {
            use std::os::unix::fs::PermissionsExt;
            if let Err(e) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o660)) {
                tracing::warn!(path = %path.display(), "the computer service may not reach the door: {e}");
            }
        }
        Some(tokio::spawn(async move {
            loop {
                let Ok((conn, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let app = app.clone();
                tokio::spawn(async move {
                    let _ = answer(&app, conn).await;
                });
            }
        }))
    }

    async fn answer(app: &AppState, conn: tokio::net::UnixStream) -> std::io::Result<()> {
        let mut conn = BufReader::new(conn);
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(5), (&mut conn).take(1024).read_line(&mut line)).await.map_err(std::io::Error::other)??;
        let Ok(ask) = serde_json::from_str::<Ask>(&line) else {
            return conn.get_mut().write_all(b"refused\n").await;
        };
        let owner = ask.computer.strip_prefix("openrustbot-").and_then(|bot| app.hub.bot_owner(bot));
        if ask.zone {
            let Some(owner) = owner else {
                return conn.get_mut().write_all(b"\n").await;
            };
            let zone = crate::computer::zone_for(app, &owner).await;
            return conn.get_mut().write_all(format!("{zone}\n").as_bytes()).await;
        }
        let dialed = match owner {
            Some(owner) => app.exits.dial(&owner, &ask.host, ask.port).await,
            None => Err(Code::Unavailable),
        };
        match dialed {
            Ok(mut through) => {
                conn.get_mut().write_all(b"ok\n").await?;
                // Bytes the service sent after its line, before hearing back, are in the reader's buffer.
                let early = conn.buffer().to_vec();
                through.write_all(&early).await?;
                let mut conn = conn.into_inner();
                tokio::io::copy_bidirectional(&mut conn, &mut through).await.map(|_| ())
            }
            Err(code) => conn.get_mut().write_all(format!("{}\n", code.word()).as_bytes()).await,
        }
    }
}
