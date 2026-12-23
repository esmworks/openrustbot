//! The Chromium engine the desktop app runs and draws, lent to this computer's own server. Over this link the server
//! asks the app for a bot's tab, in a context that keeps the bot's sign-ins in a folder of its own, and the app answers
//! with the tab's DevTools target and the engine's port; the server then drives the tab as it drives any browser it
//! runs (`browser_engine`). The engine is a real browser in the person's window, which sites take for one, and it runs
//! only while a bot or the person has a tab in it.

use crate::App;
use crate::api::AppState;
use anyhow::bail;
use axum::extract::State;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::computer::{EngineAsk, EngineTell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// How long the app may take to open a tab: the engine may have to start first.
const OPEN_WAIT: Duration = Duration::from_secs(45);
const PING: Duration = Duration::from_secs(25);

/// A tab the app opened for a bot.
pub struct Opened {
    pub tab: Tab,
    pub target: String,
    pub port: u16,
}

/// Whether the app closed a tab, set by the link and read by the tab's session.
type Closed = Arc<AtomicBool>;

type Answer = Result<(u64, String, u16, Closed), String>;

struct Held {
    number: u64,
    asks: mpsc::UnboundedSender<String>,
    waiting: HashMap<i64, oneshot::Sender<Answer>>,
    /// The app runs an engine it was given, and needs none installed.
    own: bool,
    /// The installed engine the app was told to run.
    uses: Option<std::path::PathBuf>,
}

#[derive(Default)]
pub struct EngineLink {
    held: Mutex<Option<Held>>,
    links: AtomicU64,
    asks: AtomicI64,
    /// The tabs a session holds, by the link they were opened on, for the app to say closed: their sessions are over.
    tabs: Mutex<HashMap<(u64, u64), Weak<AtomicBool>>>,
    /// The engine's download into the data folder (`engine_install`).
    pub(crate) install: Arc<crate::browser_shell::Shell>,
}

/// A bot's tab in the app's engine: asking the app to close it is how a session there ends.
pub struct Tab {
    pub id: u64,
    link: u64,
    asks: mpsc::UnboundedSender<String>,
    closed: Closed,
}

impl Tab {
    pub fn close(&self) {
        if let Ok(text) = serde_json::to_string(&EngineAsk::Close { tab: self.id }) {
            let _ = self.asks.send(text);
        }
    }
}

impl EngineLink {
    fn with<R>(&self, f: impl FnOnce(&mut Option<Held>) -> R) -> R {
        f(&mut self.held.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Whether the app lends its engine now: it is linked and has an engine to run.
    pub fn lends(&self) -> bool {
        self.with(|h| h.as_ref().is_some_and(|held| held.own || held.uses.is_some()))
    }

    /// Whether an app is linked that can run the engine once one is installed.
    pub fn linked(&self) -> bool {
        self.with(|h| h.is_some())
    }

    /// Tells the linked app to run the engine installed at `bundle`, unless it was told already.
    pub fn use_engine(&self, bundle: &std::path::Path) {
        self.with(|h| {
            let Some(held) = h.as_mut().filter(|held| held.uses.as_deref() != Some(bundle)) else { return };
            let ask = EngineAsk::Use { app: bundle.to_string_lossy().into_owned() };
            if let Ok(text) = serde_json::to_string(&ask)
                && held.asks.send(text).is_ok()
            {
                held.uses = Some(bundle.to_owned());
            }
        });
    }

    fn offered(&self, number: u64, own: bool) {
        self.with(|h| {
            if let Some(held) = h.as_mut().filter(|held| held.number == number) {
                held.own = own;
            }
        });
    }

    /// Whether the tab is gone: the app closed it, or the link it was opened on is.
    pub fn gone(&self, tab: &Tab) -> bool {
        let link_now = self.with(|h| h.as_ref().map(|held| held.number));
        link_now != Some(tab.link) || tab.closed.load(Ordering::Acquire)
    }

    /// Asks the app for a tab at `url` in the context named `context`.
    pub async fn open(&self, context: &str, url: &str) -> anyhow::Result<Opened> {
        let id = self.asks.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        let sent = self.with(|h| {
            let held = h.as_mut()?;
            let text = serde_json::to_string(&EngineAsk::Open { id, context: context.to_owned(), url: url.to_owned() }).ok()?;
            held.waiting.insert(id, tx);
            held.asks.send(text).ok()?;
            Some((held.number, held.asks.clone()))
        });
        let Some((link, asks)) = sent else { bail!("The app's browser is not open to this server.") };
        let answer = tokio::time::timeout(OPEN_WAIT, rx).await;
        self.with(|h| {
            if let Some(held) = h.as_mut() {
                held.waiting.remove(&id);
            }
        });
        match answer {
            Ok(Ok(Ok((tab, target, port, closed)))) => Ok(Opened { tab: Tab { id: tab, link, asks, closed }, target, port }),
            Ok(Ok(Err(why))) => bail!("The app's browser did not open the tab: {why}"),
            Ok(Err(_)) => bail!("The app closed before its browser opened the tab."),
            Err(_) => bail!("The app's browser did not open the tab in {} seconds.", OPEN_WAIT.as_secs()),
        }
    }

    fn attach(&self, asks: mpsc::UnboundedSender<String>) -> u64 {
        let number = self.links.fetch_add(1, Ordering::Relaxed) + 1;
        self.with(|h| *h = Some(Held { number, asks, waiting: HashMap::new(), own: false, uses: None }));
        number
    }

    fn detach(&self, number: u64) {
        self.with(|h| {
            if h.as_ref().is_some_and(|held| held.number == number) {
                *h = None;
            }
        });
        self.tabs().retain(|(link, _), _| *link != number);
    }

    fn answer(&self, number: u64, id: i64, answer: Answer) {
        let waiting = self.with(|h| h.as_mut().filter(|held| held.number == number).and_then(|held| held.waiting.remove(&id)));
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }

    fn tabs(&self) -> std::sync::MutexGuard<'_, HashMap<(u64, u64), Weak<AtomicBool>>> {
        self.tabs.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Follows a tab the app opened, from before its session has it: the app may close it at once.
    fn opened(&self, number: u64, tab: u64) -> Closed {
        let closed = Closed::default();
        let mut tabs = self.tabs();
        // A tab the bot closed is told of by no one but its session, which is gone by now.
        tabs.retain(|_, t| t.strong_count() > 0);
        tabs.insert((number, tab), Arc::downgrade(&closed));
        closed
    }

    fn closed(&self, number: u64, tab: u64) {
        if let Some(closed) = self.tabs().remove(&(number, tab)).and_then(|t| t.upgrade()) {
            closed.store(true, Ordering::Release);
        }
    }
}

/// `GET ENGINE_PATH`: the app on the server's own machine lends its browser engine, as a WebSocket.
pub async fn socket(State(app): State<AppState>, axum::Extension(caller): axum::Extension<crate::access::Caller>, upgrade: WebSocketUpgrade) -> Response {
    if !app.config.local {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Only the app of the person who owns the machine lends its engine: a new link takes the place of the one before,
    // and the tabs it opens are reached on the ports it names, so another member could otherwise cut the owner's
    // link and point the bots' browser at a port of their choosing.
    if caller.role != protocol::account::Role::Owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    upgrade
        .on_upgrade(move |socket| async move {
            let (asks, rx) = mpsc::unbounded_channel();
            let number = app.engine_link.attach(asks);
            tracing::info!("the app lends its browser engine to the bots");
            let installed = {
                let app = app.clone();
                tokio::spawn(async move { crate::engine_install::lend_installed(&app).await })
            };
            carry(&app, number, socket, rx).await;
            installed.abort();
            app.engine_link.detach(number);
            tracing::info!("the app no longer lends its browser engine");
        })
        .into_response()
}

async fn carry(app: &App, number: u64, mut socket: WebSocket, mut asks: mpsc::UnboundedReceiver<String>) {
    let mut stopping = app.stopping.subscribe();
    let mut ping = tokio::time::interval(PING);
    ping.tick().await;
    loop {
        tokio::select! {
            _ = async { stopping.wait_for(|s| *s).await.map(|_| ()) } => return,
            msg = socket.recv() => match msg {
                Some(Ok(WsMessage::Text(text))) => match serde_json::from_str::<EngineTell>(&text) {
                    Ok(EngineTell::Opened { id, tab, target, port }) => app.engine_link.answer(number, id, Ok((tab, target, port, app.engine_link.opened(number, tab)))),
                    Ok(EngineTell::Failed { id, why }) => app.engine_link.answer(number, id, Err(why)),
                    Ok(EngineTell::Closed { tab }) => app.engine_link.closed(number, tab),
                    Ok(EngineTell::Offer { own }) => app.engine_link.offered(number, own),
                    Ok(EngineTell::Unknown) | Err(_) => {}
                },
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            ask = asks.recv() => match ask {
                Some(text) => {
                    if socket.send(WsMessage::Text(text.into())).await.is_err() {
                        return;
                    }
                }
                None => return,
            },
            _ = ping.tick() => {
                if socket.send(WsMessage::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_tab_is_followed_only_while_its_session_has_it() {
        let link = EngineLink::default();
        let (asks, _rx) = mpsc::unbounded_channel();
        let number = link.attach(asks.clone());
        let tab = |id| Tab { id, link: number, asks: asks.clone(), closed: link.opened(number, id) };
        let kept = tab(1);
        for id in 2..100 {
            link.closed(number, id);
            drop(tab(id));
        }
        assert!(!link.gone(&kept));
        assert!(link.tabs().len() <= 2, "the tabs that came and went are not kept");
        link.closed(number, 1);
        assert!(link.gone(&kept));
        // Closed before its session was told of it.
        let early = link.opened(number, 200);
        link.closed(number, 200);
        assert!(link.gone(&Tab { id: 200, link: number, asks, closed: early }));
    }
}
