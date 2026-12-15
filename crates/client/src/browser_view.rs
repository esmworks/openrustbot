//! The bot's browser on the server as its owner watches it: the page's pictures as JPEG, the person's mouse and keys
//! as RFB's messages, and JSON text frames that say what the browser shows and carry what the person asks of it
//! (`protocol::computer::BROWSER_WATCH_QUERY`). A server that knows nothing of watching speaks RFB's screen instead.

use crate::{Api, Screen, rfb};
use futures_util::{SinkExt, StreamExt};
use protocol::computer::{BROWSER_GLANCE_QUERY, BROWSER_WATCH_QUERY, BrowserAsk, BrowserSays};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

impl Api {
    /// Watches the bot's own browser on the server until it closes, `input` closes, or the connection drops: `on`
    /// hears each picture of the page as [`Screen::Jpeg`] and what the server says of the browser as
    /// [`Screen::Browser`]; from a server that does not watch, the screen as [`Api::watch_screen`] tells it. What comes on `asks` goes to the server; what comes on `input` reaches the page only while
    /// the person holds the browser. A server that never says [`BrowserSays::Watching`] gives the browser to the
    /// person at once.
    pub async fn view_browser(
        &self,
        bot: &str,
        mut input: mpsc::UnboundedReceiver<Vec<u8>>,
        mut asks: mpsc::UnboundedReceiver<BrowserAsk>,
        mut on: impl FnMut(Screen<'_>) + Send,
    ) -> anyhow::Result<()> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}?{BROWSER_WATCH_QUERY}", protocol::computer::browser_screen_path(bot)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let ws = match tokio_tungstenite::connect_async(req).await {
            Ok((ws, _)) => ws,
            Err(tungstenite::Error::Http(answer)) if answer.status() == tungstenite::http::StatusCode::CONFLICT => {
                return Err(crate::BrowserOnComputer.into());
            }
            Err(e) => return Err(e.into()),
        };
        let (mut tx, mut rx) = ws.split();
        let mut screen = rfb::Viewer::default();
        let mut watching = false;
        let mut asking = true;
        loop {
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Binary(data))) if watching => {
                        on(Screen::Jpeg(&data));
                        tx.send(tungstenite::Message::Binary(rfb::next_picture().into())).await?;
                    }
                    Some(Ok(tungstenite::Message::Binary(data))) => {
                        let (events, out) = screen.push(&data)?;
                        if !out.is_empty() {
                            tx.send(tungstenite::Message::Binary(out.into())).await?;
                        }
                        for event in events {
                            match event {
                                rfb::Event::Ready { .. } => on(Screen::Live),
                                rfb::Event::Drawn => on(Screen::Frame(&screen.frame)),
                                rfb::Event::Pointer(shape) => on(Screen::Pointer(shape)),
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(tungstenite::Message::Text(text))) => match serde_json::from_str::<BrowserSays>(&text) {
                        Ok(says) => {
                            if says == BrowserSays::Watching {
                                watching = true;
                                on(Screen::Live);
                            }
                            on(Screen::Browser(says));
                        }
                        Err(e) => eprintln!("the browser's screen said what is not known: {e}"),
                    },
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
                bytes = input.recv() => match bytes {
                    Some(bytes) if watching || screen.ready() => tx.send(tungstenite::Message::Binary(bytes.into())).await?,
                    Some(_) => {}
                    None => {
                        let _ = tx.send(tungstenite::Message::Close(None)).await;
                        return Ok(());
                    }
                },
                ask = asks.recv(), if asking => match ask {
                    Some(ask) => tx.send(tungstenite::Message::Text(serde_json::to_string(&ask)?.into())).await?,
                    None => asking = false,
                },
            }
        }
    }

    /// Glances at the bot's browser on the server until it closes, the connection drops, or the future is dropped: `on`
    /// hears a picture of the page as [`Screen::Jpeg`] at most once every `every`, and what the server says of the
    /// browser as [`Screen::Browser`]. Nothing goes to the page. How it ended says whether to glance again.
    pub async fn glance_browser(&self, bot: &str, every: std::time::Duration, mut on: impl FnMut(Screen<'_>) + Send) -> anyhow::Result<Glanced> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}?{BROWSER_GLANCE_QUERY}", protocol::computer::browser_screen_path(bot)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let ws = match tokio_tungstenite::connect_async(req).await {
            Ok((ws, _)) => ws,
            Err(tungstenite::Error::Http(answer)) if answer.status().is_client_error() => return Ok(Glanced::Refused),
            Err(e) => return Err(e.into()),
        };
        let (mut tx, mut rx) = ws.split();
        let mut watching = false;
        // The next picture is asked for once `every` has passed since the last one came.
        let mut ask_at: Option<tokio::time::Instant> = None;
        loop {
            let due = ask_at;
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Binary(_))) if !watching => break,
                    Some(Ok(tungstenite::Message::Binary(data))) => {
                        on(Screen::Jpeg(&data));
                        ask_at = Some(tokio::time::Instant::now() + every);
                    }
                    Some(Ok(tungstenite::Message::Text(text))) => match serde_json::from_str::<BrowserSays>(&text) {
                        Ok(says) => {
                            if says == BrowserSays::Watching {
                                watching = true;
                                on(Screen::Live);
                            }
                            on(Screen::Browser(says));
                        }
                        Err(e) => eprintln!("the browser's screen said what is not known: {e}"),
                    },
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(Glanced::Ended),
                    // The server lets a glance go without a closing handshake once it has said the browser closed.
                    Some(Err(_)) if watching => return Ok(Glanced::Ended),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
                () = async { tokio::time::sleep_until(due.unwrap_or_else(tokio::time::Instant::now)).await }, if due.is_some() => {
                    ask_at = None;
                    tx.send(tungstenite::Message::Binary(rfb::next_picture().into())).await?;
                }
            }
        }
        let _ = tx.send(tungstenite::Message::Close(None)).await;
        Ok(Glanced::NoWatching)
    }
}

/// How a glance at the bot's browser ended ([`Api::glance_browser`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glanced {
    /// The browser closed, or the server let the glance go.
    Ended,
    /// The server refused it for now: the bot browses on its computer's desktop (which lasts while that computer is
    /// awake), the browser is off, or the app's key is not let in.
    Refused,
    /// The server does not watch: it would give the browser to the person, so it is not glanced at again.
    NoWatching,
}
