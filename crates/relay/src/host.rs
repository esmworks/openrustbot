//! The server's side. While the server is linked it keeps a socket to the relay; a device that offers a connection
//! gets one, proves who it is on its `ctl` channel, and only then are its streams piped to the server's own API, where
//! they carry the session the proof gave.

use crate::channel;
use crate::peer::{Options, Peer, ended};
use crate::proof::{self, Ctl, Denial};
use crate::signal::{Ended, IceCandidate, IceServer, Inbound, Outbound, Role, Socket, close};
use bytes::BytesMut;
use ed25519_dalek::SigningKey;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use webrtc::data_channel::{DataChannel, DataChannelEvent};

/// The device's channel for proofs and fresh tickets.
pub const CTL: &str = "openrustbot-ctl";
/// Each of the device's TCP connections, one channel each.
pub const TCP: &str = "openrustbot-tcp";

/// How long a device has for its first proof once its channel is up.
const FIRST_PROOF: Duration = Duration::from_secs(30);
/// How late a fresh proof may come after the time the server gave.
const PROOF_GRACE: Duration = Duration::from_secs(60);
/// How long before the socket's window ends the server refreshes it.
const REFRESH_AHEAD_S: i64 = 120;
/// How soon a refresh is sent again when the last one got no new window, or had no ticket to send.
const REFRESH_AGAIN: Duration = Duration::from_secs(20);

/// How long the relay may be out of reach before it is a problem: the service restarts for each update.
const OUT_OF_REACH: Duration = Duration::from_secs(120);
/// Why a device says goodbye when it tried every way to this server and none led there. Only the device can tell: one
/// that goes silent looks the same from here, and is mostly a phone whose app was put away while it connected.
pub(crate) const NO_WAY: &str = "no-way";

/// A device let in: the session its requests carry, and when its next proof is due.
#[derive(Debug, Clone, PartialEq)]
pub struct Admitted {
    pub token: String,
    pub refresh_in: u64,
}

/// What the server does for the tunnel: its account link, its sessions, and where its API listens.
#[async_trait::async_trait]
pub trait Gate: Send + Sync + 'static {
    /// A fresh ticket for the server itself, for the relay.
    async fn host_ticket(&self) -> anyhow::Result<String>;
    /// The key the account registered for this server; the device checks the server's proof against it.
    async fn host_key(&self) -> Option<SigningKey>;
    /// Checks a device's ticket, whose key (`jkt`) the proof has shown the device holds, and gives the session its
    /// requests carry: a new one, listed under `device`, or `current` again with a later end.
    async fn admit(&self, ticket: &str, jkt: &str, device: &str, current: Option<&str>) -> Result<Admitted, Denial>;
    /// Whether a session still holds, after access changed.
    async fn holds(&self, token: &str) -> bool;
    /// The account raised the server's access counter to `epoch`.
    async fn access_changed(&self, epoch: u64);
    /// The server's own API, where the streams go.
    fn local(&self) -> SocketAddr;
}

enum ToPeer {
    Candidate(Option<IceCandidate>),
    /// Access changed: the connection ends unless its session still holds.
    Recheck,
    /// The device left, having found no way here.
    NoWay,
    Close,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// When to refresh a socket whose window ends at `until` (Unix seconds): a while before it ends, and never at once.
fn refresh_at(until: i64) -> Instant {
    Instant::now() + Duration::from_secs((until - REFRESH_AHEAD_S - unix_now()).max(5) as u64)
}

/// Keeps the server reachable through the relay at `url` until `stop` turns true. Connections already made stay up
/// while the socket reconnects.
pub async fn serve(url: String, gate: Arc<dyn Gate>, options: Options, mut stop: watch::Receiver<bool>) {
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Inbound>();
    let (done_tx, mut done_rx) = mpsc::unbounded_channel::<String>();
    let mut peers: HashMap<String, mpsc::UnboundedSender<ToPeer>> = HashMap::new();
    let mut resume: Option<(String, i64)> = None;
    let mut backoff = Duration::from_secs(1);
    let mut out_since: Option<Instant> = None;
    loop {
        if *stop.borrow() {
            break;
        }
        let hello = match &resume {
            Some((token, until)) if *until > unix_now() + 30 => Ok((None, Some(token.clone()))),
            _ => gate.host_ticket().await.map(|t| (Some(t), None)),
        };
        let socket = match hello {
            Ok((ticket, token)) => Socket::open(&url, Role::Host, ticket, token).await,
            Err(e) => Err(e),
        };
        let mut socket = match socket {
            Ok(s) => s,
            Err(e) => {
                if out_since.get_or_insert_with(Instant::now).elapsed() < OUT_OF_REACH {
                    tracing::info!("the relay cannot be reached yet: {e:#}");
                } else {
                    tracing::warn!("the relay cannot be reached: {e:#}");
                }
                resume = None;
                tokio::select! {
                    _ = tokio::time::sleep(crate::spread(backoff)) => {}
                    _ = stop.changed() => {}
                }
                backoff = (backoff * 2).min(Duration::from_secs(60));
                continue;
            }
        };
        tracing::info!("reachable through the relay");
        out_since = None;
        backoff = Duration::from_secs(1);
        resume = Some((socket.welcome.resume_token.clone(), socket.welcome.resume_expires_at));
        let mut ice = socket.welcome.ice_servers.clone();
        // A time, not a wait made again at every message: a busy socket would otherwise never get to refresh.
        let mut refresh = refresh_at(socket.welcome.resume_expires_at);
        let ended = loop {
            tokio::select! {
                _ = stop.changed() => if *stop.borrow() { break Ended::Lost("stopping".into()) },
                _ = tokio::time::sleep_until(refresh) => {
                    match gate.host_ticket().await {
                        Ok(ticket) => { socket.send(Inbound::Refresh { ticket }).await; }
                        Err(e) => tracing::warn!("no fresh ticket for the relay: {e:#}"),
                    }
                    // The new window moves it on; without one, this comes again.
                    refresh = Instant::now() + REFRESH_AGAIN;
                }
                Some(message) = out_rx.recv() => { socket.send(message).await; }
                Some(id) = done_rx.recv() => {
                    if peers.get(&id).is_some_and(|p| p.is_closed()) {
                        peers.remove(&id);
                    }
                }
                got = socket.incoming.recv() => match got {
                    None => break Ended::Lost("the socket ended".into()),
                    Some(Err(end)) => break end,
                    Some(Ok(message)) => match message {
                        Outbound::Offer { connection_id: Some(id), sdp } => {
                            if let Some(old) = peers.remove(&id) {
                                let _ = old.send(ToPeer::Close);
                            }
                            let (tx, rx) = mpsc::unbounded_channel();
                            peers.insert(id.clone(), tx);
                            tokio::spawn(serve_peer(id, sdp, ice.clone(), gate.clone(), out_tx.clone(), rx, done_tx.clone(), options.clone()));
                        }
                        Outbound::IceCandidate { connection_id: Some(id), candidate } => {
                            if let Some(p) = peers.get(&id) {
                                let _ = p.send(ToPeer::Candidate(candidate));
                            }
                        }
                        Outbound::Bye { connection_id: Some(id), reason } => {
                            if let Some(p) = peers.remove(&id) {
                                let _ = p.send(if reason.as_deref() == Some(NO_WAY) { ToPeer::NoWay } else { ToPeer::Close });
                            }
                        }
                        Outbound::IceServers { ice_servers, .. } => ice = ice_servers,
                        Outbound::ResumeToken { resume_token, expires_at } => {
                            refresh = refresh_at(expires_at);
                            resume = Some((resume_token, expires_at));
                        }
                        Outbound::AuthEvent { epoch, .. } => {
                            gate.access_changed(epoch).await;
                            for p in peers.values() {
                                let _ = p.send(ToPeer::Recheck);
                            }
                        }
                        _ => {}
                    },
                },
            }
        };
        tracing::info!("the relay socket ended: {ended:?}");
        if ended.needs_ticket() {
            resume = None;
        }
        if matches!(ended, Ended::Closed(close::REPLACED, _)) {
            // Another copy of this server took the place; coming straight back would push it out in turn.
            tracing::warn!("another server with this identity is connected to the relay");
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
                _ = stop.changed() => {}
            }
        }
    }
    for p in peers.values() {
        let _ = p.send(ToPeer::Close);
    }
}

#[allow(clippy::too_many_arguments)]
async fn serve_peer(
    id: String,
    offer: String,
    ice: Vec<IceServer>,
    gate: Arc<dyn Gate>,
    out: mpsc::UnboundedSender<Inbound>,
    mut inbox: mpsc::UnboundedReceiver<ToPeer>,
    done: mpsc::UnboundedSender<String>,
    options: Options,
) {
    let mut peer = match Peer::new(&ice, &options).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("no WebRTC connection for a device: {e:#}");
            let _ = out.send(Inbound::Bye { connection_id: Some(id.clone()), reason: Some("busy".into()) });
            let _ = done.send(id);
            return;
        }
    };
    let answered = match peer.answer(offer).await {
        Ok(sdp) => {
            let _ = out.send(Inbound::Answer { connection_id: Some(id.clone()), sdp });
            peer.fingerprints().await
        }
        Err(e) => {
            tracing::debug!("a device's offer could not be answered: {e:#}");
            None
        }
    };
    if let Some((server_fp, client_fp)) = answered {
        let (token_tx, token_rx) = watch::channel::<Option<String>>(None);
        let (denied_tx, mut denied_rx) = mpsc::channel::<()>(1);
        let mut has_ctl = false;
        loop {
            tokio::select! {
                Some(c) = peer.candidates.recv() => {
                    let _ = out.send(Inbound::IceCandidate { connection_id: Some(id.clone()), candidate: c });
                }
                message = inbox.recv() => match message {
                    Some(ToPeer::Candidate(c)) => { let _ = peer.add_candidate(c).await; }
                    Some(ToPeer::Recheck) => {
                        let token = token_rx.borrow().clone();
                        if let Some(t) = token && !gate.holds(&t).await {
                            break;
                        }
                    }
                    Some(ToPeer::NoWay) => {
                        if !peer.was_connected() {
                            tracing::warn!("a device found no way to this server, neither straight nor through TURN");
                        }
                        break;
                    }
                    Some(ToPeer::Close) | None => break,
                },
                Some(ch) = peer.channels.recv() => {
                    match ch.label().await.unwrap_or_default().as_str() {
                        CTL if !has_ctl => {
                            has_ctl = true;
                            tokio::spawn(ctl(ch, client_fp.clone(), server_fp.clone(), gate.clone(), token_tx.clone(), denied_tx.clone()));
                        }
                        TCP if token_rx.borrow().is_some() => {
                            let local = gate.local();
                            tokio::spawn(async move {
                                let mut stream = channel::stream(ch, vec![]);
                                if let Ok(mut tcp) = tokio::net::TcpStream::connect(local).await {
                                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
                                }
                            });
                        }
                        TCP => { let _ = ch.close().await; }
                        _ => {
                            // A client of another kind (the website or the phone app of a server built on another
                            // stack) opens channels this server does not serve; it is told so at once.
                            let _ = out.send(Inbound::Bye { connection_id: Some(id.clone()), reason: Some("unsupported".into()) });
                            break;
                        }
                    }
                }
                _ = denied_rx.recv() => break,
                _ = ended(&mut peer.state) => break,
            }
        }
    } else {
        let _ = out.send(Inbound::Bye { connection_id: Some(id.clone()), reason: Some("bad-offer".into()) });
    }
    let _ = peer.pc.close().await;
    drop(inbox);
    let _ = done.send(id);
}

/// The device's proofs: a challenge, a proof of the ticket's key over this connection's fingerprints, the server's
/// own proof and the session in return; again before the time given runs out, or the connection ends.
async fn ctl(
    ch: Arc<dyn DataChannel>,
    client_fp: String,
    server_fp: String,
    gate: Arc<dyn Gate>,
    token_tx: watch::Sender<Option<String>>,
    denied: mpsc::Sender<()>,
) {
    let send = |message: Ctl| {
        let ch = ch.clone();
        async move {
            let text = serde_json::to_string(&message).unwrap_or_default();
            ch.send_text(&text).await.is_ok()
        }
    };
    let mut nonce = proof::nonce();
    let mut challenged = send(Ctl::Challenge { nonce: nonce.clone() }).await;
    let mut deadline = Instant::now() + FIRST_PROOF;
    let refusal = loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break Some(Denial::Expired),
            event = ch.poll() => match event {
                None | Some(DataChannelEvent::OnClose) => break None,
                Some(DataChannelEvent::OnOpen) if !challenged => {
                    challenged = send(Ctl::Challenge { nonce: nonce.clone() }).await;
                }
                Some(DataChannelEvent::OnMessage(message)) => {
                    let Ok(Ctl::Auth { ticket, key, sig, cnonce, device }) = serde_json::from_slice::<Ctl>(&message.data) else {
                        break Some(Denial::Proof);
                    };
                    if !proof::verify(&key, &proof::proof_message(&ticket, &client_fp, &server_fp, &nonce), &sig) {
                        break Some(Denial::Proof);
                    }
                    let current = token_tx.borrow().clone();
                    let admitted = match gate.admit(&ticket, &proof::thumbprint(&key), &device, current.as_deref()).await {
                        Ok(a) => a,
                        Err(d) => break Some(d),
                    };
                    let Some(host_key) = gate.host_key().await else { break Some(Denial::Busy) };
                    let sig = proof::sign(&host_key, &proof::host_proof_message(&client_fp, &server_fp, &cnonce));
                    if !send(Ctl::Ok { refresh_in: admitted.refresh_in, sig, token: admitted.token.clone() }).await {
                        break None;
                    }
                    token_tx.send_replace(Some(admitted.token));
                    nonce = proof::nonce();
                    send(Ctl::Challenge { nonce: nonce.clone() }).await;
                    deadline = Instant::now() + Duration::from_secs(admitted.refresh_in) + PROOF_GRACE;
                }
                Some(_) => {}
            },
        }
    };
    if let Some(code) = refusal {
        let _ = ch.send(BytesMut::from(serde_json::to_string(&Ctl::Denied { code }).unwrap_or_default().as_bytes())).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let _ = denied.send(()).await;
}
