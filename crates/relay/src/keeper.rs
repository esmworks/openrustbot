//! A tunnel kept up for as long as it is wanted. A connection through the relay ends when a network changes or the
//! server restarts; an app that opened a server should not have to notice, so the tunnel is made again, and the
//! address and session to use at each moment are published as they change.

use crate::account::Failed;
use crate::client::{self, Refused, Tickets};
use crate::peer::Options;
use crate::proof::Denial;
use ed25519_dalek::SigningKey;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// The longest wait between two tries.
const MOST_WAIT: Duration = Duration::from_secs(60);

/// Why there is no tunnel now.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// The server is not connected to the relay.
    Offline,
    Denied(Denial),
    /// The other end did not prove it holds the server's key.
    NotTheServer,
    /// The other end does not speak this tunnel.
    Silent,
    /// The account no longer takes this device's sign-in.
    SignedOut,
    /// The account gives no ticket for this server: the person is no longer a member, or it is gone.
    NoAccess,
    Failed(String),
}

impl Trouble {
    pub fn of(e: &anyhow::Error) -> Trouble {
        if let Some(r) = e.downcast_ref::<Refused>() {
            return match r {
                Refused::Offline => Trouble::Offline,
                Refused::Denied(d) => Trouble::Denied(*d),
                Refused::NotTheServer => Trouble::NotTheServer,
                Refused::Silent => Trouble::Silent,
            };
        }
        match e.downcast_ref::<Failed>() {
            Some(Failed::SignedOut) => Trouble::SignedOut,
            Some(Failed::Refused { status: 403 | 404, .. }) => Trouble::NoAccess,
            _ => Trouble::Failed(format!("{e:#}")),
        }
    }

    /// Whether trying again cannot help until the person does something. A silent end or one that is not the
    /// server is tried again: a slow answer or a relay having a bad moment looks the same at first.
    pub(crate) fn lasting(&self) -> bool {
        matches!(self, Trouble::SignedOut | Trouble::NoAccess)
    }
}

/// Where the tunnel stands.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Connecting,
    /// Requests go to `base` with `token`.
    Up { base: String, token: String },
    /// Lost or not made; another try comes.
    Down(Trouble),
    /// Given up: trying again cannot help.
    Over(Trouble),
}

/// A tunnel being kept. Dropping it ends the tunnel.
pub struct Kept {
    state: watch::Receiver<State>,
    task: JoinHandle<()>,
}

impl Kept {
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<State> {
        self.state.clone()
    }

    /// The first try's outcome: where requests go, or why there is no tunnel.
    pub async fn first(&self) -> Result<(String, String), Trouble> {
        first(self.state.clone()).await
    }
}

/// [`Kept::first`], from a receiver of its state, for a caller that cannot hold the `Kept` while it waits.
pub async fn first(mut state: watch::Receiver<State>) -> Result<(String, String), Trouble> {
    let reached = state.wait_for(|s| *s != State::Connecting).await.map(|s| s.clone());
    match reached {
        Ok(State::Up { base, token }) => Ok((base, token)),
        Ok(State::Down(t) | State::Over(t)) => Err(t),
        Ok(State::Connecting) | Err(_) => Err(Trouble::Failed("the tunnel stopped".into())),
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Keeps a tunnel to the server `tickets` are for, through the relay at `url`, until the returned value is dropped.
/// Must be called within a Tokio runtime, which runs the tunnel.
pub fn keep(url: String, key: SigningKey, device: String, tickets: Arc<dyn Tickets>, options: Options) -> Kept {
    let (tx, state) = watch::channel(State::Connecting);
    let task = tokio::spawn(async move {
        let mut wait = Duration::from_secs(1);
        loop {
            match client::connect(&url, key.clone(), &device, tickets.clone(), &options).await {
                Ok(tunnel) => {
                    wait = Duration::from_secs(1);
                    let base = tunnel.base();
                    let mut tokens = tunnel.tokens();
                    tx.send_replace(State::Up { base: base.clone(), token: tunnel.token() });
                    let why = loop {
                        tokio::select! {
                            why = tunnel.closed() => break why,
                            changed = tokens.changed() => {
                                if changed.is_err() {
                                    break "the connection ended".to_owned();
                                }
                                let token = tokens.borrow_and_update().clone();
                                tx.send_replace(State::Up { base: base.clone(), token });
                            }
                        }
                    };
                    tracing::info!("the tunnel ended: {why}");
                    tx.send_replace(State::Down(Trouble::Failed(why)));
                }
                Err(e) => {
                    let trouble = Trouble::of(&e);
                    tracing::info!("no tunnel: {e:#}");
                    if trouble.lasting() {
                        tx.send_replace(State::Over(trouble));
                        return;
                    }
                    tx.send_replace(State::Down(trouble));
                }
            }
            tokio::time::sleep(crate::spread(wait)).await;
            wait = (wait * 2).min(MOST_WAIT);
            // A caller asking now waits for this try, rather than reading the last one's failure and waiting on its own.
            tx.send_replace(State::Connecting);
        }
    });
    Kept { state, task }
}
