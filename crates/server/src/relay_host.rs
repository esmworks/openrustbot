//! The server's end of the openrustbot.com relay. A server linked to openrustbot.com keeps a socket to the relay, so a device
//! of one of its people reaches it with no address or open port of its own: the device's connection comes as a WebRTC
//! connection, its proofs are checked here against the account's tickets, and each stream it opens goes to this
//! server's own API.

use crate::access::{Kind, by_token, verify};
use crate::api::Failure;
use crate::{App, hosted};
use i18n::{Key, Text};
use protocol::TicketDevice;
use protocol::account::TICKET_REFRESH_S;
use relay::SigningKey;
use relay::host::{Admitted, Gate};
use relay::proof::Denial;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// How long a device may go between proofs. Less than a session's lease, so the session never ends between two.
const REFRESH_IN_S: u64 = TICKET_REFRESH_S as u64 - 120;
/// How often the server looks whether its link changed; a new link starts the relay without a restart.
const LINK_EVERY: Duration = Duration::from_secs(5);
/// The name a session is listed under when the device gave none.
const UNNAMED: &str = "Through the relay";

struct Door {
    app: Arc<App>,
}

/// Why a ticket was refused, in the words the device understands.
fn denial(failure: Failure) -> Denial {
    match failure.2 {
        Text::Key(Key::TicketRevoked, _) => Denial::Revoked,
        _ if failure.0 == axum::http::StatusCode::FORBIDDEN => Denial::Access,
        _ if failure.0.is_server_error() => Denial::Busy,
        _ => Denial::Ticket,
    }
}

#[async_trait::async_trait]
impl Gate for Door {
    async fn host_ticket(&self) -> anyhow::Result<String> {
        match hosted::host_ticket(&self.app).await? {
            Some(t) if !t.is_empty() => Ok(t),
            Some(_) => anyhow::bail!("the account service gave no ticket"),
            None => anyhow::bail!("the server is not linked to openrustbot.com"),
        }
    }

    async fn host_key(&self) -> Option<SigningKey> {
        let state = self.app.link.lock().await;
        state.link.as_ref().filter(|l| l.kind == Kind::Openrustbot).and_then(|l| l.host_key.clone())
    }

    async fn admit(&self, ticket: &str, jkt: &str, device: &str, current: Option<&str>) -> Result<Admitted, Denial> {
        let app = &self.app;
        if !app.link.lock().await.link.as_ref().is_some_and(|l| l.kind == Kind::Openrustbot) {
            return Err(Denial::Access);
        }
        let claims = verify(app, ticket).await.map_err(denial)?;
        // The proof showed the device holds the key `jkt` names; the ticket must be for that key.
        if claims.cnf.as_ref().map(|c| c.jkt.as_str()) != Some(jkt) {
            return Err(Denial::Proof);
        }
        if let Some(token) = current
            && hosted::renew(app, &claims, token).await.map_err(denial)?
        {
            return Ok(Admitted { token: token.to_owned(), refresh_in: REFRESH_IN_S });
        }
        let device = match device.trim() {
            "" => UNNAMED,
            d => d,
        };
        let given = TicketDevice { ticket: ticket.to_owned(), device: device.to_owned() };
        let session = hosted::exchange(app, claims, &given).await.map_err(denial)?;
        Ok(Admitted { token: session.token, refresh_in: REFRESH_IN_S })
    }

    async fn holds(&self, token: &str) -> bool {
        // A database that cannot be read ends nothing.
        by_token(&self.app, token).await.map(|c| c.is_some()).unwrap_or(true)
    }

    async fn access_changed(&self, _epoch: u64) {
        // The counter is read from the account itself, not taken from the relay's word.
        if let Err(e) = hosted::poll(&self.app).await {
            tracing::debug!("reading the access counter after the relay's notice failed: {e:#}");
        }
    }

    fn local(&self) -> SocketAddr {
        let listen = self.app.config.listen;
        let ip = match listen.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        SocketAddr::new(ip, self.app.port.get().copied().unwrap_or(listen.port()))
    }
}

/// The relay for the current link, and what tells this link from another: the server's id and key.
async fn wanted(app: &App) -> Option<(String, String)> {
    let state = app.link.lock().await;
    let link = state.link.as_ref().filter(|l| l.kind == Kind::Openrustbot)?;
    let key = hosted::public_key(link.host_key.as_ref()?);
    let url = match &app.config.relay {
        Some(url) => url.clone(),
        None if link.service == hosted::DEFAULT_SERVICE => relay::signal::DEFAULT_RELAY.to_owned(),
        None => return None,
    };
    Some((url, format!("{}:{key}", link.server)))
}

/// Keeps the server at the relay while it is linked to openrustbot.com, and away once the link goes or changes.
pub fn spawn(app: Arc<App>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut access = app.access_changed.subscribe();
        let mut running: Option<(String, watch::Sender<bool>, JoinHandle<()>)> = None;
        loop {
            let want = wanted(&app).await;
            if running.as_ref().map(|r| &r.0) != want.as_ref().map(|w| &w.1) {
                if let Some((_, stop, task)) = running.take() {
                    stop.send_replace(true);
                    let _ = task.await;
                }
                if let Some((url, id)) = want {
                    let (stop, stopped) = watch::channel(false);
                    let gate = Arc::new(Door { app: app.clone() });
                    let task = tokio::spawn(relay::host::serve(url, gate, Default::default(), stopped));
                    running = Some((id, stop, task));
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(LINK_EVERY) => {}
                _ = access.changed() => {}
                _ = stopping.wait_for(|s| *s) => break,
            }
        }
        if let Some((_, stop, task)) = running {
            stop.send_replace(true);
            let _ = task.await;
        }
    })
}
