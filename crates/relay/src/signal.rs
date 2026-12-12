//! The messages a client and a server exchange with the openrustbot.com signalling relay, and the socket that carries
//! them. The relay passes only the WebRTC handshake (SDP and ICE) between the two; the app's own data never goes
//! through it. The shapes are the relay's: they must stay as it reads and writes them.

use anyhow::{Context as _, bail};
use futures_util::{SinkExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

/// The relay of openrustbot.com.
pub const DEFAULT_RELAY: &str = "wss://signal.openrustbot.com/v1/signal";

/// Larger messages close the socket; an SDP with many candidates stays far below it.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// How long the relay waits for `hello`, and so how long this side waits for `welcome`.
const WELCOME_WAIT: Duration = Duration::from_secs(15);

/// Why the relay closed a socket.
pub mod close {
    /// Not JSON, not a known message, or something other than `hello` first.
    pub const BAD_MESSAGE: u16 = 4400;
    /// The ticket or resume token failed a check.
    pub const TICKET_INVALID: u16 = 4401;
    /// The ticket or resume token was used before.
    pub const TICKET_REPLAYED: u16 = 4402;
    /// Access changed: the server's access counter moved past the ticket.
    pub const REVOKED: u16 = 4403;
    /// A client's server did not come online within the wait.
    pub const HOST_OFFLINE: u16 = 4404;
    /// No `hello` in time, or no fresh ticket before the last one's window ended.
    pub const TIMEOUT: u16 = 4408;
    /// A newer socket took this one's place: a server's second socket, or a resumed client.
    pub const REPLACED: u16 = 4409;
    pub const RATE_LIMITED: u16 = 4429;
    /// The relay is full, or could not read the account service's keys; try again later.
    pub const BUSY: u16 = 4503;
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Client,
    Host,
}

/// The fields of a browser's `RTCIceCandidateInit`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IceCandidate {
    pub candidate: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_m_line_index: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username_fragment: Option<String>,
}

/// A STUN or TURN server to hand to the peer connection.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// What this side sends. A client leaves `connection_id` out of the peer messages (the relay writes its own); a server
/// names the client it answers.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Inbound {
    Hello {
        role: Role,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticket: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume: Option<String>,
    },
    /// A fresh ticket on a live socket; without one the socket closes when its window ends.
    Refresh { ticket: String },
    Offer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<String>,
        sdp: String,
    },
    Answer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<String>,
        sdp: String,
    },
    IceCandidate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<String>,
        /// `None`: no more candidates.
        candidate: Option<IceCandidate>,
    },
    Bye {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

/// What the relay sends. Times are Unix seconds. Messages this side does not use are read as `Other`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Outbound {
    Welcome {
        role: Role,
        /// A client's own id; absent for a server.
        #[serde(default)]
        connection_id: Option<String>,
        /// For a client: whether its server is connected now.
        #[serde(default)]
        host_online: Option<bool>,
        resume_token: String,
        /// When the socket closes unless a fresh ticket arrives; the resume token works until then.
        resume_expires_at: i64,
        ice_servers: Vec<IceServer>,
        ice_servers_expire_at: i64,
    },
    /// New TURN credentials, sent before the old ones run out.
    IceServers { ice_servers: Vec<IceServer>, expires_at: i64 },
    /// After a `refresh`: the window moved on, and this token resumes until its end.
    ResumeToken { resume_token: String, expires_at: i64 },
    HostOnline,
    HostOffline,
    /// To a server: a client's signalling socket opened or closed. A closed socket does not end its WebRTC connection.
    PeerJoined { connection_id: String },
    PeerLeft { connection_id: String },
    /// To a server: access to it changed. Connections of the person or sign-in session it names, or all when it names
    /// neither, must end, and tickets from before `epoch` are refused.
    AuthEvent {
        epoch: u64,
        #[serde(default)]
        user_id: Option<String>,
        #[serde(default)]
        session_id: Option<String>,
    },
    /// A message the relay could not pass on; the socket stays open.
    Error { code: String },
    Offer {
        #[serde(default)]
        connection_id: Option<String>,
        sdp: String,
    },
    Answer {
        #[serde(default)]
        connection_id: Option<String>,
        sdp: String,
    },
    IceCandidate {
        #[serde(default)]
        connection_id: Option<String>,
        candidate: Option<IceCandidate>,
    },
    IceRestart {
        #[serde(default)]
        connection_id: Option<String>,
    },
    Bye {
        #[serde(default)]
        connection_id: Option<String>,
        #[serde(default)]
        reason: Option<String>,
    },
    #[serde(other)]
    Other,
}

/// How a socket ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    /// The relay closed it with this code and reason.
    Closed(u16, String),
    /// The connection broke, or this side stopped reading.
    Lost(String),
}

impl Ended {
    /// Whether a new ticket is needed to come back: the old one and its resume token are spent or refused.
    pub fn needs_ticket(&self) -> bool {
        matches!(self, Ended::Closed(close::TICKET_INVALID | close::TICKET_REPLAYED | close::REVOKED | close::TIMEOUT, _))
    }
}

/// The fields of `welcome` a caller needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Welcome {
    pub connection_id: Option<String>,
    pub host_online: bool,
    pub resume_token: String,
    pub resume_expires_at: i64,
    pub ice_servers: Vec<IceServer>,
}

/// A live signalling socket: messages from the relay come out of `incoming`, which ends with how the socket ended;
/// `send` puts a message on it.
pub struct Socket {
    pub welcome: Welcome,
    pub incoming: mpsc::Receiver<Result<Outbound, Ended>>,
    out: mpsc::Sender<Inbound>,
}

/// TLS for the relay with the crypto named here: a program that links more than one provider (the server does,
/// through its HTTP client) has no default for rustls to take, and would fail at the first `wss://` connection.
pub(crate) fn tls() -> anyhow::Result<std::sync::Arc<rustls::ClientConfig>> {
    static CONFIG: std::sync::OnceLock<std::sync::Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    if let Some(c) = CONFIG.get() {
        return Ok(c.clone());
    }
    // ring, which WebRTC already brings, rather than a second C-built provider. It has no post-quantum key exchange,
    // which rustls now warns of; the socket carries only the handshake, and the connection it sets up is DTLS of
    // its own.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let builder = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(provider)).with_safe_default_protocol_versions()?;
    // An iPhone has no root certificates in files to read; its system checks the chain instead.
    #[cfg(target_os = "ios")]
    let builder = rustls_platform_verifier::BuilderVerifierExt::with_platform_verifier(builder)?;
    #[cfg(not(target_os = "ios"))]
    let builder = {
        let mut roots = rustls::RootCertStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
        // Said here rather than as every connection failing: a container image without its CA bundle has none.
        anyhow::ensure!(!roots.is_empty(), "no root certificates were found on this machine (is ca-certificates installed?)");
        builder.with_root_certificates(roots)
    };
    let config = builder.with_no_client_auth();
    Ok(CONFIG.get_or_init(|| std::sync::Arc::new(config)).clone())
}

impl Socket {
    /// Opens a socket to `url` and says hello with a ticket or a resume token.
    pub async fn open(url: &str, role: Role, ticket: Option<String>, resume: Option<String>) -> anyhow::Result<Socket> {
        let connector = tokio_tungstenite::Connector::Rustls(tls()?);
        let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(url, None, false, Some(connector))
            .await
            .with_context(|| format!("connecting to {url}"))?;
        let (mut sink, mut stream) = ws.split();
        let hello = serde_json::to_string(&Inbound::Hello { role, ticket, resume })?;
        sink.send(Message::text(hello)).await?;
        let first = tokio::time::timeout(WELCOME_WAIT, next(&mut stream)).await.context("the relay did not answer the hello")?;
        let welcome = match first {
            Ok(Outbound::Welcome { connection_id, host_online, resume_token, resume_expires_at, ice_servers, .. }) => {
                Welcome { connection_id, host_online: host_online.unwrap_or(false), resume_token, resume_expires_at, ice_servers }
            }
            Ok(other) => bail!("the relay answered the hello with {other:?}"),
            Err(Ended::Closed(code, reason)) => bail!(RelayRefused { code, reason }),
            Err(Ended::Lost(why)) => bail!("the relay closed the socket: {why}"),
        };
        let (in_tx, in_rx) = mpsc::channel(64);
        let (out_tx, mut out_rx) = mpsc::channel::<Inbound>(64);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    message = out_rx.recv() => {
                        let Some(message) = message else {
                            let _ = sink.close().await;
                            return;
                        };
                        let Ok(text) = serde_json::to_string(&message) else { continue };
                        if let Err(e) = sink.send(Message::text(text)).await {
                            let _ = in_tx.send(Err(Ended::Lost(e.to_string()))).await;
                            return;
                        }
                    }
                    got = next(&mut stream) => {
                        let end = got.is_err();
                        if in_tx.send(got).await.is_err() || end {
                            return;
                        }
                    }
                }
            }
        });
        Ok(Socket { welcome, incoming: in_rx, out: out_tx })
    }

    /// Sends a message; false when the socket is gone.
    pub async fn send(&self, message: Inbound) -> bool {
        self.out.send(message).await.is_ok()
    }

    /// A handle that sends on this socket, for tasks that answer for it.
    pub fn sender(&self) -> mpsc::Sender<Inbound> {
        self.out.clone()
    }
}

/// The relay refused the hello; `code` says why (see [`close`]).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("the relay refused the connection ({code} {reason})")]
pub struct RelayRefused {
    pub code: u16,
    pub reason: String,
}

/// The next message the relay sent, skipping pings and messages that are not JSON this side reads.
async fn next<S>(stream: &mut S) -> Result<Outbound, Ended>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match stream.next().await {
            None => return Err(Ended::Lost("the connection ended".into())),
            Some(Err(e)) => return Err(Ended::Lost(e.to_string())),
            Some(Ok(Message::Text(text))) => {
                if text.len() > MAX_MESSAGE_BYTES {
                    continue;
                }
                match serde_json::from_str::<Outbound>(&text) {
                    Ok(message) => return Ok(message),
                    Err(e) => tracing::debug!("a relay message this side cannot read: {e}"),
                }
            }
            Some(Ok(Message::Close(frame))) => {
                let (code, reason) = frame.map(|f| (u16::from(f.code), f.reason.to_string())).unwrap_or((u16::from(CloseCode::Normal), String::new()));
                return Err(Ended::Closed(code, reason));
            }
            Some(Ok(_)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_have_the_relays_shapes() {
        let hello = serde_json::to_value(Inbound::Hello { role: Role::Host, ticket: Some("t".into()), resume: None }).unwrap();
        assert_eq!(hello, serde_json::json!({"type": "hello", "role": "host", "ticket": "t"}));
        let candidate = Inbound::IceCandidate {
            connection_id: Some("c".repeat(16)),
            candidate: Some(IceCandidate { candidate: "candidate:1".into(), sdp_mid: Some("0".into()), sdp_m_line_index: Some(0), username_fragment: None }),
        };
        assert_eq!(
            serde_json::to_value(candidate).unwrap(),
            serde_json::json!({"type": "ice-candidate", "connectionId": "cccccccccccccccc", "candidate": {"candidate": "candidate:1", "sdpMid": "0", "sdpMLineIndex": 0}})
        );
        let done = serde_json::to_value(Inbound::IceCandidate { connection_id: None, candidate: None }).unwrap();
        assert_eq!(done, serde_json::json!({"type": "ice-candidate", "candidate": null}));
    }

    #[test]
    fn the_relays_messages_are_read_and_unknown_ones_kept_apart() {
        let welcome: Outbound = serde_json::from_str(
            r#"{"type":"welcome","role":"client","connectionId":"abcdefghijklmnop","hostOnline":true,"resumeToken":"r","resumeExpiresAt":10,"iceServers":[{"urls":["turn:x"],"username":"u","credential":"c"}],"iceServersExpireAt":20}"#,
        )
        .unwrap();
        assert!(matches!(welcome, Outbound::Welcome { host_online: Some(true), .. }));
        let event: Outbound = serde_json::from_str(r#"{"type":"auth-event","epoch":3,"userId":"user-1234"}"#).unwrap();
        assert_eq!(event, Outbound::AuthEvent { epoch: 3, user_id: Some("user-1234".into()), session_id: None });
        let ingress: Outbound = serde_json::from_str(r#"{"type":"ingress-request","requestId":"x","method":"POST","path":"/","headers":{},"body":""}"#).unwrap();
        assert_eq!(ingress, Outbound::Other);
    }

    #[test]
    fn a_spent_ticket_needs_a_new_one_and_a_broken_line_does_not() {
        assert!(Ended::Closed(close::TICKET_REPLAYED, String::new()).needs_ticket());
        assert!(!Ended::Closed(close::BUSY, String::new()).needs_ticket());
        assert!(!Ended::Lost("reset".into()).needs_ticket());
    }
}
