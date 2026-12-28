//! The device's side: a WebRTC connection to a server through the relay, the proofs on `ctl`, and a port on this
//! computer's loopback that carries each TCP connection to the server's API, so the app talks to it as to any server.

use crate::channel;
use crate::host::{CTL, NO_WAY, TCP};
use crate::keeper::Trouble;
use crate::peer::{Options, Peer, ended};
use crate::proof::{self, Ctl, Denial};
use crate::signal::{Inbound, Outbound, Role, Socket};
use anyhow::{Context as _, bail};
use ed25519_dalek::SigningKey;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::PeerConnection;

/// How long the device waits for its server to come online at the relay.
const HOST_WAIT: Duration = Duration::from_secs(20);
/// How long the connection may take to come up.
const CONNECT_WAIT: Duration = Duration::from_secs(30);
/// How many seconds the device must have been running while it tried before it says there is no way. A phone that slept
/// through its try finds the time run out on waking, and has tried nothing.
const TRIED: u32 = 6;
/// How soon a tunnel that hears nothing from the server ends, unless the caller says otherwise: disconnected after
/// 4 s, failed 6 s later. A connection that died under a phone put away, or on a network that changed, would otherwise
/// look up for half a minute while every request into it hangs; ending it lets the keeper make a new one.
const GIVES_UP: (Duration, Duration) = (Duration::from_secs(4), Duration::from_secs(6));
/// How soon a fresh ticket the account did not give is asked for again, while the last proof still holds.
const TICKET_AGAIN: Duration = Duration::from_secs(5);

/// A ticket from the account for the server, and the server's key as the account registered it.
#[derive(Debug, Clone)]
pub struct Issued {
    pub ticket: String,
    pub host_key: String,
}

/// Where the device gets its tickets: the account service, for the device key the tunnel proves.
#[async_trait::async_trait]
pub trait Tickets: Send + Sync + 'static {
    async fn ticket(&self) -> anyhow::Result<Issued>;
}

/// Why a connection could not be made.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("the server is not connected to the relay")]
    Offline,
    #[error("{0}")]
    Denied(Denial),
    /// The other end did not prove it holds the server's key: someone between the two.
    #[error("the other end is not the server")]
    NotTheServer,
    /// The connection came up but the other end does not speak this tunnel: another program, or an older version.
    #[error("the server does not answer on the tunnel")]
    Silent,
}

/// A live connection to the server. `base` is where the app sends its requests; `token` the session they carry.
pub struct Tunnel {
    pub port: u16,
    token: watch::Receiver<String>,
    closed: watch::Receiver<Option<String>>,
    pc: Arc<dyn PeerConnection>,
    tasks: Vec<JoinHandle<()>>,
}

impl Tunnel {
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The session the server gave with the last accepted proof.
    pub fn token(&self) -> String {
        self.token.borrow().clone()
    }

    /// A receiver that changes when a fresh proof gives a new session.
    pub fn tokens(&self) -> watch::Receiver<String> {
        self.token.clone()
    }

    /// Waits until the connection ends, and says why.
    pub async fn closed(&self) -> String {
        let mut closed = self.closed.clone();
        loop {
            if let Some(why) = closed.borrow().clone() {
                return why;
            }
            if closed.changed().await.is_err() {
                return "the connection ended".into();
            }
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        let pc = self.pc.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                let _ = pc.close().await;
            });
        }
    }
}

/// Connects to the server the tickets are for, through the relay at `url`, proving the device holds `key`. The server
/// lists the session under `device`.
pub async fn connect(url: &str, key: SigningKey, device: &str, tickets: Arc<dyn Tickets>, options: &Options) -> anyhow::Result<Tunnel> {
    let device = device.to_owned();
    let issued = tickets.ticket().await?;
    let mut socket = Socket::open(url, Role::Client, Some(issued.ticket.clone()), None).await?;
    if !socket.welcome.host_online {
        let online = async {
            while let Some(Ok(message)) = socket.incoming.recv().await {
                if message == Outbound::HostOnline {
                    return true;
                }
            }
            false
        };
        if !tokio::time::timeout(HOST_WAIT, online).await.unwrap_or(false) {
            bail!(Refused::Offline);
        }
    }
    let options = Options { gives_up: options.gives_up.or(Some(GIVES_UP)), ..options.clone() };
    let mut peer = Peer::new(&socket.welcome.ice_servers, &options).await?;
    let ctl = peer.pc.create_data_channel(CTL, None).await?;
    let sdp = peer.offer().await?;
    socket.send(Inbound::Offer { connection_id: None, sdp }).await;
    let up = async {
        let open = channel::opened(&ctl);
        tokio::pin!(open);
        let mut awake = 0;
        let mut second = tokio::time::interval(Duration::from_secs(1));
        // Seconds slept through are not made up for.
        second.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = second.tick() => awake += 1,
                // Not waited out: another try may find the way this one did not.
                _ = ended(&mut peer.state) => {
                    if peer.was_connected() {
                        bail!("the connection was lost as it came up");
                    }
                    if awake >= TRIED {
                        socket.send(Inbound::Bye { connection_id: None, reason: Some(NO_WAY.into()) }).await;
                    }
                    bail!("no way to the server was found from this network");
                }
                is_open = &mut open => return if is_open { Ok(()) } else { Err(anyhow::anyhow!("the server closed the connection")) },
                Some(c) = peer.candidates.recv() => { socket.send(Inbound::IceCandidate { connection_id: None, candidate: c }).await; }
                got = socket.incoming.recv() => match got {
                    Some(Ok(Outbound::Answer { sdp, .. })) => peer.accept(sdp).await?,
                    Some(Ok(Outbound::IceCandidate { candidate, .. })) => { let _ = peer.add_candidate(candidate).await; }
                    Some(Ok(Outbound::Bye { reason, .. })) => bail!("the server ended the connection ({})", reason.unwrap_or_default()),
                    Some(Ok(Outbound::HostOffline)) => bail!(Refused::Offline),
                    Some(Ok(_)) => {}
                    Some(Err(end)) => bail!("the relay closed the socket: {end:?}"),
                    None => bail!("the relay socket ended"),
                },
            }
        }
    };
    tokio::time::timeout(CONNECT_WAIT, up).await.context("the connection did not come up in time")??;
    // Up: the relay is not needed any more, and a closed socket does not end the connection.
    drop(socket);
    let (client_fp, server_fp) = peer.fingerprints().await.context("no DTLS fingerprints")?;

    let mut nonce = next_challenge(&ctl).await?;
    let (refresh_in, token) = prove(&ctl, &key, &device, &issued, &client_fp, &server_fp, &nonce).await?;
    let mut proved = tokio::time::Instant::now();
    // Spent: the server sends the next challenge after its answer.
    nonce = String::new();
    let (token_tx, token_rx) = watch::channel(token);
    let (closed_tx, closed_rx) = watch::channel::<Option<String>>(None);
    let pc = peer.pc.clone();

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let streams_pc = pc.clone();
    let streams = tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            let pc = streams_pc.clone();
            tokio::spawn(async move {
                let Ok(ch) = pc.create_data_channel(TCP, None).await else { return };
                if channel::opened(&ch).await {
                    let mut stream = channel::stream(ch, vec![]);
                    let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
                }
            });
        }
    });

    let keeper = tokio::spawn(async move {
        let mut refresh_in = refresh_in;
        let why = loop {
            let wait = Duration::from_secs((refresh_in * 3 / 4).max(5));
            tokio::select! {
                _ = ended(&mut peer.state) => break "the connection was lost".to_owned(),
                _ = tokio::time::sleep(wait) => {}
            }
            // The server sent its next challenge right after the last proof.
            if nonce.is_empty() {
                match next_challenge(&ctl).await {
                    Ok(n) => nonce = n,
                    Err(e) => break e.to_string(),
                }
            }
            // The account having a bad moment does not end a connection whose proof still holds: it is asked again
            // until then. One that no longer gives this device tickets ends it at once.
            let held_until = proved + Duration::from_secs(refresh_in);
            let issued = loop {
                match tickets.ticket().await {
                    Ok(i) => break Ok(i),
                    Err(e) if !Trouble::of(&e).lasting() && tokio::time::Instant::now() + TICKET_AGAIN < held_until => {
                        tracing::info!("no fresh ticket yet, asking again: {e:#}");
                        tokio::select! {
                            _ = ended(&mut peer.state) => break Err("the connection was lost".to_owned()),
                            _ = tokio::time::sleep(TICKET_AGAIN) => {}
                        }
                    }
                    Err(e) => break Err(format!("no fresh ticket: {e:#}")),
                }
            };
            let issued = match issued {
                Ok(i) => i,
                Err(why) => break why,
            };
            match prove(&ctl, &key, &device, &issued, &client_fp, &server_fp, &nonce).await {
                Ok((next, token)) => {
                    refresh_in = next;
                    proved = tokio::time::Instant::now();
                    token_tx.send_replace(token);
                    nonce = String::new();
                }
                Err(e) => break e.to_string(),
            }
        };
        closed_tx.send_replace(Some(why));
    });
    Ok(Tunnel { port, token: token_rx, closed: closed_rx, pc, tasks: vec![streams, keeper] })
}

/// The next message on `ctl`, as text this side reads.
async fn next_ctl(ctl: &Arc<dyn DataChannel>) -> anyhow::Result<Ctl> {
    while let Some(event) = ctl.poll().await {
        match event {
            DataChannelEvent::OnMessage(m) => match serde_json::from_slice::<Ctl>(&m.data) {
                Ok(message) => return Ok(message),
                Err(e) => tracing::debug!("a ctl message this side cannot read: {e}"),
            },
            DataChannelEvent::OnClose => break,
            _ => {}
        }
    }
    bail!("the server closed the connection")
}

async fn next_challenge(ctl: &Arc<dyn DataChannel>) -> anyhow::Result<String> {
    let wait = async {
        loop {
            match next_ctl(ctl).await? {
                Ctl::Challenge { nonce } => return Ok(nonce),
                Ctl::Denied { code } => bail!(Refused::Denied(code)),
                _ => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), wait).await.map_err(|_| Refused::Silent)?
}

/// Sends a proof for `nonce` and waits for the server's: the time until the next one is due and the session.
async fn prove(
    ctl: &Arc<dyn DataChannel>,
    key: &SigningKey,
    device: &str,
    issued: &Issued,
    client_fp: &str,
    server_fp: &str,
    nonce: &str,
) -> anyhow::Result<(u64, String)> {
    let cnonce = proof::nonce();
    let auth = Ctl::Auth {
        ticket: issued.ticket.clone(),
        key: proof::public_key(key),
        sig: proof::sign(key, &proof::proof_message(&issued.ticket, client_fp, server_fp, nonce)),
        cnonce: cnonce.clone(),
        device: device.to_owned(),
    };
    ctl.send_text(&serde_json::to_string(&auth)?).await?;
    let answer = async {
        loop {
            match next_ctl(ctl).await? {
                Ctl::Ok { refresh_in, sig, token } => {
                    if !proof::verify(&issued.host_key, &proof::host_proof_message(client_fp, server_fp, &cnonce), &sig) {
                        bail!(Refused::NotTheServer);
                    }
                    return Ok((refresh_in, token));
                }
                Ctl::Denied { code } => bail!(Refused::Denied(code)),
                _ => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), answer).await.context("the server did not answer the proof")?
}
