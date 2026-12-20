//! The bot's browser on the server, on its owner's screen: where no computer of the bot's shows a desktop (Docker is
//! not on this server, or the bot's computer is made from an image without one), the bot browses in a headless
//! browser nobody sees, and a page that asks whether a person is there, or for a sign-in only the person can give,
//! stops it. Here the owner opens that browser in the app, sees it live and uses its mouse and keyboard; the bot's
//! steps in the browser wait meanwhile, since the person holds it, and go on once the person closes it.
//!
//! It speaks RFB, the protocol of the computer's screen (`computer::screen`), so the app shows it with the same viewer:
//! the browser's pictures of the page (`Page.startScreencast`) are sent as what changed of the screen, packed as RFB's
//! ZRLE packs it, and the viewer's mouse, keys and pasted text become the browser's input.

use crate::App;
use crate::access::Caller;
use crate::api::{Failure, own_bot};
use crate::browser::{Session, with_page_aside};
use crate::computer::rfb_filter::{Refused, length};
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use anyhow::Context;
use i18n::Key;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the person holds the browser at most, and with nothing done in it.
pub(crate) const HELD_MAX: Duration = Duration::from_secs(30 * 60);
pub(crate) const IDLE_MAX: Duration = Duration::from_secs(10 * 60);
/// The size of the browser's window (`browser::Session::prepare`), and so of the screen.
pub(crate) const WIDTH: u32 = 1280;
pub(crate) const HEIGHT: u32 = 800;
/// RFB's encodings this side sends.
const ZRLE: i32 = 16;
const DESKTOP_SIZE: i32 = -223;

/// `GET /api/bots/{bot}/browser/screen`: the bot's headless browser as a live screen the owner uses, a WebSocket of
/// RFB in binary frames.
pub async fn screen(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    Query(opened): Query<Opened>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failure> {
    own_bot(&app, &caller.person, &bot).await?;
    // A bot that browses on its computer's desktop is seen and taken over there, with the computer's own screen.
    // A conflict of its own, so the app opens the computer's screen for this answer alone, not for a link that failed.
    if crate::computer::browser_link::on_desktop(&app, &bot).await {
        return Err(Failure(axum::http::StatusCode::CONFLICT, protocol::ErrorCode::Conflict, Key::BrowserScreenOnComputer.into()));
    }
    Ok(upgrade
        .on_upgrade(move |socket| async move {
            let done = if opened.watch == Some(1) {
                crate::browser_watch::serve(app, bot.clone(), socket, opened.glance == Some(1)).await
            } else {
                with_page_aside(&app, &bot, async |s| serve(s, socket).await).await
            };
            if let Err(e) = done {
                tracing::debug!(bot, "the browser's screen closed: {e:#}");
            }
        })
        .into_response())
}

/// How the app opened the screen: with `watch=1` ([`protocol::computer::BROWSER_WATCH_QUERY`]) it watches first, and
/// with `glance=1` as well ([`protocol::computer::BROWSER_GLANCE_QUERY`]) it only glances at the page.
#[derive(serde::Deserialize, Default)]
pub struct Opened {
    watch: Option<u8>,
    glance: Option<u8>,
}

/// Shows the browser to the viewer on `socket` and takes its input, until either side closes or a limit is reached.
async fn serve(s: &mut Session, mut socket: WebSocket) -> anyhow::Result<()> {
    send(&mut socket, server_hello()).await?;
    let mut viewer = Viewer::default();
    let mut input = Input::default();
    let mut shown: Option<Picture> = None;
    let mut fresh: Option<Picture> = None;
    let mut wanted = false;
    let mut zlib = flate2::Compress::new(flate2::Compression::fast(), true);
    let started = Instant::now();
    let mut acted = Instant::now();
    s.call("Page.startScreencast", json!({ "format": "png", "maxWidth": WIDTH, "maxHeight": HEIGHT, "everyNthFrame": 1 })).await?;
    let ended = loop {
        if started.elapsed() > HELD_MAX || acted.elapsed() > IDLE_MAX {
            break Ok(());
        }
        tokio::select! {
            msg = socket.recv() => match msg {
                Some(Ok(WsMessage::Binary(data))) => {
                    let said = match viewer.push(&data) {
                        Ok(said) => said,
                        Err(e) => break Err(anyhow::anyhow!("the viewer's stream: {e}")),
                    };
                    for m in said {
                        match m {
                            Said::Chosen => send(&mut socket, vec![0, 0, 0, 0]).await?,
                            Said::Hello => send(&mut socket, server_init()).await?,
                            Said::Update { incremental } => {
                                wanted = true;
                                if !incremental {
                                    // The whole screen is asked for: what was sent is not known to be there.
                                    if let Some(all) = shown.take() {
                                        fresh.get_or_insert(all);
                                    }
                                }
                            }
                            Said::Input(m) => {
                                acted = Instant::now();
                                for (method, params) in input.events(m) {
                                    s.call(method, params).await?;
                                }
                            }
                        }
                    }
                }
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break Ok(()),
                Some(Ok(_)) => {}
            },
            event = s.next_event(tokio::time::Instant::now() + Duration::from_millis(500)) => {
                if let Some(e) = event?
                    && e.get("method").and_then(Value::as_str) == Some("Page.screencastFrame")
                {
                    let id = e.pointer("/params/sessionId").cloned().unwrap_or(Value::Null);
                    s.call("Page.screencastFrameAck", json!({ "sessionId": id })).await?;
                    let png = e.pointer("/params/data").and_then(Value::as_str).unwrap_or_default();
                    if let Some(p) = decode(png) {
                        fresh = Some(p);
                    }
                }
            }
        }
        if wanted
            && viewer.ready()
            && let Some(now) = fresh.take()
        {
            if let Some(update) = update(shown.as_ref(), &now, &mut zlib) {
                send(&mut socket, update).await?;
                wanted = false;
            }
            shown = Some(now);
        }
    };
    let _ = s.call("Page.stopScreencast", json!({})).await;
    s.frames.clear();
    ended
}

pub(crate) async fn send(socket: &mut WebSocket, bytes: Vec<u8>) -> anyhow::Result<()> {
    socket.send(WsMessage::Binary(bytes.into())).await.context("the viewer went away")
}

/// The version this side speaks, then security type None as the only one.
pub(crate) fn server_hello() -> Vec<u8> {
    let mut out = b"RFB 003.008\n".to_vec();
    out.extend_from_slice(&[1, 1]);
    out
}

/// The screen's size, its pixel format (32 bits, 24 deep, little end first, red at bit 16) and its name.
pub(crate) fn server_init() -> Vec<u8> {
    let mut out = vec![];
    out.extend_from_slice(&(WIDTH as u16).to_be_bytes());
    out.extend_from_slice(&(HEIGHT as u16).to_be_bytes());
    out.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    let name = b"browser";
    out.extend_from_slice(&(name.len() as u32).to_be_bytes());
    out.extend_from_slice(name);
    out
}

/// What the viewer said that this side acts on.
#[derive(Debug, PartialEq)]
pub(crate) enum Said {
    /// The viewer took security None: it is told that passed.
    Chosen,
    /// The handshake is done: the screen is described to it.
    Hello,
    Update { incremental: bool },
    Input(Message),
}

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum Message {
    Key { down: bool, sym: u32 },
    Pointer { buttons: u8, x: u16, y: u16 },
    Paste(String),
}

/// The viewer's stream as it comes: its handshake (version, security type, shared flag), then its messages.
#[derive(Default)]
pub(crate) struct Viewer {
    buf: Vec<u8>,
    /// Bytes of the handshake read: its version (12), its security type (1) and whether it shares (1).
    shook: usize,
}

const HANDSHAKE: &[u8; 13] = b"RFB 003.008\n\x01";

impl Viewer {
    /// A viewer that sends only its messages, with no handshake before them.
    pub(crate) fn shaken() -> Self {
        Viewer { buf: vec![], shook: 14 }
    }

    pub(crate) fn ready(&self) -> bool {
        self.shook == 14
    }

    pub(crate) fn push(&mut self, data: &[u8]) -> Result<Vec<Said>, Refused> {
        self.buf.extend_from_slice(data);
        let mut out = vec![];
        // The viewer waits for the security result before it says whether it shares, so each is answered in turn.
        if self.shook < 13 {
            let n = (13 - self.shook).min(self.buf.len());
            if self.buf.get(..n) != HANDSHAKE.get(self.shook..self.shook + n) {
                return Err(Refused::Handshake);
            }
            self.buf.drain(..n);
            self.shook += n;
            if self.shook == 13 {
                out.push(Said::Chosen);
            }
        }
        if self.shook == 13 && !self.buf.is_empty() {
            self.buf.drain(..1);
            self.shook = 14;
            out.push(Said::Hello);
        }
        if !self.ready() {
            return Ok(out);
        }
        let mut at = 0;
        while let Some(rest) = self.buf.get(at..).filter(|r| !r.is_empty()) {
            let Some(len) = length(rest)? else { break };
            let Some(msg) = rest.get(..len) else { break };
            at += len;
            let u16_at = |i: usize| msg.get(i..i + 2).and_then(|b| b.try_into().ok()).map_or(0, u16::from_be_bytes);
            let u32_at = |i: usize| msg.get(i..i + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_be_bytes);
            match msg.first() {
                Some(3) => out.push(Said::Update { incremental: msg.get(1) == Some(&1) }),
                Some(4) => out.push(Said::Input(Message::Key { down: msg.get(1) == Some(&1), sym: u32_at(4) })),
                Some(5) => out.push(Said::Input(Message::Pointer { buttons: msg.get(1).copied().unwrap_or(0) & 0x7f, x: u16_at(2), y: u16_at(4) })),
                // RFB's clipboard is Latin-1: each byte is its character.
                Some(6) => out.push(Said::Input(Message::Paste(msg.get(8..).unwrap_or_default().iter().map(|b| char::from(*b)).collect()))),
                _ => {}
            }
        }
        self.buf.drain(..at);
        Ok(out)
    }
}

/// A picture of the page: RGBA rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> &[u8] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba.get(i..i + 4).unwrap_or(&[0, 0, 0, 0])
    }
}

/// A picture the browser sent, base64 PNG.
pub(crate) fn decode(data: &str) -> Option<Picture> {
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let mut decoder = ::png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(::png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let channels = info.color_type.samples();
    let (width, height) = (info.width, info.height);
    if channels < 3 || width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        let row = buf.get(y * info.line_size..)?;
        for x in 0..width as usize {
            let &[r, g, b] = row.get(x * channels..x * channels + 3)? else { return None };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Some(Picture { width, height, rgba })
}

/// The update that turns `shown` into `now` on the viewer: the rectangle around what changed, or the whole picture,
/// after its new size, when the size changed or nothing was shown. None when nothing changed.
pub(crate) fn update(shown: Option<&Picture>, now: &Picture, zlib: &mut flate2::Compress) -> Option<Vec<u8>> {
    let resized = shown.is_none_or(|s| s.width != now.width || s.height != now.height);
    let (x0, y0, x1, y1) = if resized {
        (0, 0, now.width, now.height)
    } else {
        changed(shown?, now)?
    };
    let mut out = vec![0, 0];
    out.extend_from_slice(&(if resized { 2u16 } else { 1u16 }).to_be_bytes());
    let rect = |out: &mut Vec<u8>, x: u32, y: u32, w: u32, h: u32, encoding: i32| {
        for v in [x, y, w, h] {
            out.extend_from_slice(&(v as u16).to_be_bytes());
        }
        out.extend_from_slice(&encoding.to_be_bytes());
    };
    if resized {
        rect(&mut out, 0, 0, now.width, now.height, DESKTOP_SIZE);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    // ZRLE: 64 by 64 tiles, row by row, each raw (subencoding 0) in three bytes a pixel, through one zlib stream.
    let mut plain = Vec::with_capacity(w as usize * h as usize * 3 + 64);
    for ty in (y0..y1).step_by(64) {
        for tx in (x0..x1).step_by(64) {
            plain.push(0);
            for y in ty..(ty + 64).min(y1) {
                for x in tx..(tx + 64).min(x1) {
                    if let [r, g, b, _] = now.at(x, y) {
                        plain.extend_from_slice(&[*b, *g, *r]);
                    }
                }
            }
        }
    }
    let mut packed = Vec::new();
    compress(zlib, &plain, &mut packed);
    rect(&mut out, x0, y0, w, h, ZRLE);
    out.extend_from_slice(&(packed.len() as u32).to_be_bytes());
    out.extend_from_slice(&packed);
    Some(out)
}

/// Packs all of `plain` onto `out` and flushes, so the viewer unpacks it whole.
fn compress(zlib: &mut flate2::Compress, plain: &[u8], out: &mut Vec<u8>) {
    let mut input = plain;
    loop {
        out.reserve(input.len() / 2 + 64 * 1024);
        let before = zlib.total_in();
        if zlib.compress_vec(input, out, flate2::FlushCompress::Sync).is_err() {
            return;
        }
        input = input.get((zlib.total_in() - before) as usize..).unwrap_or_default();
        // A flush that left room to spare is whole.
        if input.is_empty() && out.len() < out.capacity() {
            return;
        }
    }
}

/// The smallest rectangle around the pixels that differ, as left, top, right, bottom; none when none do.
fn changed(a: &Picture, b: &Picture) -> Option<(u32, u32, u32, u32)> {
    let row_bytes = b.width as usize * 4;
    let rows: Vec<u32> = (0..b.height).filter(|y| a.rgba.get(*y as usize * row_bytes..(*y as usize + 1) * row_bytes) != b.rgba.get(*y as usize * row_bytes..(*y as usize + 1) * row_bytes)).collect();
    let (top, bottom) = (*rows.first()?, *rows.last()? + 1);
    let mut left = b.width;
    let mut right = 0;
    for y in top..bottom {
        for x in 0..b.width {
            if a.at(x, y) != b.at(x, y) {
                left = left.min(x);
                right = right.max(x + 1);
            }
        }
    }
    Some((left, top, right, bottom))
}

/// The viewer's mouse and keys as the browser's input: buttons pressed and let go, the wheel, keys with the
/// modifiers held, and pasted text typed in.
#[derive(Default)]
pub(crate) struct Input {
    buttons: u8,
    at: (u16, u16),
    /// The modifiers held, as the browser counts them: Alt 1, Ctrl 2, Meta 4, Shift 8.
    modifiers: i64,
}

impl Input {
    pub(crate) fn events(&mut self, m: Message) -> Vec<(&'static str, Value)> {
        match m {
            Message::Pointer { buttons, x, y } => self.pointer(buttons, x, y),
            Message::Key { down, sym } => self.key(down, sym),
            Message::Paste(text) if !text.is_empty() => vec![("Input.insertText", json!({ "text": text }))],
            Message::Paste(_) => vec![],
        }
    }

    fn pointer(&mut self, buttons: u8, x: u16, y: u16) -> Vec<(&'static str, Value)> {
        let mut out = vec![];
        let (fx, fy) = (f64::from(x), f64::from(y));
        let held = |b: u8| match () {
            _ if b & 1 != 0 => "left",
            _ if b & 4 != 0 => "right",
            _ if b & 2 != 0 => "middle",
            _ => "none",
        };
        if (x, y) != self.at {
            out.push(("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": fx, "y": fy, "button": held(self.buttons & 7), "modifiers": self.modifiers })));
            self.at = (x, y);
        }
        for (bit, name) in [(1u8, "left"), (2, "middle"), (4, "right")] {
            let (was, now) = (self.buttons & bit != 0, buttons & bit != 0);
            if was != now {
                let kind = if now { "mousePressed" } else { "mouseReleased" };
                out.push(("Input.dispatchMouseEvent", json!({ "type": kind, "x": fx, "y": fy, "button": name, "clickCount": 1, "modifiers": self.modifiers })));
            }
        }
        // The wheel is a press that is let go at once: one notch each time its bit is set.
        for (bit, dx, dy) in [(8u8, 0.0, -120.0), (16, 0.0, 120.0), (32, -120.0, 0.0), (64, 120.0, 0.0)] {
            if buttons & bit != 0 && self.buttons & bit == 0 {
                out.push(("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": fx, "y": fy, "deltaX": dx, "deltaY": dy, "modifiers": self.modifiers })));
            }
        }
        self.buttons = buttons;
        out
    }

    fn key(&mut self, down: bool, sym: u32) -> Vec<(&'static str, Value)> {
        let modifier = match sym {
            0xffe9 | 0xffea => 1,
            0xffe3 | 0xffe4 => 2,
            0xffe7 | 0xffe8 | 0xffeb | 0xffec => 4,
            0xffe1 | 0xffe2 => 8,
            _ => 0,
        };
        if modifier != 0 {
            self.modifiers = if down { self.modifiers | modifier } else { self.modifiers & !modifier };
        }
        let Some((key, code, vk, text)) = named(sym) else { return vec![] };
        // With Ctrl, Alt or Meta held a key is a shortcut, and types nothing.
        let types = !text.is_empty() && self.modifiers & 7 == 0;
        let mut params = json!({ "type": if !down { "keyUp" } else if types { "keyDown" } else { "rawKeyDown" }, "key": key, "code": code,
            "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk, "modifiers": self.modifiers });
        if down
            && types
            && let Some(o) = params.as_object_mut()
        {
            o.insert("text".into(), json!(text));
            o.insert("unmodifiedText".into(), json!(text));
        }
        vec![("Input.dispatchKeyEvent", params)]
    }
}

/// A key as the browser names it, from its X keysym: its key, code, Windows key code and the text it types.
fn named(sym: u32) -> Option<(String, String, i64, String)> {
    let special = |key: &str, vk: i64, text: &str| Some((key.to_owned(), key.to_owned(), vk, text.to_owned()));
    match sym {
        0xff08 => special("Backspace", 8, ""),
        0xff09 => special("Tab", 9, ""),
        0xff0d | 0xff8d => special("Enter", 13, "\r"),
        0xff1b => special("Escape", 27, ""),
        0xffff => special("Delete", 46, ""),
        0xff50 => special("Home", 36, ""),
        0xff51 => Some(("ArrowLeft".into(), "ArrowLeft".into(), 37, String::new())),
        0xff52 => Some(("ArrowUp".into(), "ArrowUp".into(), 38, String::new())),
        0xff53 => Some(("ArrowRight".into(), "ArrowRight".into(), 39, String::new())),
        0xff54 => Some(("ArrowDown".into(), "ArrowDown".into(), 40, String::new())),
        0xff55 => special("PageUp", 33, ""),
        0xff56 => special("PageDown", 34, ""),
        0xff57 => special("End", 35, ""),
        0xffe1 | 0xffe2 => Some(("Shift".into(), if sym == 0xffe1 { "ShiftLeft" } else { "ShiftRight" }.into(), 16, String::new())),
        0xffe3 | 0xffe4 => Some(("Control".into(), if sym == 0xffe3 { "ControlLeft" } else { "ControlRight" }.into(), 17, String::new())),
        0xffe9 | 0xffea => Some(("Alt".into(), if sym == 0xffe9 { "AltLeft" } else { "AltRight" }.into(), 18, String::new())),
        0xffe7 | 0xffe8 | 0xffeb | 0xffec => Some(("Meta".into(), "MetaLeft".into(), 91, String::new())),
        0xffbe..=0xffc9 => {
            let n = sym - 0xffbe + 1;
            Some((format!("F{n}"), format!("F{n}"), 111 + i64::from(n), String::new()))
        }
        _ => {
            // Latin-1 keysyms are their characters; others carry theirs plus 0x01000000.
            let c = match sym {
                0x20..=0x7e | 0xa0..=0xff => char::from_u32(sym)?,
                0x0100_0000.. => char::from_u32(sym - 0x0100_0000)?,
                _ => return None,
            };
            let (code, vk) = match c {
                'a'..='z' | 'A'..='Z' => (format!("Key{}", c.to_ascii_uppercase()), c.to_ascii_uppercase() as i64),
                '0'..='9' => (format!("Digit{c}"), c as i64),
                ' ' => ("Space".to_owned(), 32),
                _ => (String::new(), 0),
            };
            Some((c.to_string(), code, vk, c.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_viewers_handshake_and_messages_are_read_however_they_are_cut() {
        let mut v = Viewer::default();
        let mut all = b"RFB 003.008\n\x01\x01".to_vec();
        all.extend_from_slice(&[3, 1, 0, 0, 0, 0, 5, 0, 3, 32]);
        all.extend_from_slice(&[5, 1, 0, 10, 0, 20]);
        all.extend_from_slice(&[4, 1, 0, 0, 0, 0, 0, 0x61]);
        all.extend_from_slice(&[6, 0, 0, 0, 0, 0, 0, 2, b'h', b'i']);
        let mut said = vec![];
        for piece in all.chunks(3) {
            said.extend(v.push(piece).unwrap());
        }
        assert_eq!(
            said,
            vec![
                Said::Chosen,
                Said::Hello,
                Said::Update { incremental: true },
                Said::Input(Message::Pointer { buttons: 1, x: 10, y: 20 }),
                Said::Input(Message::Key { down: true, sym: 0x61 }),
                Said::Input(Message::Paste("hi".into())),
            ]
        );
        assert_eq!(Viewer::default().push(b"RFB 003.003\n\x01\x01"), Err(Refused::Handshake));
    }

    #[test]
    fn a_press_and_its_letting_go_reach_the_browser_at_the_point() {
        let mut i = Input::default();
        let moved = i.events(Message::Pointer { buttons: 0, x: 5, y: 6 });
        assert_eq!(moved.len(), 1);
        let pressed = i.events(Message::Pointer { buttons: 1, x: 5, y: 6 });
        assert_eq!(pressed[0].1["type"], "mousePressed");
        assert_eq!((pressed[0].1["x"].as_f64(), pressed[0].1["button"].as_str()), (Some(5.0), Some("left")));
        let released = i.events(Message::Pointer { buttons: 0, x: 5, y: 6 });
        assert_eq!(released[0].1["type"], "mouseReleased");
        let wheel = i.events(Message::Pointer { buttons: 16, x: 5, y: 6 });
        assert_eq!((wheel[0].1["type"].as_str(), wheel[0].1["deltaY"].as_f64()), (Some("mouseWheel"), Some(120.0)));
    }

    #[test]
    fn a_letter_types_itself_and_with_control_held_is_a_shortcut() {
        let mut i = Input::default();
        let a = i.events(Message::Key { down: true, sym: 0x61 });
        assert_eq!((a[0].1["type"].as_str(), a[0].1["text"].as_str(), a[0].1["code"].as_str()), (Some("keyDown"), Some("a"), Some("KeyA")));
        i.events(Message::Key { down: true, sym: 0xffe3 });
        let ctrl_a = i.events(Message::Key { down: true, sym: 0x61 });
        assert_eq!((ctrl_a[0].1["type"].as_str(), ctrl_a[0].1.get("text"), ctrl_a[0].1["modifiers"].as_i64()), (Some("rawKeyDown"), None, Some(2)));
        i.events(Message::Key { down: false, sym: 0xffe3 });
        let e = i.events(Message::Key { down: true, sym: 0x0100_0000 + 'ş' as u32 });
        assert_eq!(e[0].1["text"], "ş");
        assert_eq!(i.events(Message::Key { down: true, sym: 0xff0d })[0].1["key"], "Enter");
    }

    #[test]
    fn only_what_changed_is_sent_and_the_viewer_draws_it() {
        let blank = Picture { width: 70, height: 3, rgba: vec![255; 70 * 3 * 4] };
        let mut dot = blank.clone();
        let i = (2 * 70 + 66) * 4;
        dot.rgba[i..i + 3].copy_from_slice(&[10, 20, 30]);
        let mut z = flate2::Compress::new(flate2::Compression::fast(), true);
        let first = update(None, &blank, &mut z).unwrap();
        assert_eq!(&first[2..4], &2u16.to_be_bytes(), "the size, then the picture");
        assert_eq!(update(Some(&blank), &blank, &mut z), None);
        let second = update(Some(&blank), &dot, &mut z).unwrap();
        assert_eq!(&second[4..12], &[0, 66, 0, 2, 0, 1, 0, 1], "just the pixel that changed");
        assert_eq!(changed(&blank, &dot), Some((66, 2, 67, 3)));
    }
}
