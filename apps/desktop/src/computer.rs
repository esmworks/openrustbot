//! The bot's computer in the app: a card in the bot's panel with its live screen, and the screen filling the window
//! when the card is pressed. There the person wakes the computer, watches the bot at work, and takes its mouse and
//! keyboard (to sign in, or to pass a check that asks whether a person is there); the bot's steps on the computer wait
//! meanwhile and go on once control is given back. The screen is the computer's RFB stream, drawn by `client::rfb`;
//! the server drops this window's mouse and keys unless it has control. While this window has control the computer
//! sends its pointer's picture apart and leaves it out of the screen, and the picture becomes this Mac's own pointer
//! over the screen, so the pointer moves with the person's mouse instead of a trip to the computer behind it.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use client::{Screen, rfb};
use protocol::{Bot, ComputerPhase, ComputerState};
use rune::tok::type_;
use rune::{Drag, El, Icon, Key, KeyEvent, PointerButton, Tx, WheelEvent, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;
use crate::shell::{self, MONITOR, hex};
use crate::text::t;
use crate::{Host, Incoming};

const SCREEN_W: f32 = protocol::computer::SCREEN_WIDTH as f32;
const SCREEN_H: f32 = protocol::computer::SCREEN_HEIGHT as f32;
/// How long after its screen drops the server is asked how the computer is.
const CHECK_AFTER: std::time::Duration = std::time::Duration::from_secs(1);
/// The least time between two screens opened again on their own.
const REOPEN_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
/// Wheel travel, in points, that makes one notch on the computer.
const NOTCH: f32 = 40.0;

macro_rules! lucide {
    ($name:ident, $id:literal, $body:literal) => {
        static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

lucide!(MOON, "lb-moon-star", r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9"/><path d="M20 3v4"/><path d="M22 5h-4"/>"#);
lucide!(LOADER, "lb-loader-circle", r#"<path d="M21 12a9 9 0 1 1-6.219-8.56"/>"#);
lucide!(MINIMIZE, "lb-minimize-2", r#"<path d="m14 10 7-7"/><path d="M20 10h-6V4"/><path d="m3 21 7-7"/><path d="M4 14h6v6"/>"#);

/// How the screen's connection stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    Live,
    Lost,
}

/// One open screen: the pictures it draws into and the way to its mouse and keyboard. Dropping it closes the screen.
struct Link {
    bot: String,
    id: u64,
    state: LinkState,
    pixels: rune::Pixels,
    input: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    task: Option<tokio::task::JoinHandle<()>>,
    /// Whether the computer was asked to send its pointer apart ([`rfb::encodings`]).
    local_pointer: Cell<bool>,
    /// The pointer's picture as this Mac's pointer, once the computer sent one.
    pointer: Arc<Mutex<Option<rune::Cursor>>>,
    /// The screen is the bot's own browser on the server, not its computer's (see [`Desk::browser`]).
    browser: bool,
    /// What the person asks of the bot's browser they watch (`browser_view`); none for a computer's screen.
    asks: Option<tokio::sync::mpsc::UnboundedSender<protocol::computer::BrowserAsk>>,
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// The bots' computers as this window shows them.
pub struct Desk {
    /// Who this window is to the server: control goes with the screen opened under this name.
    viewer: String,
    /// The bot whose screen fills the window.
    pub full: Option<String>,
    /// What fills the window is the bot's own browser on the server, watched while the bot works in it and taken
    /// when the person asks (`browser_view`).
    pub browser: bool,
    /// The bot's browser as this window watches it.
    pub(crate) watched: crate::browser_view::Watched,
    /// Whether the person showed or hid the chat beside the bot's browser; until they do, a wide window shows it.
    pub(crate) chat_beside: Option<bool>,
    /// Opened from the view while it is drawn, so a card shown starts its screen without waiting for a change.
    link: RefCell<Option<Link>>,
    /// A wake or a change of control is on its way.
    pending: bool,
    /// The bot whose computer this window took control of, so leaving the full screen gives it back.
    took: Option<String>,
    /// Mouse buttons held on the screen (RFB's mask) and wheel travel not yet a notch.
    buttons: u8,
    wheel: (f32, f32),
    /// The screen's drawn size, for the wheel, which says where it is but not how large the screen is.
    pub(crate) drawn: Cell<(f32, f32)>,
    /// Device pixels to a point in the window, for the engine's page drawn at the screen's own resolution.
    pub(crate) device_scale: Cell<f32>,
    /// The bot's page was drawn by the engine in the last view: its mouse and keys go to the engine itself.
    pub(crate) engine_page: Cell<bool>,
    /// The card was drawn in the last view: a window too narrow for the panel keeps no screen open for it.
    pub card_shown: Cell<bool>,
    /// Whether the server can run computers, once asked: every bot has one where it can, and none where it cannot.
    pub available: Cell<Option<bool>>,
    /// When it was last asked. It is asked again after a while: a request that failed leaves no answer, and a
    /// server can gain or lose what runs its computers while the app stays open.
    asked: Cell<Option<std::time::Instant>>,
    /// When a dropped screen was last opened again on its own, so one that keeps dropping is not opened in a loop.
    reopened: Cell<Option<std::time::Instant>>,
}

impl Desk {
    /// The screen opened under `id` is the one shown.
    pub(crate) fn shows(&self, id: u64) -> bool {
        self.link.borrow().as_ref().is_some_and(|l| l.id == id)
    }

    /// The bot's browser opened or left starts with nothing known of it.
    fn watched_reset(&mut self) {
        self.watched = crate::browser_view::Watched::default();
    }
}

impl Default for Desk {
    fn default() -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        Desk {
            viewer: format!("desk-{}-{nanos:x}", std::process::id()),
            full: None,
            browser: false,
            watched: crate::browser_view::Watched::default(),
            chat_beside: None,
            link: RefCell::new(None),
            pending: false,
            took: None,
            buttons: 0,
            wheel: (0.0, 0.0),
            drawn: Cell::new((SCREEN_W, SCREEN_H)),
            device_scale: Cell::new(2.0),
            engine_page: Cell::new(false),
            card_shown: Cell::new(false),
            available: Cell::new(None),
            asked: Cell::new(None),
            reopened: Cell::new(None),
        }
    }
}

/// The computer's state, asleep when the server has said nothing of it yet.
fn state_of(s: &Host, bot: &str) -> ComputerState {
    s.store.computer(bot).cloned().unwrap_or(ComputerState {
        bot: bot.to_owned(),
        status: ComputerPhase::Off,
        desktop: true,
        controller: None,
        busy: false,
        waiting: false,
        preparing: false,
        error: None,
    })
}

fn screen_on(c: &ComputerState) -> bool {
    c.status == ComputerPhase::Running && c.desktop
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Asleep,
    Starting,
    Mine,
    Busy,
    Idle,
}

fn phase(c: &ComputerState, me: &str) -> Phase {
    match c.status {
        ComputerPhase::Running if c.controller.as_deref() == Some(me) => Phase::Mine,
        ComputerPhase::Running if c.busy => Phase::Busy,
        ComputerPhase::Running => Phase::Idle,
        ComputerPhase::Starting => Phase::Starting,
        _ => Phase::Asleep,
    }
}

fn phase_words(c: &ComputerState, ph: Phase) -> &'static str {
    match ph {
        Phase::Asleep => t!("computer_asleep"),
        Phase::Starting if c.preparing => t!("computer_preparing"),
        Phase::Starting => t!("computer_starting"),
        Phase::Mine => t!("computer_user"),
        Phase::Busy => t!("computer_busy"),
        Phase::Idle => t!("computer_running"),
    }
}

pub(crate) fn dot(p: &Pal, ph: Phase) -> El {
    let color = match ph {
        Phase::Asleep => p.muted.alpha(0.5),
        Phase::Starting => p.muted,
        Phase::Idle => hex("#10b981"),
        Phase::Busy => p.accent,
        Phase::Mine => hex("#f59e0b"),
    };
    el().key("dot").w(8.0).h(8.0).radius(4.0).fill(color)
}

impl Host {
    /// Opens the bot's screen unless it is open, once its computer is on. Called while drawing, so the card shows its
    /// screen without waiting for a change.
    fn watch_screen(&self, bot: &str) {
        let browser = self.desk.browser && self.desk.full.as_deref() == Some(bot);
        if !browser && !screen_on(&state_of(self, bot)) {
            return;
        }
        let mut slot = self.desk.link.borrow_mut();
        if let Some(link) = slot.as_ref().filter(|l| l.bot == bot && l.browser == browser) {
            if !browser {
                self.ask_pointer(link);
            }
            return;
        }
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let pixels = rune::Pixels::new();
        let (input, rx) = tokio::sync::mpsc::unbounded_channel();
        let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
        let (api, inbox, bot_id, viewer, drawn) = (self.api.clone(), self.inbox.clone(), bot.to_owned(), self.desk.viewer.clone(), pixels.clone());
        let pointer = Arc::new(Mutex::new(None));
        let (shown, redraw) = (pointer.clone(), waker.clone());
        let told = inbox.clone();
        let (said_to, said_waker) = (inbox.clone(), waker.clone());
        let said = move |says: protocol::computer::BrowserSays| {
            said_to.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Panel(Loaded::BrowserSaid(id, says)));
            said_waker();
        };
        let tell = move |state: LinkState| {
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Panel(Loaded::ScreenLink(id, state)));
            waker();
        };
        let moved = move || told.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Panel(Loaded::BrowserOnComputer(id)));
        let task = rt.spawn(async move {
            let live = tell.clone();
            let on = move |screen: Screen<'_>| match screen {
                Screen::Live => live(LinkState::Live),
                Screen::Frame(frame) => drawn.set(frame.width, frame.height, frame.rgba.clone()),
                Screen::Pointer(shape) => {
                    *shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(pointer_cursor(&shape));
                    redraw();
                }
                Screen::Browser(says) => said(says),
                Screen::Jpeg(jpeg) => match image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg) {
                    Ok(picture) => {
                        let picture = picture.into_rgba8();
                        drawn.set(picture.width(), picture.height(), picture.into_raw());
                    }
                    Err(e) => eprintln!("a picture of the bot's browser could not be read: {e}"),
                },
            };
            let done = if browser { api.view_browser(&bot_id, rx, asked, on).await } else { api.watch_screen(&bot_id, &viewer, rx, on).await };
            if let Err(e) = done {
                // Refused before it showed: on this Mac's server the bot browses in its computer's Chrome now, after a
                // site turned its headless browser away, and is seen there.
                if e.is::<client::BrowserOnComputer>() {
                    moved();
                }
                eprintln!("the computer's screen closed: {e:#}");
            }
            tell(LinkState::Lost);
        });
        *slot = Some(Link {
            bot: bot.to_owned(),
            id,
            state: LinkState::Connecting,
            pixels,
            input,
            task: Some(task),
            local_pointer: Cell::new(false),
            pointer,
            browser,
            asks: browser.then_some(asks),
        });
    }

    /// Asks the computer for its pointer apart while this window has control of it and shows it full, and back in
    /// the screen otherwise: a window that only watches sees the bot's pointer move in the screen.
    fn ask_pointer(&self, link: &Link) {
        let want = link.state == LinkState::Live
            && self.desk.full.as_deref() == Some(link.bot.as_str())
            && state_of(self, &link.bot).controller.as_deref() == Some(self.desk.viewer.as_str());
        if link.local_pointer.get() == want {
            return;
        }
        let _ = link.input.send(rfb::encodings(want));
        link.local_pointer.set(want);
        if !want {
            *link.pointer.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
    }

    /// Closes a screen no longer shown, or one whose computer went to sleep, so waking it opens a new one.
    pub(crate) fn desk_sync(&mut self) {
        let wanted = self.desk_wanted();
        let drop_it = self.desk.link.borrow().as_ref().is_some_and(|l| {
            Some(l.bot.as_str()) != wanted.as_deref()
                || l.browser != self.desk.browser
                || (!l.browser && l.state == LinkState::Lost && !screen_on(&state_of(self, &l.bot)))
        });
        if drop_it {
            *self.desk.link.borrow_mut() = None;
        }
        if let Some(bot) = wanted {
            self.watch_screen(&bot);
        }
    }

    /// The bot whose screen this window shows: the one filling it, or the one in the panel.
    fn desk_wanted(&self) -> Option<String> {
        if let Some(bot) = &self.desk.full {
            return Some(bot.clone());
        }
        let bot = self.open_bot_id()?;
        (self.desk.card_shown.get()
            && self.panel_open && self.screen == crate::panels::Screen::Chat && self.store.bots().iter().any(|b| b.id == bot && b.computer == Some(true)))
            .then(|| bot.to_owned())
    }

    /// The server said the bot browses on its computer's desktop: its computer's screen opens in place of the browser.
    pub(crate) fn browser_on_computer(&mut self, id: u64) {
        let bot = self.desk.link.borrow().as_ref().filter(|l| l.id == id && l.browser).map(|l| l.bot.clone());
        if let Some(bot) = bot {
            self.open_computer(&bot);
        }
    }

    pub(crate) fn screen_link(&mut self, id: u64, state: LinkState) {
        let mut check = None;
        if let Some(link) = self.desk.link.borrow_mut().as_mut().filter(|l| l.id == id) {
            if state == LinkState::Lost && link.browser {
                // The browser was let go (held too long, or the server stopped): there is no computer to ask after.
                link.state = LinkState::Lost;
            } else if state == LinkState::Lost {
                // A screen also drops when its computer goes to sleep, and the word of that on the live feed can come
                // late or not at all, so the server is asked how the computer is before the drop is shown. One that
                // was live shows as connecting meanwhile: it is opened again if the computer still runs.
                let was_live = link.state == LinkState::Live;
                link.state = if was_live { LinkState::Connecting } else { LinkState::Lost };
                check = Some((link.bot.clone(), was_live));
            } else {
                link.state = state;
            }
        }
        if state == LinkState::Lost {
            self.desk.buttons = 0;
        }
        if let Some((bot, was_live)) = check {
            let api = self.api.clone();
            self.job(async move {
                // A moment for the server to finish what closed the screen, such as stopping the computer.
                tokio::time::sleep(CHECK_AFTER).await;
                Ok(Loaded::ScreenChecked(id, api.computer(&bot).await.ok(), was_live))
            });
        }
    }

    /// What the server said of the computer after its screen dropped: one asleep shows asleep, one still on is opened
    /// again if its screen had been live (not twice in `REOPEN_EVERY`), and otherwise the drop is shown with a way to
    /// try again.
    pub(crate) fn screen_checked(&mut self, id: u64, state: Option<ComputerState>, was_live: bool) {
        let Some(bot) = self.desk.link.borrow().as_ref().filter(|l| l.id == id).map(|l| l.bot.clone()) else { return };
        if let Some(state) = state {
            self.store.set_computer(state);
        }
        let on = screen_on(&state_of(self, &bot));
        let again = was_live && self.desk.reopened.get().is_none_or(|at| at.elapsed() >= REOPEN_EVERY);
        if on && again {
            self.desk.reopened.set(Some(std::time::Instant::now()));
        }
        if !on || again {
            *self.desk.link.borrow_mut() = None;
        } else if let Some(link) = self.desk.link.borrow_mut().as_mut() {
            link.state = LinkState::Lost;
        }
        self.desk_sync();
    }

    pub(crate) fn computer_loaded(&mut self, state: ComputerState) {
        self.desk.pending = false;
        self.store.set_computer(state);
        self.desk_sync();
    }

    pub(crate) fn open_computer(&mut self, bot: &str) {
        self.desk.full = Some(bot.to_owned());
        self.desk.browser = false;
        self.desk_sync();
    }

    /// Opens the bot's own browser on the server filling the window, its mouse and keyboard this window's.
    fn open_browser(&mut self, bot: &str) {
        self.desk.watched_reset();
        self.desk.watched.replied_after = self.chat.as_deref().and_then(|chat| self.store.messages(chat).last()).map(|m| m.id.clone());
        self.desk.full = Some(bot.to_owned());
        self.desk.browser = true;
        self.desk_sync();
    }

    /// Leaves the full screen, giving back the control this window took.
    pub(crate) fn close_computer(&mut self) {
        if let Some(bot) = self.desk.took.take() {
            self.control(&bot, false);
        }
        self.desk.full = None;
        self.desk.browser = false;
        self.desk.watched_reset();
        self.desk.buttons = 0;
        self.desk_sync();
    }

    fn wake_computer(&mut self, bot: &str) {
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.desk.pending = true;
        self.job(async move {
            Ok(match api.wake_computer(&bot).await {
                Ok(state) => Loaded::Computer(state),
                Err(e) => Loaded::ComputerFailed(t!("computer_wake_failed", error = format!("{e:#}"))),
            })
        });
    }

    fn control(&mut self, bot: &str, on: bool) {
        let (api, bot_id, viewer) = (self.api.clone(), bot.to_owned(), self.desk.viewer.clone());
        self.desk.pending = true;
        self.desk.took = on.then(|| bot.to_owned());
        self.job(async move {
            Ok(match api.computer_control(&bot_id, &viewer, on).await {
                Ok(state) => Loaded::Computer(state),
                Err(e) => Loaded::ComputerFailed(t!("computer_control_failed", error = format!("{e:#}"))),
            })
        });
    }

    pub(crate) fn computer_failed(&mut self, words: String) {
        self.desk.pending = false;
        self.desk.took = None;
        self.said = Some(words);
    }

    /// Tries the screen again after its connection dropped.
    fn reconnect_screen(&mut self) {
        *self.desk.link.borrow_mut() = None;
        self.desk_sync();
    }

    fn in_control(&self) -> bool {
        if self.desk.full.is_some() && self.desk.browser {
            return self.desk.watched.held();
        }
        self.desk.full.as_deref().is_some_and(|bot| state_of(self, bot).controller.as_deref() == Some(self.desk.viewer.as_str()))
    }

    /// Asks the bot's browser this window watches for `ask`.
    pub(crate) fn browser_ask(&self, ask: protocol::computer::BrowserAsk) {
        if let Some(asks) = self.desk.link.borrow().as_ref().and_then(|l| l.asks.as_ref()) {
            let _ = asks.send(ask);
        }
    }

    fn send_input(&self, bytes: Vec<u8>) {
        if let Some(link) = self.desk.link.borrow().as_ref().filter(|l| l.state == LinkState::Live) {
            let _ = link.input.send(bytes);
        }
    }
}

// ---- The card in the bot's panel ---------------------------------------------------------------------------------

/// How long the server's answer on whether it can run computers is kept before it is asked again.
const ASK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// The width of the small screen at the end of the card; its height keeps the computer's shape.
const THUMB_W: f32 = 84.0;

/// The bot's computer in its panel, for a bot that has one: a row with what the computer is doing and a small picture
/// of its screen, kept to one line so the panel's other sections stay in sight. A press opens the screen full.
pub fn card(s: &Host, p: &Pal, bot: &Bot) -> Option<El> {
    if bot.computer != Some(true) {
        return browser_card(p, bot);
    }
    if s.desk.asked.get().is_none_or(|at| at.elapsed() >= ASK_AGAIN_AFTER) {
        s.desk.asked.set(Some(std::time::Instant::now()));
        s.load_computer_status(String::new());
    }
    if s.desk.available.get() == Some(false) {
        return browser_card(p, bot);
    }
    if s.desk.available.get() != Some(true) {
        return None;
    }
    s.desk.card_shown.set(true);
    s.watch_screen(&bot.id);
    let c = state_of(s, &bot.id);
    let ph = phase(&c, &s.desk.viewer);
    let thumb_h = THUMB_W * SCREEN_H / SCREEN_W;
    let link = s.desk.link.borrow();
    let shown = link.as_ref().filter(|l| l.bot == bot.id && screen_on(&c));
    let lost = shown.is_some_and(|l| l.state == LinkState::Lost);
    let words = match c.status {
        ComputerPhase::Running if lost => t!("computer_lost"),
        ComputerPhase::Running if !c.desktop => t!("computer_no_screen"),
        _ => phase_words(&c, ph),
    };
    let thumb = el()
        .key("computer-thumb")
        .w(THUMB_W)
        .h(thumb_h)
        .radius(8.0)
        .clip_rounded(8.0)
        .border(1.0, p.border_muted)
        .fill(rune::Color::BLACK.alpha(0.08))
        .center();
    let thumb = match shown {
        Some(l) if l.state == LinkState::Live && s.desk.full.as_deref() != Some(bot.id.as_str()) => {
            thumb.child(el().key("screen").w(THUMB_W).h(thumb_h).pixels(&l.pixels))
        }
        // Asleep, the bot's own face dozes on the dark screen.
        _ if c.status == ComputerPhase::Off => thumb
            .child(el().key("asleep-face").opacity(0.55).child(shell::avatar(bot, 30.0)))
            .child(
                text("z")
                    .font(rune::TextStyle::new(11.0, 700.0))
                    .color(p.muted)
                    .pin(None, Some(5.0), Some(9.0), None),
            ),
        _ if c.status == ComputerPhase::Starting => thumb.child(icon(&LOADER, 18.0).color(p.muted)),
        _ => thumb.child(icon(&MONITOR, 18.0).color(p.muted)),
    };
    let open = bot.id.clone();
    Some(
        col()
            .key("computer")
            .w_full()
            .gap(10.0)
            .child(
                row()
                    .key("computer-head")
                    .w_full()
                    .h(32.0)
                    .center_y()
                    .child(text(t!("botpage_computer")).font(rune::TextStyle::new(14.0, 600.0)).color(p.text)),
            )
            .child(
                row()
                    .key("computer-card")
                    .role("button")
                    .label(t!("computer_open"))
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .center_y()
                    .radius(16.0)
                    .fill(shell::soft(p))
                    .hover(p.layer2)
                    .child(
                        col()
                            .key("computer-words")
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(t!("computer_title")).font(rune::TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                            .child(
                                row()
                                    .key("computer-phase")
                                    .gap(6.0)
                                    .center_y()
                                    .child(dot(p, ph))
                                    .child(text(words).font(rune::TextStyle::new(13.0, 400.0)).color(p.muted).truncate()),
                            ),
                    )
                    .child(thumb)
                    .on_press(move |s: &mut Host| s.open_computer(&open)),
            )
            .children((s.open == crate::servers::Open::Here).then(|| browser_row(p, bot))
            ),
    )
}

fn browses(s: &Host, bot: &str) -> bool {
    s.store.bots().iter().any(|b| b.id == bot)
}

/// Where the server runs no computers, the bot browses in a browser of its own on the server that nobody sees: the
/// card opens it filling the window, where the person sees it and uses it, as when a page asks for a person.
fn browser_card(p: &Pal, bot: &Bot) -> Option<El> {
    Some(
        col()
            .key("computer")
            .w_full()
            .gap(10.0)
            .child(row().key("computer-head").w_full().h(32.0).center_y().child(text(t!("browser_title")).font(rune::TextStyle::new(14.0, 600.0)).color(p.text)))
            .child(browser_row(p, bot)),
    )
}

/// The row that opens the bot's browser on the server filling the window.
fn browser_row(p: &Pal, bot: &Bot) -> El {
    let open = bot.id.clone();
    row()
        .key("browser-card")
        .role("button")
        .label(t!("browser_open"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .radius(16.0)
        .fill(shell::soft(p))
        .hover(p.layer2)
        .child(
            col()
                .key("browser-words")
                .grow(1.0)
                .min_w(0.0)
                .child(text(t!("browser_open")).font(rune::TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                .child(text(t!("browser_hint")).font(rune::TextStyle::new(13.0, 400.0)).color(p.muted).wrap()),
        )
        .child(icon(&MONITOR, 18.0).color(p.muted))
        .on_press(move |s: &mut Host| s.open_browser(&open))
}

// ---- The full screen -----------------------------------------------------------------------------------------------

/// The bot's computer filling the window, while it is open.
pub fn full_screen(s: &Host, p: &Pal, window: (f32, f32)) -> Option<El> {
    let bot_id = s.desk.full.clone()?;
    s.watch_screen(&bot_id);
    let c = state_of(s, &bot_id);
    let ph = phase(&c, &s.desk.viewer);
    let mine = ph == Phase::Mine;
    let light = Pal { text: rune::Color::WHITE, muted: rune::Color::WHITE.alpha(0.7), ..*p };
    let collapse = row()
        .key("collapse")
        .role("button")
        .label(t!("computer_collapse"))
        .pin(None, Some(16.0), Some(16.0), None)
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .radius(16.0)
        .center_y()
        .fill(rune::Color::WHITE.alpha(0.1))
        .hover(rune::Color::WHITE.alpha(0.2))
        .child(icon(&MINIMIZE, 16.0).color(rune::Color::WHITE))
        .child(text(t!("computer_collapse")).font(type_::LABEL).color(rune::Color::WHITE))
        .on_press(|s: &mut Host| s.close_computer());
    let body = if s.desk.browser {
        crate::browser_view::stage(s, &light, &bot_id, window)
    } else if screen_on(&c) {
        screen_stage(s, &light, &bot_id, &c, mine, window)
    } else {
        let (glyph, hint) = match c.status {
            ComputerPhase::Starting if c.preparing => (&LOADER, t!("computer_preparing_hint")),
            ComputerPhase::Starting => (&LOADER, t!("computer_starting_hint")),
            ComputerPhase::Running => (&MONITOR, t!("computer_no_screen")),
            _ => (&MOON, t!("computer_asleep_hint")),
        };
        let wake = bot_id.clone();
        col()
            .key("asleep")
            .max_w(384.0)
            .items_center()
            .gap(16.0)
            .child(icon(glyph, 32.0).color(light.muted))
            .child(text(hint).font(rune::TextStyle::new(14.0, 400.0)).color(light.muted).wrap().align(rune::Align::Center))
            .children(c.error.as_ref().filter(|_| c.status == ComputerPhase::Off).map(|why| {
                text(t!("computer_failed", error = why)).font(type_::LABEL).color(p.danger).wrap().align(rune::Align::Center)
            }))
            .children((c.status == ComputerPhase::Off).then(|| {
                button(p, "wake", t!("computer_wake"), Variant::Submit, None, !s.desk.pending).on_press(move |s: &mut Host| s.wake_computer(&wake))
            }))
            // A computer with no desktop leaves the bot's browser on the server, where the person can still see it.
            .children((c.status == ComputerPhase::Running && !c.desktop && browses(s, &bot_id)).then(|| {
                let open = bot_id.clone();
                button(p, "open-browser", t!("browser_open"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.open_browser(&open))
            }))
    };
    Some(
        el().key("computer-full")
            .w_full()
            .h_full()
            .fill(hex("#0a0a0a"))
            .center()
            .child(body)
            .child(collapse),
    )
}

/// The longest paste typed out key by key, for text the computer's clipboard cannot carry.
const TYPED_MAX: usize = 5000;

/// A paste while the computer fills the window (rune hears pastes on the root only): with control, ⌘V puts this Mac's
/// clipboard on the computer's and pastes it there. RFB's clipboard is Latin-1, so text with other letters (ş, ğ, ı)
/// is typed instead, each character as its own key.
pub fn paste(s: &mut Host, words: &str, tx: &mut Tx) {
    if !s.in_control() || (s.desk.browser && s.desk.watched.typing) {
        return;
    }
    if words.chars().all(|c| (c as u32) < 256) {
        s.send_input(rfb::clipboard(words));
        // The bot's browser types what it is given where the cursor is; a computer pastes it on ⌘V.
        if !s.desk.browser {
            for bytes in press(&[CONTROL], keysym('v')) {
                s.send_input(bytes);
            }
        }
    } else {
        for c in words.chars().take(TYPED_MAX) {
            let key = match c {
                '\n' => 0xff0d,
                '\t' => 0xff09,
                c if c.is_control() => continue,
                c => keysym(c),
            };
            for bytes in press(&[], key) {
                s.send_input(bytes);
            }
        }
    }
    tx.live_only();
}

/// The screen drawn as large as the window allows, with the mouse and keyboard on it when `mine`.
pub(crate) fn screen_el(s: &Host, p: &Pal, bot: &str, mine: bool, ring: rune::Color, window: (f32, f32)) -> El {
    screen_in(s, p, bot, mine, ring, (window.0 - 48.0, window.1 - 140.0))
}

/// The screen drawn as large as `room` allows.
pub(crate) fn screen_in(s: &Host, p: &Pal, bot: &str, mine: bool, ring: rune::Color, room: (f32, f32)) -> El {
    let scale = (room.0 / SCREEN_W).min(room.1 / SCREEN_H).max(0.1);
    let (w, h) = (SCREEN_W * scale, SCREEN_H * scale);
    s.desk.drawn.set((w, h));
    let link = s.desk.link.borrow();
    let link = link.as_ref().filter(|l| l.bot == bot);
    let mut screen = el().key("screen").w(w).h(h).radius(8.0).clip_rounded(8.0).border(if mine { 2.0 } else { 1.0 }, ring).fill(rune::Color::BLACK);
    match link.map(|l| (l.state, l)) {
        Some((LinkState::Live, link)) => {
            screen = screen.child(el().key("pixels").w_full().h_full().pixels(&link.pixels));
            if mine {
                // The arrow until the computer's picture comes; the computer leaves the pointer out of the screen.
                let pointer = link.pointer.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unwrap_or_default();
                screen = with_input(screen).cursor(pointer);
            }
        }
        Some((LinkState::Lost, _)) => {
            screen = screen.center().child(
                col()
                    .key("lost")
                    .items_center()
                    .gap(12.0)
                    .child(text(t!("computer_lost")).font(type_::LABEL).color(p.muted))
                    .child(button(p, "reconnect", t!("computer_reconnect"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.reconnect_screen())),
            );
        }
        _ => {
            screen = screen.center().child(
                col().key("connecting").items_center().gap(12.0).child(icon(&LOADER, 24.0).color(p.muted)).child(text(t!("computer_connecting")).font(type_::LABEL).color(p.muted)),
            );
        }
    }
    screen
}

fn screen_stage(s: &Host, p: &Pal, bot: &str, c: &ComputerState, mine: bool, window: (f32, f32)) -> El {
    let ring = if mine { hex("#f59e0b") } else if c.busy { p.accent.alpha(0.6) } else { rune::Color::WHITE.alpha(0.08) };
    let screen = screen_el(s, p, bot, mine, ring, window);
    let link = s.desk.link.borrow();
    let link = link.as_ref().filter(|l| l.bot == bot);
    let (take, give) = (bot.to_owned(), bot.to_owned());
    let mut bar = row().key("control").h(40.0).gap(12.0).center_y();
    if mine {
        bar = bar
            .child(row().key("in-control").gap(6.0).center_y().child(dot(p, Phase::Mine)).child(text(t!("computer_in_control")).font(type_::LABEL).color(p.text)))
            .child(button(p, "release", t!("computer_release"), Variant::Neutral, None, !s.desk.pending).on_press(move |s: &mut Host| s.control(&give, false)));
        if c.waiting {
            bar = bar.child(text(t!("computer_waiting")).font(type_::LABEL).color(p.muted));
        }
    } else {
        let live = link.is_some_and(|l| l.state == LinkState::Live);
        bar = bar.child(button(p, "take", t!("computer_take"), Variant::Submit, None, live && !s.desk.pending).on_press(move |s: &mut Host| s.control(&take, true)));
        if c.busy {
            bar = bar.child(row().key("busy").gap(6.0).center_y().child(dot(p, Phase::Busy)).child(text(t!("computer_busy")).font(type_::LABEL).color(p.muted)));
        }
    }
    col().key("stage").items_center().gap(16.0).child(screen).child(bar)
}

// ---- Mouse and keyboard -----------------------------------------------------------------------------------------------

/// The most pointer pictures made into this Mac's pointers: each is kept for the app's life, as rune's pointer
/// pictures are, and a computer has a handful (arrow, text, hand, resizes, wait). Past this the arrow stands in.
const MOST_POINTERS: usize = 32;

/// The computer's pointer picture as this Mac's pointer, one computer pixel to one point, as the browser's VNC
/// viewer shows it. Each picture is made once and kept.
fn pointer_cursor(shape: &rfb::PointerShape) -> rune::Cursor {
    static MADE: Mutex<Vec<(rfb::PointerShape, rune::CursorImage)>> = Mutex::new(Vec::new());
    if shape.width == 0 || shape.height == 0 || shape.rgba.chunks_exact(4).all(|px| px.get(3) == Some(&0)) {
        return rune::Cursor::Hidden;
    }
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, image)) = made.iter().find(|(s, _)| s == shape) {
        return rune::Cursor::Image(*image);
    }
    if made.len() >= MOST_POINTERS {
        return rune::Cursor::Default;
    }
    let Some(png) = doubled_png(shape) else { return rune::Cursor::Default };
    let image = rune::CursorImage::png(Box::leak(png.into_boxed_slice()), [shape.hot.0 as f32, shape.hot.1 as f32]);
    made.push((shape.clone(), image));
    rune::Cursor::Image(image)
}

/// The picture with each pixel doubled, as a PNG: rune draws a pointer's PNG at 2x.
fn doubled_png(shape: &rfb::PointerShape) -> Option<Vec<u8>> {
    let (w, h) = (shape.width as usize, shape.height as usize);
    let mut rgba = Vec::with_capacity(w * h * 16);
    for row in shape.rgba.chunks_exact(w * 4) {
        let wide: Vec<u8> = row.chunks_exact(4).flat_map(|px| [px, px]).flatten().copied().collect();
        rgba.extend_from_slice(&wide);
        rgba.extend_from_slice(&wide);
    }
    let mut out = vec![];
    let mut encoder = png::Encoder::new(&mut out, shape.width * 2, shape.height * 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(out)
}

/// Where a point of the drawn screen is on the computer's.
fn to_screen(x: f32, y: f32, w: f32, h: f32) -> (u16, u16) {
    let fx = (x / w.max(1.0) * SCREEN_W).clamp(0.0, SCREEN_W - 1.0);
    let fy = (y / h.max(1.0) * SCREEN_H).clamp(0.0, SCREEN_H - 1.0);
    (fx as u16, fy as u16)
}

fn button_bit(b: PointerButton) -> u8 {
    match b {
        PointerButton::Primary => 1,
        PointerButton::Middle => 2,
        PointerButton::Secondary => 4,
        _ => 0,
    }
}

fn with_input(screen: El) -> El {
    screen
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_pointer_move_local(|s: &mut Host, at, tx| {
            let (x, y) = to_screen(at.x, at.y, at.w, at.h);
            s.send_input(rfb::pointer(s.desk.buttons, x, y));
            tx.live_only();
        })
        .on_drag(|s: &mut Host, d: &mut Drag, tx: &mut Tx| {
            let bit = button_bit(tx.button());
            match d.phase {
                rune::Phase::Down => s.desk.buttons |= bit,
                rune::Phase::Up => s.desk.buttons &= !bit,
                rune::Phase::Move => {}
            }
            let (x, y) = to_screen(d.x, d.y, d.w, d.h);
            s.send_input(rfb::pointer(s.desk.buttons, x, y));
            tx.live_only();
        })
        .on_wheel(|s: &mut Host, e: WheelEvent, tx: &mut Tx| {
            let (w, h) = s.desk.drawn.get();
            let (x, y) = to_screen(e.x, e.y, w, h);
            s.desk.wheel.0 += e.dx;
            s.desk.wheel.1 += e.dy;
            // Content moving down is the wheel turned up (bit 3); right is the wheel turned left (bit 5).
            let mut notches = vec![];
            while s.desk.wheel.1.abs() >= NOTCH {
                let up = s.desk.wheel.1 > 0.0;
                notches.push(if up { 8 } else { 16 });
                s.desk.wheel.1 -= NOTCH.copysign(s.desk.wheel.1);
            }
            while s.desk.wheel.0.abs() >= NOTCH {
                let left = s.desk.wheel.0 > 0.0;
                notches.push(if left { 32 } else { 64 });
                s.desk.wheel.0 -= NOTCH.copysign(s.desk.wheel.0);
            }
            for bit in notches {
                s.send_input(rfb::pointer(s.desk.buttons | bit, x, y));
                s.send_input(rfb::pointer(s.desk.buttons, x, y));
            }
            tx.live_only();
            true
        })
}

const SHIFT: u32 = 0xffe1;
const CONTROL: u32 = 0xffe3;
const ALT: u32 = 0xffe9;

/// A character's X keysym: Latin-1 as itself, the rest as Unicode keysyms.
fn keysym(c: char) -> u32 {
    let n = c as u32;
    if (0x20..=0x7e).contains(&n) || (0xa0..=0xff).contains(&n) { n } else { 0x0100_0000 | n }
}

/// The key pressed and let go with these modifiers held around it.
fn press(mods: &[u32], key: u32) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = mods.iter().map(|m| rfb::key(true, *m)).collect();
    out.push(rfb::key(true, key));
    out.push(rfb::key(false, key));
    out.extend(mods.iter().rev().map(|m| rfb::key(false, *m)));
    out
}

/// What a key pressed in the app is on the computer's keyboard. ⌘ is Control there, as Linux shortcuts have it.
fn keystrokes(ev: &KeyEvent) -> Vec<Vec<u8>> {
    let mut mods = vec![];
    if ev.mods.shift {
        mods.push(SHIFT);
    }
    if ev.mods.cmd || ev.mods.ctrl {
        mods.push(CONTROL);
    }
    if ev.mods.alt {
        mods.push(ALT);
    }
    let named = match &ev.key {
        Key::Enter => 0xff0d,
        Key::Backspace => 0xff08,
        Key::Delete => 0xffff,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::Insert => 0xff63,
        Key::Escape => 0xff1b,
        Key::Tab => 0xff09,
        Key::PrintScreen => 0xff61,
        Key::Pause => 0xff13,
        Key::ContextMenu => 0xff67,
        Key::Function(n) if (1..=24).contains(n) => 0xffbe + (*n as u32 - 1),
        Key::Command(c) => {
            let ctrl = if mods.contains(&CONTROL) { mods.clone() } else { [mods.clone(), vec![CONTROL]].concat() };
            return press(&ctrl, keysym(c.to_ascii_lowercase()));
        }
        // Typed text carries its own case and the characters Option made; only Control changes what it means.
        Key::Text(words) => {
            let held: Vec<u32> = mods.iter().copied().filter(|m| *m == CONTROL).collect();
            return words.chars().flat_map(|c| press(&held, keysym(c))).collect();
        }
        _ => return vec![],
    };
    press(&mods, named)
}

/// Keys while the computer fills the window: with control they go to the computer, ⌘V excepted, which pastes this
/// Mac's clipboard there (`on_paste`); without it Escape leaves the full screen.
pub fn on_key(s: &mut Host, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.desk.full.is_none() || (s.desk.browser && (s.desk.watched.typing || s.desk.engine_page.get())) {
        return false;
    }
    if s.in_control() {
        if ev.is_command('v') {
            return false;
        }
        for bytes in keystrokes(ev) {
            s.send_input(bytes);
        }
        tx.live_only();
        return true;
    }
    if ev.key == Key::Escape {
        s.close_computer();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[Vec<u8>]) -> Vec<(bool, u32)> {
        bytes.iter().map(|b| (b[1] == 1, u32::from_be_bytes([b[4], b[5], b[6], b[7]]))).collect()
    }

    #[test]
    fn keys_reach_the_computer_with_command_as_control() {
        let ev = KeyEvent { key: Key::Command('c'), mods: rune::Mods { cmd: true, ..Default::default() } };
        assert_eq!(keys(&keystrokes(&ev)), [(true, CONTROL), (true, 'c' as u32), (false, 'c' as u32), (false, CONTROL)]);
        let ev = KeyEvent { key: Key::Text("Ağ".into()), mods: rune::Mods { shift: true, ..Default::default() } };
        assert_eq!(keys(&keystrokes(&ev)), [(true, 'A' as u32), (false, 'A' as u32), (true, 0x0100_011f), (false, 0x0100_011f)]);
        let ev = KeyEvent { key: Key::Enter, mods: Default::default() };
        assert_eq!(keys(&keystrokes(&ev)), [(true, 0xff0d), (false, 0xff0d)]);
    }

    #[test]
    fn the_computers_pointer_becomes_this_macs_and_is_made_once() {
        let shape = rfb::PointerShape { width: 2, height: 1, hot: (1, 0), rgba: vec![255, 0, 0, 255, 0, 0, 0, 0] };
        let rune::Cursor::Image(first) = pointer_cursor(&shape) else { panic!("a picture") };
        let rune::Cursor::Image(again) = pointer_cursor(&shape.clone()) else { panic!("a picture") };
        assert!(first == again);
        let png = doubled_png(&shape).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&png[..])).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (4, 2), "each pixel doubled");
        assert_eq!(&buf[4..8], &[255, 0, 0, 255]);
        assert_eq!(buf[8 + 3], 0);
        assert_eq!(pointer_cursor(&rfb::PointerShape::default()), rune::Cursor::Hidden);
        let clear = rfb::PointerShape { width: 1, height: 1, hot: (0, 0), rgba: vec![9, 9, 9, 0] };
        assert_eq!(pointer_cursor(&clear), rune::Cursor::Hidden, "a pointer with nothing shown is hidden");
    }

    #[test]
    fn a_point_of_the_drawn_screen_lands_on_the_computers() {
        assert_eq!(to_screen(0.0, 0.0, 640.0, 400.0), (0, 0));
        assert_eq!(to_screen(320.0, 200.0, 640.0, 400.0), (640, 400));
        assert_eq!(to_screen(9999.0, -5.0, 640.0, 400.0), (1279, 0));
    }
}
