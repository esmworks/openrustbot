//! Asking a bot about something on the screen without leaving the app it is in: a shortcut (or the menu bar icon's
//! row) covers the display under the pointer with a layer to pick on (`screen_pick`), and a small panel then opens
//! beside what was picked to ask a bot about it. The question goes with a picture of what was picked and the words it
//! shows, and the bot's answer comes into the panel; further questions follow in the same chat.
//!
//! The questions go to the bot's main chat, so what is asked about the screen stays with the rest of the talk with
//! that bot instead of piling up as chats of their own. A bot with no main chat yet gets one when the first question
//! is sent, so a panel closed without asking leaves nothing behind. The panel shows only its own part of that chat:
//! its first question and what follows it.

use crate::panels::Loaded;
use crate::screen_native::{self as native, Frame};
use crate::screen_pick::{self, Picked};
use crate::shell::{self, ARROW_UP, CHEVRON_DOWN, MINUS, X};
use crate::text::t;
use crate::{Host, Incoming};
use opencode_kit::model::Attachment;
use client::store::LiveTurn;
use protocol::{Author, Bot, ChatMessage, Part};
use rune::{
    AppHandle, Color, Cx, DisplayTarget, El, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions,
    OverlayPlacement, OverlaySpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input,
};
use std::cell::RefCell;
use std::sync::Arc;

/// The shortcut that starts it, anywhere.
pub const SHORTCUT: &str = "alt+space";
/// The small panel's room: the round button and its shadow.
const BUBBLE: f32 = 72.0;
/// The panel's room: its width, and the most height it grows to as the answer comes.
const W: f32 = 460.0;
const H: f32 = 520.0;
/// Room kept between what was picked and the panel, and between the panel and the display's edge.
const GAP: f64 = 12.0;

/// A line of the panel's talk.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub mine: bool,
    pub words: String,
}

/// What the panel asks of the app.
#[derive(Debug)]
enum Out {
    Send { bot: String, chat: Option<String>, words: String, files: Vec<Attachment> },
    Open { chat: String },
}

pub struct Ask {
    app: Option<AppHandle<Host>>,
    #[cfg(test)]
    asked: Vec<Out>,
    open: bool,
    /// The panel sits above what was picked: its content keeps to the bottom, next to it.
    above: bool,
    /// The app the picked thing is in.
    from: Option<String>,
    picture: Option<Attachment>,
    words: Option<String>,
    /// The picture and words were read (either may still be missing).
    ready: bool,
    /// Return was pressed before they were: the question goes once they are.
    send_when_ready: bool,
    bots: Vec<Bot>,
    bot: Option<String>,
    choosing: bool,
    edit: TextEdit,
    chat: Option<String>,
    /// Sent, and the chat not found or made yet.
    making: bool,
    talk: Vec<Line>,
    working: bool,
    error: Option<String>,
    /// Where the panel is, its top-left in global points: where it opened, then wherever the person dragged it.
    at: (f32, f32),
    /// The display it opened on, in global points: the small panel waits in its lower right corner.
    display: Frame,
    /// Made small to a round button with the bot's face, out of the way of what the person is doing.
    small: bool,
    /// The bot said something while the panel was small.
    unseen: bool,
}

thread_local! {
    static HANDLE: RefCell<Option<OverlayHandle<Ask>>> = const { RefCell::new(None) };
    static APP: RefCell<Option<AppHandle<Host>>> = const { RefCell::new(None) };
    /// The chat the panel shows, for the app to feed it, and the nonce of the panel's first question in it: the
    /// main chat holds older talk too, and the panel shows what follows that question.
    static CHAT: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    static LAST: RefCell<Option<(Vec<Line>, bool)>> = const { RefCell::new(None) };
    /// The bot asked last, the panel's first choice the next time.
    static LAST_BOT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The app asked once already, this run, for the permission to take pictures of the screen, and to read other
    /// apps' elements: the system asks only the first time, and later presses must still open the layer.
    static ASKED_TO_CAPTURE: RefCell<bool> = const { RefCell::new(false) };
    static ASKED_TO_READ: RefCell<bool> = const { RefCell::new(false) };
}

fn with_handle(f: impl FnOnce(&OverlayHandle<Ask>)) {
    HANDLE.with_borrow(|h| {
        if let Some(h) = h {
            f(h);
        }
    });
}

/// Adds the layer, the panel and the shortcut to the app, the first two hidden. A shortcut another app holds is noted;
/// the menu bar icon's row still starts it.
pub fn install(mut app: rune::App<Host>) -> rune::App<Host> {
    screen_pick::install(&mut app);
    let spec = OverlaySpec::new("OpenRustBot", (W, H), view).options(OverlayOptions {
        placement: Some(OverlayPlacement::Rect { x: 0.0, y: 0.0, width: W, height: H }),
        display: DisplayTarget::Primary,
        level: OverlayLevel::AboveOverlays,
        keys: KeyPolicy::OnDemand,
        input: OverlayInput::Regions,
        ..Default::default()
    });
    let handle = app.overlay(spec.on_key(on_key), Ask::new(Some(app.handle())));
    HANDLE.with_borrow_mut(|h| *h = Some(handle));
    APP.with_borrow_mut(|a| *a = Some(app.handle()));
    let app = app.global_shortcut(SHORTCUT, pressed);
    let check = app.handle();
    app.handle().update(move |_: &mut Host, _| {
        for e in check.take_shortcut_errors() {
            crate::tracing_note(&format!("screen shortcut {SHORTCUT}: {e}"));
        }
    });
    app
}

/// The shortcut was pressed: the layer opens over the display under the pointer, or closes when it is open.
pub fn pressed(s: &mut Host, _: &mut Tx) {
    s.ask_about_screen();
}

impl Host {
    /// Covers the display under the pointer for the person to pick on, once its picture is taken.
    pub(crate) fn ask_about_screen(&mut self) {
        if screen_pick::is_open() {
            screen_pick::cancel();
            return;
        }
        let Some(app) = APP.with_borrow(Clone::clone) else { return };
        // An open panel would be in the next picture.
        close_panel();
        let (px, py) = native::pointer().unwrap_or((0.0, 0.0));
        let displays: Vec<Frame> = rune::displays()
            .iter()
            .map(|d| {
                let [x, y, w, h] = d.native_bounds();
                Frame { x, y, w, h }
            })
            .collect();
        let Some(display) = displays.iter().copied().find(|d| d.contains(px, py)).or_else(|| displays.first().copied()) else { return };
        // A permission not given is asked for once a run, and the layer then waits for the next press: over the
        // system's request it would take the press meant for it. The next press opens it with what is allowed.
        let may_capture = native::may_capture();
        let mut asked = false;
        if !may_capture && !ASKED_TO_CAPTURE.with_borrow(|a| *a) {
            ASKED_TO_CAPTURE.with_borrow_mut(|a| *a = true);
            native::ask_to_capture();
            asked = true;
        }
        if !native::may_read(false) && !ASKED_TO_READ.with_borrow(|a| *a) {
            ASKED_TO_READ.with_borrow_mut(|a| *a = true);
            native::may_read(true);
            asked = true;
        }
        if asked {
            return;
        }
        std::thread::spawn(move || {
            let shot = may_capture.then(|| native::capture(display).ok()).flatten().and_then(|png| image::load_from_memory(&png).ok()).map(|i| Arc::new(i.to_rgba8()));
            let windows = native::windows();
            // Apps built on Chromium show their pages' elements only once asked; asked here, off the window's
            // thread, they have built them by the time the layer looks again.
            let mut asked: Vec<i32> = Vec::new();
            for w in windows.iter().filter(|w| !w.own) {
                if !asked.contains(&w.pid) {
                    asked.push(w.pid);
                    native::open_up(w.pid);
                }
            }
            app.update(move |_: &mut Host, _| screen_pick::begin(display, shot, windows));
        });
    }

    /// Sends the panel's question: in its chat, or, the first one, in the main chat of `bot`, made first when the bot
    /// has none.
    fn screen_ask_send(&mut self, bot: String, chat: Option<String>, words: String, files: Vec<Attachment>) {
        if self.me.is_none() {
            tell(|st| st.not_sent(t!("screen_ask_offline").into()));
            return;
        }
        LAST_BOT.with_borrow_mut(|b| *b = Some(bot.clone()));
        if let Some(chat) = chat {
            self.screen_ask_out(chat, client::nonce(), words, files);
            return;
        }
        match self.main_chat_of(&bot).map(|c| c.id.clone()) {
            Some(main) => self.screen_ask_first(main, words, files),
            None => {
                let api = self.api.clone();
                self.spawn(async move {
                    let made = api.new_chat(&bot, None).await.map_err(|e| format!("{e:#}"));
                    Some(Incoming::Panel(Loaded::ScreenAsk(made, words, files)))
                });
            }
        }
    }

    /// The main chat for the panel's first question was made, or could not be.
    pub(crate) fn screen_ask_made(&mut self, made: Result<protocol::Chat, String>, words: String, files: Vec<Attachment>) {
        match made {
            Ok(chat) => {
                let id = chat.id.clone();
                self.store.apply(protocol::ServerMsg::Chat { rev: 0, chat });
                self.screen_ask_first(id, words, files);
            }
            Err(why) => tell(move |st| st.not_sent(t!("screen_ask_failed", why = why))),
        }
    }

    /// Sends the panel's first question in `chat` and ties the panel to it, from that question on.
    fn screen_ask_first(&mut self, chat: String, words: String, files: Vec<Attachment>) {
        let nonce = client::nonce();
        CHAT.with_borrow_mut(|c| *c = Some((chat.clone(), nonce.clone())));
        let shown = chat.clone();
        tell(move |st| {
            st.chat = Some(shown);
            st.making = false;
        });
        self.screen_ask_out(chat, nonce, words, files);
    }

    fn screen_ask_out(&mut self, chat: String, nonce: String, words: String, files: Vec<Attachment>) {
        self.send_out(crate::outbox::Unsent { chat, nonce, words, files, reply: None, beside: None, error: None, offline: false });
        feed(self);
        self.rebuild();
    }
}

/// Opens the panel beside what was picked; its picture and words follow (`read`).
pub fn picked(s: &mut Host, picked: Picked) {
    let mut bots: Vec<Bot> = s.store.bots().iter().filter(|b| b.archived != Some(true)).cloned().collect();
    bots.sort_by_key(|b| b.name.to_lowercase());
    let latest = crate::latest_chat(&s.store).and_then(|c| s.store.chats().iter().find(|x| x.id == c).map(|x| x.bot.clone()));
    let bot = LAST_BOT.with_borrow(Clone::clone).filter(|b| bots.iter().any(|x| &x.id == b)).or(latest).or_else(|| bots.first().map(|b| b.id.clone()));
    let (x, y, above) = place(picked.target.frame, picked.display);
    CHAT.with_borrow_mut(|c| *c = None);
    LAST.with_borrow_mut(|l| *l = None);
    let from = picked.target.app.clone();
    with_handle(|h| {
        h.set_display(DisplayTarget::Primary);
        h.set_placement(Some(OverlayPlacement::Rect { x, y, width: W, height: H }));
        let display = picked.display;
        h.update(move |st: &mut Ask, tx: &mut Tx| {
            st.start(from, bots, bot, above, (x, y), display);
            tx.instant();
        });
        h.show();
        h.request_keys();
    });
}

/// The picture and words of what was picked were read.
pub fn read(_: &mut Host, picture: Option<Attachment>, words: Option<String>) {
    with_handle(|h| {
        h.update(move |st: &mut Ask, tx: &mut Tx| {
            st.picture = picture;
            st.words = words;
            st.ready = true;
            if std::mem::take(&mut st.send_when_ready) {
                st.send();
            }
            tx.instant();
        });
    });
}

/// Closes the panel, when it is open.
fn close_panel() {
    with_handle(|h| h.update(|st: &mut Ask, tx: &mut Tx| {
        if st.open {
            st.close();
            tx.instant();
        }
    }));
}

/// Hands the panel its chat's talk, when it changed since it was last given.
pub fn feed(s: &Host) {
    let Some((chat, from)) = CHAT.with_borrow(Clone::clone) else { return };
    let talk = talk_of(s.store.messages(&chat).iter().chain(s.store.pending(&chat)), s.store.live(&chat), &from);
    if LAST.with_borrow(|l| l.as_ref() == Some(&talk)) {
        return;
    }
    LAST.with_borrow_mut(|l| *l = Some(talk.clone()));
    with_handle(|h| {
        h.update(move |st: &mut Ask, tx: &mut Tx| {
            if st.chat.as_deref() == Some(chat.as_str()) {
                if st.small && talk.0.len() > st.talk.len() {
                    st.unseen = true;
                }
                (st.talk, st.working) = talk;
                tx.instant();
            }
        });
    });
}

/// Changes the panel's state from the app's side.
fn tell(f: impl FnOnce(&mut Ask) + Send + 'static) {
    with_handle(|h| {
        h.update(move |st: &mut Ask, tx: &mut Tx| {
            f(st);
            tx.instant();
        });
    });
}

/// The chat's talk as the panel shows it, from the message sent with the nonce `from` (the panel's first question)
/// on, and whether the bot is still at it; nothing until that message is in the chat, as what comes before it is
/// older talk. The person's own lines lose what was read off the screen; the turn that is running shows what it has
/// said so far.
fn talk_of<'a>(messages: impl Iterator<Item = &'a ChatMessage>, live: Option<&LiveTurn>, from: &str) -> (Vec<Line>, bool) {
    let words = |parts: &[Part]| parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
    let mut lines = Vec::new();
    let mut ours = messages.skip_while(|m| m.client_nonce.as_deref() != Some(from)).peekable();
    if ours.peek().is_none() {
        return (lines, false);
    }
    for m in ours {
        let said = words(&m.parts);
        match &m.author {
            Author::Person { .. } => lines.push(Line { mine: true, words: question_of(&said).to_owned() }),
            Author::Bot { .. } if !said.trim().is_empty() => lines.push(Line { mine: false, words: said }),
            _ => {}
        }
    }
    if let Some(live) = live {
        let said = words(&live.parts);
        if !said.trim().is_empty() {
            lines.push(Line { mine: false, words: said });
        }
    }
    (lines, live.is_some())
}

/// The question the person wrote, without what was read off the screen and sent with it.
fn question_of(words: &str) -> &str {
    let mark = format!("\n\n{}", t!("screen_ask_context_mark"));
    words.find(&mark).and_then(|at| words.get(..at)).unwrap_or(words).trim()
}

/// The first message: the question, then the app the picked thing is in and the words read off it.
fn compose(question: &str, from: Option<&str>, words: Option<&str>) -> String {
    let mut out = question.trim().to_owned();
    let place = match from.filter(|a| !a.is_empty()) {
        Some(app) => t!("screen_ask_context_app", app = app),
        None => t!("screen_ask_context").to_owned(),
    };
    out.push_str("\n\n");
    out.push_str(t!("screen_ask_context_mark"));
    out.push(' ');
    out.push_str(&place);
    if let Some(words) = words.map(str::trim).filter(|w| !w.is_empty()) {
        out.push_str("\n\n```text\n");
        out.push_str(&words.replace("```", "'''"));
        out.push_str("\n```");
    }
    out
}

/// Where the panel goes, in global points, beside what was picked on its display: under it when there is room,
/// else over it, else inside its lower part. Whether it is over it.
fn place(picked: Frame, display: Frame) -> (f32, f32, bool) {
    let (w, h) = (f64::from(W), f64::from(H));
    let x = (picked.x + picked.w / 2.0 - w / 2.0).clamp(display.x + GAP, (display.x + display.w - w - GAP).max(display.x + GAP));
    let below = picked.y + picked.h + GAP;
    let (y, above) = if below + h <= display.y + display.h - GAP {
        (below, false)
    } else if picked.y - GAP - h >= display.y + GAP {
        (picked.y - GAP - h, true)
    } else {
        ((display.y + display.h - h - GAP).max(display.y + GAP), true)
    };
    (x as f32, y as f32, above)
}

/// Where the small panel goes on `display`: its lower right corner, clear of the edge.
fn corner(display: Frame) -> (f32, f32) {
    let b = f64::from(BUBBLE);
    ((display.x + display.w - b - GAP) as f32, (display.y + display.h - b - GAP) as f32)
}

impl Ask {
    fn new(app: Option<AppHandle<Host>>) -> Self {
        Ask {
            app,
            #[cfg(test)]
            asked: Vec::new(),
            open: false,
            above: false,
            from: None,
            picture: None,
            words: None,
            ready: false,
            send_when_ready: false,
            bots: Vec::new(),
            bot: None,
            choosing: false,
            edit: TextEdit::new(""),
            chat: None,
            making: false,
            talk: Vec::new(),
            working: false,
            error: None,
            at: (0.0, 0.0),
            display: Frame { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            small: false,
            unseen: false,
        }
    }

    fn start(&mut self, from: Option<String>, bots: Vec<Bot>, bot: Option<String>, above: bool, at: (f32, f32), display: Frame) {
        let app = self.app.take();
        *self = Ask { open: true, from, bots, bot, above, at, display, ..Ask::new(app) };
        self.edit.focused = true;
    }

    fn ask(&mut self, out: Out) {
        let Some(app) = &self.app else {
            #[cfg(test)]
            self.asked.push(out);
            return;
        };
        match out {
            Out::Send { bot, chat, words, files } => app.update(move |s: &mut Host, _| s.screen_ask_send(bot, chat, words, files)),
            Out::Open { chat } => {
                app.open();
                app.update(move |s: &mut Host, tx: &mut Tx| {
                    s.select(&chat);
                    tx.instant();
                });
            }
        }
    }

    fn the_bot(&self) -> Option<&Bot> {
        self.bot.as_ref().and_then(|id| self.bots.iter().find(|b| &b.id == id))
    }

    /// Sends what is written: the first question with the picture and words of what was picked, the next ones alone.
    /// False when nothing goes.
    fn send(&mut self) -> bool {
        let question = self.edit.text.trim().to_owned();
        if question.is_empty() || self.making {
            return false;
        }
        let Some(bot) = self.bot.clone() else { return false };
        if self.chat.is_none() && !self.ready {
            self.send_when_ready = true;
            return false;
        }
        let first = self.chat.is_none();
        // Nothing was read off the screen (no permission yet): the question would be about nothing the bot can see.
        if first && self.picture.is_none() && self.words.is_none() {
            self.error = Some(t!("screen_ask_nothing_to_send").into());
            return false;
        }
        let (words, files) = if first {
            (compose(&question, self.from.as_deref(), self.words.as_deref()), self.picture.iter().cloned().collect())
        } else {
            (question.clone(), Vec::new())
        };
        self.making = first;
        self.error = None;
        self.choosing = false;
        // Shown at once; the chat's own copy takes its place once it comes.
        self.talk.push(Line { mine: true, words: question });
        self.working = true;
        self.edit = TextEdit::new("");
        self.edit.focused = true;
        self.ask(Out::Send { bot, chat: self.chat.clone(), words, files });
        true
    }

    /// The question did not go: it goes back into the box, with why.
    fn not_sent(&mut self, why: String) {
        self.making = false;
        self.working = false;
        if self.talk.last().is_some_and(|l| l.mine)
            && let Some(line) = self.talk.pop()
            && self.edit.text.trim().is_empty()
        {
            self.edit = TextEdit::new(&line.words);
            self.edit.focused = true;
        }
        self.error = Some(why);
    }

    /// Makes the panel a round button in the lower right corner of its display; the question being written stays.
    fn shrink(&mut self) {
        self.small = true;
        self.unseen = false;
        self.choosing = false;
        let (x, y) = corner(self.display);
        with_handle(|h| {
            h.release_keys();
            h.set_placement(Some(OverlayPlacement::Rect { x, y, width: BUBBLE, height: BUBBLE }));
        });
    }

    /// Brings the panel back where it was.
    fn grow(&mut self) {
        self.small = false;
        self.unseen = false;
        self.edit.focused = true;
        let (x, y) = self.at;
        with_handle(|h| {
            h.set_placement(Some(OverlayPlacement::Rect { x, y, width: W, height: H }));
            h.request_keys();
        });
    }

    fn close(&mut self) {
        self.open = false;
        self.small = false;
        CHAT.with_borrow_mut(|c| *c = None);
        with_handle(|h| {
            h.release_keys();
            h.hide();
        });
    }

    fn open_in_app(&mut self) {
        if let Some(chat) = self.chat.clone() {
            self.ask(Out::Open { chat });
            self.close();
        }
    }
}

fn on_key(st: &mut Ask, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !st.open || ev.key != Key::Escape {
        return false;
    }
    if st.choosing {
        st.choosing = false;
    } else {
        st.close();
    }
    tx.instant();
    true
}

// ---- Drawing ------------------------------------------------------------------------------------------------------

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn pal() -> std::sync::Arc<session_view::palette::Pal> {
    session_view::palette::pal(true)
}

fn round_button(key: &str, glyph: &'static rune::Icon, label: String) -> El {
    let p = &pal();
    el().key(key.to_owned()).role("button").label(label).w(28.0).h(28.0).radius(14.0).center().hover(p.hover).child(icon(glyph, 15.0).color(p.icon))
}

fn head(st: &Ask) -> El {
    let p = &pal();
    let who: El = match st.the_bot() {
        Some(bot) => row()
            .gap(8.0)
            .center_y()
            .min_w(0.0)
            .child(shell::avatar(bot, 22.0))
            .child(text(bot.name.clone()).font(style(14.0, 600.0)).color(p.text).truncate().min_w(0.0)),
        None => text(t!("screen_ask_no_bot")).font(style(14.0, 500.0)).color(p.muted),
    };
    let mut pick = row().key("screen-ask-bot").gap(6.0).px(8.0).py(4.0).radius(10.0).center_y().min_w(0.0).child(who);
    // The bot is chosen before the first question; the chat then stays with it.
    if st.chat.is_none() && st.bots.len() > 1 {
        pick = pick
            .role("button")
            .label(t!("screen_ask_choose_bot"))
            .hover(p.hover)
            .child(icon(&CHEVRON_DOWN, 13.0).color(p.icon_muted))
            .on_press(|st: &mut Ask| st.choosing = !st.choosing);
    }
    // The head moves the panel: a press on it, outside the buttons, drags the panel's window.
    row()
        .key("screen-ask-head")
        .w_full()
        .gap(6.0)
        .center_y()
        .hit()
        .window_drag()
        .child(pick)
        .child(spacer())
        .child(round_button("screen-ask-shrink", &MINUS, t!("screen_ask_shrink").into()).on_press(|st: &mut Ask| st.shrink()))
        .child(round_button("screen-ask-close", &X, t!("screen_ask_close").into()).on_press(|st: &mut Ask| st.close()))
}

fn bots(st: &Ask) -> El {
    let p = &pal();
    let mut list = col().key("screen-ask-bots").w_full().gap(2.0).max_h(240.0).scroll(rune::ScrollSpec::default());
    for bot in &st.bots {
        let id = bot.id.clone();
        let on = st.bot.as_deref() == Some(bot.id.as_str());
        list = list.child(
            row()
                .key(format!("screen-ask-bot-{}", bot.id))
                .role("button")
                .w_full()
                .px(8.0)
                .py(7.0)
                .gap(10.0)
                .radius(10.0)
                .center_y()
                .fill(if on { p.row_active } else { Color::TRANSPARENT })
                .hover(p.hover)
                .child(shell::avatar(bot, 22.0))
                .child(text(bot.name.clone()).font(style(14.0, 500.0)).color(p.text).truncate().min_w(0.0))
                .on_press(move |st: &mut Ask| {
                    st.bot = Some(id.clone());
                    st.choosing = false;
                }),
        );
    }
    list
}

/// What goes with the first question: the app it is in, and whether a picture and words were read.
fn picked_chip(st: &Ask) -> El {
    let p = &pal();
    let what = match st.from.as_deref().filter(|a| !a.is_empty()) {
        Some(app) => t!("screen_ask_from_app", app = app),
        None => t!("screen_ask_from").to_owned(),
    };
    let mut bits = Vec::new();
    if !st.ready {
        bits.push(t!("screen_ask_reading").to_owned());
    } else {
        if st.picture.is_some() {
            bits.push(t!("screen_ask_with_picture").to_owned());
        }
        if st.words.is_some() {
            bits.push(t!("screen_ask_with_words").to_owned());
        }
        if bits.is_empty() {
            bits.push(t!("screen_ask_nothing_read").to_owned());
        }
    }
    row()
        .key("screen-ask-picked")
        .gap(6.0)
        .px(10.0)
        .py(5.0)
        .radius(8.0)
        .fill(p.layer2)
        .center_y()
        .min_w(0.0)
        .child(text(what).font(style(12.0, 600.0)).color(p.text).truncate().min_w(0.0))
        .child(text(format!("· {}", bits.join(" · "))).font(style(12.0, 400.0)).color(p.muted).truncate().min_w(0.0))
}

fn line(at: usize, l: &Line) -> El {
    let p = &pal();
    if l.mine {
        return row().key(format!("screen-ask-line-{at}")).w_full().child(spacer()).child(
            el().max_w(W * 0.8).px(12.0).py(8.0).radius(14.0).fill(p.layer3).child(text(l.words.clone()).font(style(14.0, 400.0)).color(p.text).wrap()),
        );
    }
    let kit = &session_view::palette::kit(p);
    el().key(format!("screen-ask-line-{at}")).w_full().child(rune_kit::markdown::Markdown::new(session_view::style::reply_source(&l.words)).dialect(session_view::style::REPLY_DIALECT).selectable(true).build(kit))
}

fn talk(st: &Ask) -> El {
    let p = &pal();
    let mut list = col().key("screen-ask-talk").w_full().gap(10.0).max_h(H - 150.0).scroll(rune::ScrollSpec::stick_bottom());
    for (at, l) in st.talk.iter().enumerate() {
        list = list.child(line(at, l));
    }
    if st.working && st.talk.last().is_some_and(|l| l.mine) {
        list = list.child(text(t!("screen_ask_thinking")).key("screen-ask-thinking").font(style(13.0, 400.0)).color(p.muted));
    }
    list
}

fn composer(st: &Ask) -> El {
    let p = &pal();
    let placeholder = match st.the_bot() {
        Some(bot) => t!("screen_ask_placeholder", bot = bot.name),
        None => t!("screen_ask_placeholder_any").to_owned(),
    };
    let input = text_input(&st.edit, style(14.0, 400.0))
        .key("screen-ask-input")
        .label(placeholder.clone())
        .color(p.text)
        .placeholder(placeholder, p.faint)
        .on_edit(|st: &mut Ask| &mut st.edit)
        .on_submit(|st: &mut Ask, tx: &mut Tx| {
            if st.send() {
                tx.instant();
            }
        });
    let ready = !st.edit.text.trim().is_empty() && st.bot.is_some() && !st.making;
    let send = el()
        .key("screen-ask-send")
        .role("button")
        .label(t!("screen_ask_send"))
        .w(30.0)
        .h(30.0)
        .radius(15.0)
        .center()
        .fill(if ready { p.contrast } else { p.layer3 })
        .child(icon(&ARROW_UP, 15.0).color(if ready { p.bg_base } else { p.icon_faint }))
        .on_press(|st: &mut Ask, tx: &mut Tx| {
            if st.send() {
                tx.instant();
            }
        });
    row()
        .key("screen-ask-composer")
        .w_full()
        .gap(8.0)
        .px(6.0)
        .pl(14.0)
        .py(6.0)
        .radius(18.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .center_y()
        .child(input.grow(1.0))
        .child(send)
}

/// The small panel: the bot's face, with a dot when it said something since; a press brings the panel back.
fn bubble(st: &Ask) -> El {
    let p = &pal();
    let face = match st.the_bot() {
        Some(bot) => shell::avatar(bot, 34.0),
        None => icon(&ARROW_UP, 18.0).color(p.icon),
    };
    let mut button = el()
        .key("screen-ask-bubble")
        .role("button")
        .label(t!("screen_ask_grow"))
        .hit()
        .w(52.0)
        .h(52.0)
        .radius(26.0)
        .center()
        .fill(p.bg_base)
        .border(1.0, p.border)
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .hover(p.hover)
        .child(face)
        .on_press(|st: &mut Ask| st.grow());
    if st.unseen || st.working {
        let dot = if st.unseen { shell::hex("#3b82f6") } else { p.muted };
        button = button.child(el().key("screen-ask-bubble-dot").absolute(38.0, 4.0).w(10.0).h(10.0).radius(5.0).fill(dot).border(2.0, p.bg_base));
    }
    col().key("screen-ask").w_full().h_full().center().child(button)
}

fn view(st: &Ask, _: &mut Cx<Ask>) -> El {
    let p = &pal();
    if st.open && st.small {
        return bubble(st);
    }
    // Where the panel's window is, once drawn and after each drag, so a small panel comes back there.
    let root = col().key("screen-ask").dir(crate::text::direction()).w_full().h_full().on_screen_layout(|st: &mut Ask, r: [f32; 4]| {
        if st.open && !st.small {
            st.at = (r[0], r[1]);
        }
    });
    let root = if st.above { root.justify_end() } else { root.justify_start() };
    if !st.open {
        return root;
    }
    let mut card = col()
        .key("screen-ask-card")
        .hit()
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(20.0)
        .fill(p.bg_base)
        .border(1.0, p.border)
        .shadow(12.0, 36.0, Color::BLACK.alpha(0.4))
        .child(head(st));
    if st.choosing {
        card = card.child(bots(st));
    } else {
        if st.chat.is_none() && !st.making {
            card = card.child(picked_chip(st));
        }
        if !st.talk.is_empty() {
            card = card.child(talk(st));
        }
    }
    if let Some(why) = &st.error {
        card = card.child(text(why.clone()).key("screen-ask-error").font(style(13.0, 400.0)).color(shell::hex("#f87171")).wrap());
    }
    card = card.child(composer(st));
    if st.chat.is_some() {
        card = card.child(
            row().key("screen-ask-foot").w_full().child(spacer()).child(
                el().key("screen-ask-open")
                    .role("button")
                    .px(10.0)
                    .py(5.0)
                    .radius(8.0)
                    .hover(p.hover)
                    .child(text(t!("screen_ask_open")).font(style(12.0, 500.0)).color(p.muted))
                    .on_press(|st: &mut Ask| st.open_in_app()),
            ),
        );
    }
    root.child(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str) -> Bot {
        Bot { id: id.into(), name: id.to_uppercase(), ..Default::default() }
    }

    fn f(x: f64, y: f64, w: f64, h: f64) -> Frame {
        Frame { x, y, w, h }
    }

    #[test]
    fn the_panel_goes_under_what_was_picked_or_over_it_when_there_is_no_room() {
        let display = f(0.0, 0.0, 1440.0, 900.0);
        let (x, y, above) = place(f(100.0, 50.0, 300.0, 100.0), display);
        assert_eq!((x, y, above), (20.0, 162.0, false));
        // Near the left edge: kept off it.
        assert_eq!(place(f(0.0, 50.0, 100.0, 100.0), display).0, 12.0);
        let (_, y, above) = place(f(600.0, 700.0, 300.0, 100.0), display);
        assert_eq!((y, above), (700.0 - 12.0 - H, true));
        // The whole display picked: inside its lower part.
        let (_, y, above) = place(display, display);
        assert_eq!((y, above), (900.0 - H - 12.0, true));
    }

    #[test]
    fn the_first_question_takes_what_was_read_and_the_panel_shows_only_the_question() {
        let sent = compose("  Ne değişti? ", Some("Takvim"), Some("Launch review\n11:00"));
        assert!(sent.starts_with("Ne değişti?\n\n"));
        assert!(sent.contains("Takvim") && sent.contains("Launch review\n11:00"));
        assert_eq!(question_of(&sent), "Ne değişti?");
        assert_eq!(question_of("Sadece soru"), "Sadece soru");
    }

    fn said(person: bool, words: &str, nonce: Option<&str>) -> ChatMessage {
        let author = if person { Author::Person { id: "p".into(), name: "P".into() } } else { Author::Bot { id: "b".into(), name: "B".into() } };
        ChatMessage {
            id: words.into(),
            chat: "main".into(),
            author,
            parts: vec![Part::Text { text: words.into() }],
            created_at: 0,
            turn: None,
            client_nonce: nonce.map(Into::into),
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn the_panel_shows_the_main_chat_only_from_its_own_first_question_on() {
        let older = [said(true, "Merhaba", Some("old")), said(false, "Merhaba Erhan!", None)];
        let live = LiveTurn { turn: "t".into(), bot: "b".into(), parts: vec![Part::Text { text: "Yazıyor".into() }], writing: None, summing_up: false };
        // The first question is not in the chat yet: the older talk and its running turn stay out of the panel.
        assert_eq!(talk_of(older.iter(), Some(&live), "n"), (Vec::new(), false));
        let asked = compose("Ne değişti?", Some("Takvim"), None);
        let chat = [older[0].clone(), older[1].clone(), said(true, &asked, Some("n")), said(false, "Toplantı 11:00'e kaydı.", None)];
        let (lines, working) = talk_of(chat.iter(), Some(&live), "n");
        assert!(working);
        assert_eq!(
            lines,
            vec![
                Line { mine: true, words: "Ne değişti?".into() },
                Line { mine: false, words: "Toplantı 11:00'e kaydı.".into() },
                Line { mine: false, words: "Yazıyor".into() },
            ]
        );
    }

    #[test]
    fn the_first_question_waits_for_what_is_read_and_goes_with_the_picture() {
        let mut st = Ask::new(None);
        st.start(Some("Takvim".into()), vec![bot("a"), bot("b")], Some("b".into()), false, (100.0, 100.0), f(0.0, 0.0, 1440.0, 900.0));
        st.edit = TextEdit::new("Ne değişti?");
        assert!(!st.send());
        assert!(st.send_when_ready && st.asked.is_empty());
        st.ready = true;
        // Nothing read: it does not go.
        assert!(!st.send() && st.error.is_some() && st.asked.is_empty());
        st.picture = Some(Attachment { mime: "image/jpeg".into(), name: "ekran.jpg".into(), bytes: Arc::from(&b"x"[..]), media: None });
        assert!(st.send());
        assert!(matches!(&st.asked[..], [Out::Send { bot, chat: None, files, .. }] if bot == "b" && files.len() == 1));
        assert!(st.making && st.edit.text.is_empty());
        // The chat is made: the next question goes in it, alone.
        st.making = false;
        st.chat = Some("c".into());
        st.edit = TextEdit::new("Peki ya yarın?");
        assert!(st.send());
        assert!(matches!(&st.asked[1], Out::Send { chat: Some(c), files, words, .. } if c == "c" && files.is_empty() && words == "Peki ya yarın?"));
        // It did not go: the question comes back to the box and nothing says the bot is thinking.
        st.not_sent("bağlı değil".into());
        assert_eq!(st.edit.text, "Peki ya yarın?");
        assert!(!st.working && st.talk.len() == 1);
    }

    #[test]
    fn a_small_panel_waits_in_the_corner_and_comes_back_where_it_was() {
        assert_eq!(corner(f(0.0, 0.0, 1440.0, 900.0)), (1356.0, 816.0));
        assert_eq!(corner(f(1440.0, -200.0, 1920.0, 1080.0)), (3276.0, 796.0));
        let mut st = Ask::new(None);
        st.start(None, vec![bot("a")], Some("a".into()), false, (300.0, 200.0), f(0.0, 0.0, 1440.0, 900.0));
        st.edit = TextEdit::new("yarım soru");
        st.shrink();
        assert!(st.small && st.open);
        st.at = (40.0, 60.0);
        st.grow();
        assert!(!st.small && st.at == (40.0, 60.0) && st.edit.text == "yarım soru");
    }
}