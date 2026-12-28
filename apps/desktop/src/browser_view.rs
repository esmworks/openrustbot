//! The bot's own browser on the server filling the window, as its owner watches it: the page live while the bot works
//! in it, what the bot is doing, its tabs, and a box to write to the bot without leaving the page. The person takes the
//! browser when the page needs them; then its mouse, keys, address field and tabs are theirs and the bot's browser
//! steps wait, until they give it back. A server that knows nothing of watching gives the browser to the person at
//! once, as before.

use protocol::computer::{BrowserAsk, BrowserSays, BrowserView};
use rune::tok::type_;
use rune::{El, Icon, TextEdit, Tx, col, el, icon, row, text, text_input};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::text::t;

mod forget;
pub(crate) mod glance;
mod point;

/// The bot's browser as this window watches it.
pub struct Watched {
    /// The server said the person watches it; until then the browser is taken to be theirs, as on a server that knows
    /// nothing of watching.
    pub(crate) watching: bool,
    pub(crate) view: Option<BrowserView>,
    pub(crate) address: TextEdit,
    pub(crate) note: TextEdit,
    /// A field of the view has the keys, so they stay out of the page.
    pub(crate) typing: bool,
    /// The address field was changed by the person since the page last moved.
    edited: bool,
    /// The chat's last message when the browser was opened, or the bot's reply the person closed: the bot's reply
    /// shown over the page is one that came after it.
    pub(crate) replied_after: Option<String>,
    pointer: Pointer,
    /// The next press on the page marks what is there for the bot instead of reaching it.
    pointing: bool,
}

/// The bot's mouse as the page drawn by the engine shows it: gliding to where it moved, and a ring where it clicked.
#[derive(Default, Clone, Copy)]
struct Pointer {
    from: [f32; 2],
    to: Option<[f32; 2]>,
    moved_at: f64,
    clicks: u64,
    clicked_at: Option<f64>,
}

/// How long the bot's pointer takes to glide to its new place, how long a click's ring lasts, and how long the pointer
/// stays once the bot stops moving it.
const GLIDE: f64 = 0.22;
const RING: f64 = 0.5;
const LINGER: f64 = 6.0;

impl Pointer {
    fn at(&self, now: f64) -> Option<[f32; 2]> {
        let to = self.to?;
        let t = ((now - self.moved_at) / GLIDE).clamp(0.0, 1.0) as f32;
        let eased = 1.0 - (1.0 - t).powi(3);
        Some([self.from[0] + (to[0] - self.from[0]) * eased, self.from[1] + (to[1] - self.from[1]) * eased])
    }

    fn heard(&mut self, now: f64, pointer: Option<[f32; 2]>, clicks: u64) {
        if pointer.is_some() && pointer != self.to {
            self.from = self.at(now).or(pointer).unwrap_or_default();
            self.to = pointer;
            self.moved_at = now;
        }
        if clicks > self.clicks && self.to.is_some() {
            self.clicked_at = Some(now.max(self.moved_at + GLIDE));
            self.moved_at = self.moved_at.max(now - GLIDE);
        }
        self.clicks = clicks;
    }

    /// Whether the pointer still moves or its ring still grows at `now`, and so needs the next frame.
    fn moving(&self, now: f64) -> bool {
        now - self.moved_at < GLIDE + 0.05 || self.clicked_at.is_some_and(|at| now - at < RING + 0.05)
    }

    fn shown(&self, now: f64, doing: bool) -> bool {
        self.to.is_some() && (doing || now - self.moved_at.max(self.clicked_at.unwrap_or(0.0)) < LINGER)
    }
}

impl Default for Watched {
    fn default() -> Self {
        Watched {
            watching: false,
            view: None,
            address: TextEdit::new(""),
            note: TextEdit::new(""),
            typing: false,
            edited: false,
            replied_after: None,
            pointer: Pointer::default(),
            pointing: false,
        }
    }
}

impl Watched {
    /// The person holds the browser: on a server that watches, once it said so; elsewhere from the start.
    pub(crate) fn held(&self) -> bool {
        !self.watching || self.view.as_ref().is_some_and(|v| v.held)
    }
}

macro_rules! lucide {
    ($id:literal, $body:literal) => {
        Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        }
    };
}

static BACK: Icon = lucide!("lb-browser-back", r#"<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>"#);
static FORWARD: Icon = lucide!("lb-browser-forward", r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#);
static RELOAD: Icon = lucide!("lb-browser-reload", r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>"#);
static PLUS: Icon = lucide!("lb-browser-new-tab", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
static CLOSE: Icon = lucide!("lb-browser-close-tab", r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#);
static CHAT: Icon = lucide!("lb-browser-chat", r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#);

/// The width of the chat beside the page, in points.
const PANEL_W: f32 = 400.0;
/// The narrowest window that shows the chat beside the page until the person says otherwise.
const PANEL_ROOM: f32 = 1200.0;

/// The words for the bot's browser tool running now.
pub(crate) fn doing_words(tool: &str) -> &'static str {
    match tool {
        "browser_open" | "browser_back" => t!("browser_doing_open"),
        "browser_read" | "browser_view" | "browser_screenshot" => t!("browser_doing_read"),
        "browser_click" | "browser_hover" | "browser_drag" => t!("browser_doing_click"),
        "browser_type" => t!("browser_doing_type"),
        _ => t!("browser_doing_other"),
    }
}

/// A tab's name on its chip: its title, else its address, cut to fit.
fn tab_name(title: &str, url: &str) -> String {
    let name = if !title.trim().is_empty() && title != "about:blank" {
        title.trim()
    } else if url.is_empty() || url == "about:blank" {
        t!("browser_untitled")
    } else {
        url
    };
    let mut cut: String = name.chars().take(28).collect();
    if name.chars().count() > 28 {
        cut.push('…');
    }
    cut
}

/// The height of the row of tabs, beside the window's buttons, of the address bar under it, and of the bar at the
/// foot with what the bot does and the box to write to it.
const TABS_H: f32 = 52.0;
const TOOLBAR_H: f32 = 44.0;
const FOOT_H: f32 = 64.0;

/// The widest the box to write to the bot and the bot's reply over it float over the page.
const FLOAT_W: f32 = 720.0;

/// The bot's own browser filling the window, laid out as a browser is: its tabs along the top beside the window's
/// buttons, the address bar, the page as large as the window allows, and at its foot what the bot does, the button
/// that changes hands and the box to write to the bot.
pub(crate) fn stage(s: &Host, p: &Pal, bot: &str, window: (f32, f32)) -> El {
    let w = &s.desk.watched;
    let held = w.held();
    let ring = if held { crate::shell::hex("#f59e0b") } else { rune::Color::WHITE.alpha(0.08) };
    let mine = s.open_bot_id() == Some(bot);
    let side = mine && beside(s, window.0);
    let bars = TABS_H + if w.watching { TOOLBAR_H } else { 0.0 } + FOOT_H;
    let room = window.0 - 24.0;
    let engine = engine_page(s, p, bot);
    let shared = engine.is_some();
    let live = held || shared;
    let working = mine && s.chat.as_deref().is_some_and(|chat| s.store.live(chat).is_some());
    let page = match engine {
        Some(page) => el().key("page").w_full().grow(1.0).min_h(0.0).child(page),
        None => {
            let screen = crate::computer::screen_in(s, p, bot, held, ring, (room, window.1 - bars - 16.0));
            let scale = s.desk.drawn.get().0 / crate::computer::SCREEN_W;
            el().key("page").w_full().grow(1.0).min_h(0.0).center().child(screen.children(point::over(w, scale)))
        }
    };
    let foot = (!shared).then(|| foot(s, p, w, bot, side));
    let stage = col()
        .key("stage")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(tabs(p, w, live))
        .children(w.watching.then(|| toolbar(p, w, live, mine.then_some(side), shared.then(|| status(p, w, working)))))
        .child(page)
        .children(foot);
    let float_w = (window.0 - 48.0).clamp(280.0, FLOAT_W);
    let mut reply = (mine && !side).then(|| reply_card(s, p, w, float_w)).flatten();
    let floating = (shared && mine && !side).then(|| {
        col()
            .key("float-layer")
            .pin(Some(0.0), None, Some(0.0), Some(16.0))
            .items_center()
            .gap(10.0)
            .children(reply.take())
            .child(
                el().key("browser-note-float")
                    .radius(22.0)
                    .fill(crate::shell::hex("#1c1c1e"))
                    .shadow(0.0, 18.0, rune::Color::BLACK.alpha(0.35))
                    .child(note(p, w, Some(float_w))),
            )
    });
    let below = TABS_H + if w.watching { TOOLBAR_H } else { 0.0 };
    let drawer = side.then(|| panel(s, p, bot)).flatten().map(|panel| {
        panel
            .pin(None, Some(below), Some(0.0), Some(0.0))
            .transition(rune::Transition::offset(PANEL_W, 0.0).combined(rune::Transition::opacity()))
    });
    el().key("stage-layers")
        .w_full()
        .h_full()
        .child(stage)
        .children(reply.map(|card| row().key("reply-layer").pin(Some(0.0), None, Some(0.0), Some(FOOT_H + 8.0)).center().child(card)))
        .children(floating)
        .children(drawer)
}

/// The bot's page drawn by the browser engine of this app, when the bot's browser is in it: it fills the room, and the
/// person's mouse and keys reach it directly. The page is theirs and the bot's at once: the bot's next step waits for
/// the person to pause.
#[cfg(target_os = "macos")]
fn engine_page(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let shown = s.desk.watched.view.as_ref().map(|v| v.shown.as_str());
    let tab = s.engine.tab_of(bot, shown);
    s.desk.engine_page.set(tab.is_some());
    if !s.engine.lends() {
        return None;
    }
    let Some(tab) = tab else {
        return Some(
            el().key("engine-frame").w_full().h_full().fill(crate::shell::hex("#151517")).center().child(
                col().key("connecting").items_center().gap(12.0).child(text(t!("computer_connecting")).font(type_::LABEL).color(p.muted)),
            ),
        );
    };
    let zoom = s.zoom_now().max(0.01);
    let page = s.engine.host()?.surface_el(
        "engine-page",
        tab,
        s.desk.device_scale.get() / zoom,
        zoom,
        |s: &mut Host| s.engine.host_mut(),
        |s: &mut Host, _| {
            s.browser_ask(BrowserAsk::Touch);
            s.desk.watched.typing = false;
        },
    );
    // What lies over the page is placed by the page's own points, counted from its left.
    Some(el().key("engine-frame").dir(rune::Direction::Ltr).w_full().h_full().fill(crate::shell::hex("#151517")).clip_rounded(0.0).child(page).children(bot_pointer(s, zoom)).children(point::over(&s.desk.watched, 1.0 / zoom)))
}

static ARROW: Icon = Icon {
    name: "lb-bot-pointer",
    view: 24.0,
    body: r#"<path d="M4.04 4.69a.5.5 0 0 1 .65-.65l16 6.5a.5.5 0 0 1-.06.95l-6.13 1.58a2 2 0 0 0-1.43 1.43l-1.58 6.13a.5.5 0 0 1-.95.06z" fill="currentColor" stroke="white" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// The bot's mouse over the page, where it last moved it, and a ring growing where it clicked; `zoom` turns the page's
/// pixels into the window's points.
fn bot_pointer(s: &Host, zoom: f32) -> Vec<El> {
    let w = &s.desk.watched;
    let doing = w.view.as_ref().is_some_and(|v| v.doing.is_some());
    let pointer = &w.pointer;
    if !pointer.shown(s.clock, doing) {
        return vec![];
    }
    let Some([x, y]) = pointer.at(s.clock).map(|[x, y]| [x / zoom, y / zoom]) else { return vec![] };
    let color = crate::shell::hex("#8b5cf6");
    let mut shown = vec![];
    if let Some(at) = pointer.clicked_at.filter(|at| s.clock >= *at && s.clock - at < RING) {
        let t = ((s.clock - at) / RING) as f32;
        let size = 10.0 + 34.0 * t;
        shown.push(
            el().key("bot-click")
                .pin(Some(x - size / 2.0), Some(y - size / 2.0), None, None)
                .w(size)
                .h(size)
                .radius(size / 2.0)
                .border(3.0, color.alpha(1.0 - t))
                .fill(color.alpha(0.18 * (1.0 - t))),
        );
    }
    shown.push(el().key("bot-pointer").pin(Some(x - 4.0), Some(y - 4.0), None, None).child(icon(&ARROW, 22.0).color(color)));
    shown
}

impl Host {
    /// Asks for the next frame while the bot's pointer glides or its click's ring grows, and for one more when it is
    /// due to go. Says whether the view changed.
    pub(crate) fn bot_pointer_tick(&self, now: f64, tx: &mut Tx) -> bool {
        if !self.desk.browser {
            return false;
        }
        let pointer = &self.desk.watched.pointer;
        if pointer.moving(now) {
            tx.wake_at(now + 1.0 / 60.0);
            return true;
        }
        if pointer.to.is_some() {
            let gone = pointer.moved_at.max(pointer.clicked_at.unwrap_or(0.0)) + LINGER;
            if now < gone {
                tx.wake_at(gone + 0.01);
            } else if now < gone + 0.2 {
                return true;
            }
        }
        false
    }
}

#[cfg(not(target_os = "macos"))]
fn engine_page(s: &Host, _: &Pal, _: &str) -> Option<El> {
    s.desk.engine_page.set(false);
    None
}

/// Whether the chat shows beside the page in a window `width` points wide: as the person last chose, else when the
/// window has room for both.
fn beside(s: &Host, width: f32) -> bool {
    s.desk.chat_beside.unwrap_or(width >= PANEL_ROOM)
}

/// The bot's chat beside the page: what was said, as it is said, and the box to write to the bot.
fn panel(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let chat = s.chat.clone()?;
    let found = s.store.bots().iter().find(|b| b.id == bot);
    let name = found.map(|b| b.name.clone()).unwrap_or_default();
    let head = row()
        .key("browser-chat-head")
        .w_full()
        .h(48.0)
        .pl(16.0)
        .pr(8.0)
        .center_y()
        .gap(10.0)
        .children(found.map(|b| crate::shell::avatar(b, 26.0)))
        .child(text(name).font(rune::TextStyle::new(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .child(chat_toggle(p, true));
    let said = !s.store.messages(&chat).is_empty() || s.store.pending(&chat).next().is_some() || s.store.live(&chat).is_some();
    let body = said
        .then(|| session_view::TimelineHost::with_transcript(s, &chat, |t| session_view::side_timeline_area(s, p, &chat, Some(t), PANEL_W)))
        .flatten()
        .unwrap_or_else(|| {
            col().key("browser-chat-empty")
                .w_full()
                .grow(1.0)
                .center()
                .padding(24.0)
                .child(text(t!("browser_chat_empty")).font(type_::BODY).color(p.muted).wrap())
        });
    let composer = row().key("browser-chat-composer").w_full().padding(12.0).child(note(p, &s.desk.watched, None));
    Some(
        row()
            .key("browser-chat")
            .w(PANEL_W)
            .shadow(0.0, 24.0, rune::Color::BLACK.alpha(0.45))
            .child(el().key("browser-chat-line").w(1.0).h_full().fill(rune::Color::WHITE.alpha(0.1)))
            .child(
                col()
                    .key("browser-chat-column")
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .fill(crate::shell::hex("#151517"))
                    .child(head)
                    .child(col().key("browser-chat-body").w_full().grow(1.0).min_h(0.0).child(body))
                    .child(composer),
            ),
    )
}

/// The longest part of the bot's reply shown over the page; the chat has all of it.
const REPLY_SHOWN: usize = 600;

/// The bot's newest reply in its chat, written since the browser was opened, over the page: the person who writes to
/// the bot from here sees its answer without leaving the page.
fn reply_card(s: &Host, p: &Pal, w: &Watched, width: f32) -> Option<El> {
    let chat = s.chat.as_deref()?;
    if s.store.live(chat).is_some() {
        return None;
    }
    let last = s.store.messages(chat).last()?;
    let protocol::Author::Bot { name, .. } = &last.author else { return None };
    if w.replied_after.as_deref() == Some(last.id.as_str()) {
        return None;
    }
    let words: Vec<&str> = last.parts.iter().filter_map(|part| match part {
        protocol::Part::Text { text } => Some(text.trim()),
        _ => None,
    }).filter(|t| !t.is_empty()).collect();
    if words.is_empty() {
        return None;
    }
    let all = words.join("\n\n").replace("**", "");
    let mut shown: String = all.chars().take(REPLY_SHOWN).collect();
    if shown.len() < all.len() {
        shown.push('…');
    }
    let id = last.id.clone();
    let close = el().key("reply-close")
        .role("button")
        .label(t!("browser_reply_close"))
        .w(28.0)
        .h(28.0)
        .radius(6.0)
        .center()
        .hover(rune::Color::WHITE.alpha(0.12))
        .child(icon(&CLOSE, 14.0).color(p.muted))
        .on_press(move |s: &mut Host| s.desk.watched.replied_after = Some(id.clone()));
    let head = row().key("reply-head").w_full().center_y().gap(8.0)
        .child(text(name.clone()).font(type_::LABEL).color(p.muted).single_line().grow(1.0).min_w(0.0))
        .child(close);
    let open = button(p, "reply-open", t!("browser_reply_open"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.desk.chat_beside = Some(true));
    Some(
        col()
            .key("browser-reply")
            .w(width)
            .min_w(0.0)
            .shrink()
            .px(16.0)
            .py(14.0)
            .gap(10.0)
            .radius(16.0)
            .fill(crate::shell::hex("#1c1c1e"))
            .border(1.0, rune::Color::WHITE.alpha(0.12))
            .child(head)
            .child(text(shown).font(type_::BODY).color(p.text).wrap().w_full().min_w(0.0))
            .child(row().key("reply-actions").child(open)),
    )
}

/// The tabs, along the top of the window between its own buttons and the button that leaves the browser.
fn tabs(p: &Pal, w: &Watched, held: bool) -> El {
    let mut strip = row().key("tabs").w_full().h(TABS_H).pl(84.0).pr(150.0).pt(12.0).gap(6.0).center_y().window_drag();
    let Some(view) = w.view.as_ref().filter(|_| w.watching) else { return strip };
    for tab in &view.tabs {
        let shown = tab.id == view.shown;
        let (pick, shut) = (tab.id.clone(), tab.id.clone());
        let mut chip = row()
            .key(format!("tab-{}", tab.id))
            .role("button")
            .label(tab_name(&tab.title, &tab.url))
            .h(30.0)
            .px(12.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .min_w(0.0)
            .max_w(220.0)
            .shrink()
            .fill(if shown { rune::Color::WHITE.alpha(0.14) } else { rune::Color::WHITE.alpha(0.05) })
            .child(text(tab_name(&tab.title, &tab.url)).font(type_::LABEL).color(if shown { p.text } else { p.muted }).single_line());
        if held {
            chip = chip.hover(rune::Color::WHITE.alpha(0.2)).on_press(move |s: &mut Host| s.browser_ask(BrowserAsk::Select { tab: pick.clone() })).child(
                el().key(format!("close-{}", tab.id))
                    .role("button")
                    .label(t!("browser_close_tab"))
                    .w(16.0)
                    .h(16.0)
                    .radius(4.0)
                    .center()
                    .hover(rune::Color::WHITE.alpha(0.2))
                    .child(icon(&CLOSE, 12.0).color(p.muted))
                    .on_press(move |s: &mut Host| s.browser_ask(BrowserAsk::Close { tab: shut.clone() })),
            );
        }
        strip = strip.child(chip);
    }
    if held {
        strip = strip.child(tool(p, "new-tab", &PLUS, t!("browser_new_tab"), true, BrowserAsk::NewTab));
    }
    strip
}

/// A small button with an icon that asks `ask` of the browser.
fn tool(p: &Pal, key: &str, what: &'static Icon, label: &str, live: bool, ask: BrowserAsk) -> El {
    // Back and forward point along the line; the reload arrow turns the same way everywhere.
    let turned = if key == "reload" { icon(what, 16.0) } else { icon(what, 16.0).mirror_in_rtl() };
    let b = el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(32.0)
        .h(32.0)
        .radius(6.0)
        .center()
        .child(turned.color(if live { p.text } else { p.muted.alpha(0.4) }));
    if live { b.hover(rune::Color::WHITE.alpha(0.12)).on_press(move |s: &mut Host| s.browser_ask(ask.clone())) } else { b }
}

/// The bar under the tabs; `side` is whether the chat shows beside the page, when the open chat is the bot's.
fn toolbar(p: &Pal, w: &Watched, held: bool, side: Option<bool>, status: Option<El>) -> El {
    let (back, forward) = w.view.as_ref().map_or((false, false), |v| (v.back, v.forward));
    let field = text_input(&w.address, type_::BODY)
        .key("browser-address-input")
        .label(t!("browser_address"))
        .color(if held { p.text } else { p.muted })
        .placeholder(t!("browser_address"), p.faint)
        .single_line()
        .on_edit(|s: &mut Host| {
            s.desk.watched.edited = true;
            &mut s.desk.watched.address
        })
        .on_focus_change(|s: &mut Host, focused: bool, _: &mut Tx| s.desk.watched.typing = focused)
        .on_submit(|s: &mut Host, tx: &mut Tx| {
            let address = s.desk.watched.address.text.trim().to_owned();
            if !address.is_empty() && (s.desk.watched.held() || s.desk.engine_page.get()) {
                s.desk.watched.edited = false;
                s.browser_ask(BrowserAsk::Open { address });
                tx.blur();
            }
        });
    let field = row().key("browser-address-value").w_full().min_w(0.0).clip_rounded(0.0).child(field.grow(1.0).shrink().min_w(0.0));
    row()
        .key("toolbar")
        .w_full()
        .h(TOOLBAR_H)
        .px(12.0)
        .gap(4.0)
        .center_y()
        .child(tool(p, "back", &BACK, t!("browser_back"), held && back, BrowserAsk::Back))
        .child(tool(p, "forward", &FORWARD, t!("browser_forward"), held && forward, BrowserAsk::Forward))
        .child(tool(p, "reload", &RELOAD, t!("browser_reload"), held, BrowserAsk::Reload))
        .child(el().key("address").grow(1.0).min_w(0.0).h(32.0).ml(8.0).px(12.0).radius(8.0).center_y().fill(rune::Color::WHITE.alpha(0.08)).child(field))
        .children(forget::button(p, w, held))
        .children(status.map(|status| status.ml(8.0).max_w(260.0)))
        .children(point::toggle(p, w, side.is_some()))
        .children(side.filter(|shown| !shown).map(|_| chat_toggle(p, false)))
}

/// The button that shows or hides the chat beside the page.
fn chat_toggle(p: &Pal, shown: bool) -> El {
    let label = if shown { t!("browser_chat_hide") } else { t!("browser_chat_show") };
    el().key("chat-toggle")
        .role("button")
        .label(label)
        .w(32.0)
        .h(32.0)
        .ml(4.0)
        .radius(6.0)
        .center()
        .fill(if shown { rune::Color::WHITE.alpha(0.14) } else { rune::Color::TRANSPARENT })
        .hover(rune::Color::WHITE.alpha(0.2))
        .child(icon(&CHAT, 16.0).color(p.text))
        .on_press(move |s: &mut Host| s.desk.chat_beside = Some(!shown))
}

/// The foot of the browser: what the bot does in it, the button that changes hands, and the box to write to the bot
/// when its chat is the one open.
fn foot(s: &Host, p: &Pal, w: &Watched, bot: &str, side: bool) -> El {
    let mine = s.open_bot_id() == Some(bot);
    let working = mine && s.chat.as_deref().is_some_and(|chat| s.store.live(chat).is_some());
    row()
        .key("foot")
        .w_full()
        .h(FOOT_H)
        .px(16.0)
        .gap(12.0)
        .center()
        .child(control(p, w, working))
        .children((mine && !side).then(|| note(p, w, Some(560.0))))
}

/// What the bot does in the browser, or that the person holds it.
fn status(p: &Pal, w: &Watched, working: bool) -> El {
    let view = w.view.as_ref();
    let (phase, words) = if !w.watching || view.is_some_and(|v| v.held) {
        (crate::computer::Phase::Mine, t!("browser_in_use"))
    } else if view.is_some_and(|v| v.waiting) {
        (crate::computer::Phase::Starting, t!("browser_waiting"))
    } else if let Some(tool) = view.and_then(|v| v.doing.as_deref()) {
        (crate::computer::Phase::Busy, doing_words(tool))
    } else if working {
        (crate::computer::Phase::Busy, t!("browser_working"))
    } else {
        (crate::computer::Phase::Idle, t!("browser_idle"))
    };
    row()
        .key("in-control")
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(crate::computer::dot(p, phase))
        .child(text(words).font(type_::LABEL).color(p.text).single_line())
}

/// What the bot does in the browser, or that the person holds it, with the button that changes hands.
fn control(p: &Pal, w: &Watched, working: bool) -> El {
    let view = w.view.as_ref();
    let status = status(p, w, working);
    let change = if !w.watching {
        button(p, "release", t!("browser_done"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.close_computer())
    } else if view.is_some_and(|v| v.held) {
        button(p, "give-back", t!("browser_give_back"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.browser_ask(BrowserAsk::Release))
    } else {
        let waiting = view.is_some_and(|v| v.waiting);
        button(p, "take", t!("browser_take"), Variant::Submit, None, !waiting).on_press(|s: &mut Host| s.browser_ask(BrowserAsk::Take))
    };
    row()
        .key("control")
        .h(44.0)
        .pl(14.0)
        .pr(4.0)
        .gap(12.0)
        .radius(22.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .fill(rune::Color::WHITE.alpha(0.08))
        .border(1.0, rune::Color::WHITE.alpha(0.12))
        .child(status)
        .child(change)
}

/// A box to write to the bot in its chat without leaving its browser. A message gives the browser back first: the
/// bot needs it to do what it is told.
/// The box to write to the bot, `width` points wide, or as wide as its place when none.
fn note(p: &Pal, w: &Watched, width: Option<f32>) -> El {
    let field = text_input(&w.note, type_::BODY)
        .key("browser-note-input")
        .label(t!("browser_message"))
        .color(p.text)
        .placeholder(t!("browser_message"), p.faint)
        .single_line()
        .on_edit(|s: &mut Host| &mut s.desk.watched.note)
        .on_focus_change(|s: &mut Host, focused: bool, _: &mut Tx| s.desk.watched.typing = focused)
        .on_submit(|s: &mut Host, tx: &mut Tx| {
            s.send_from_browser();
            tx.instant();
        });
    let boxed = el().key("browser-note");
    let boxed = match width {
        Some(width) => boxed.w(width),
        None => boxed.w_full(),
    };
    boxed
        .min_w(0.0)
        .shrink()
        .h(44.0)
        .px(16.0)
        .center_y()
        .radius(22.0)
        .fill(rune::Color::WHITE.alpha(0.08))
        .border(1.0, rune::Color::WHITE.alpha(0.14))
        .child(
            row()
                .key("browser-note-value")
                .w_full()
                .min_w(0.0)
                .center_y()
                .clip_rounded(0.0)
                .children(w.view.as_ref().and_then(|v| v.pointed.as_ref()).map(|part| point::chip(p, part)))
                .child(field.grow(1.0).shrink().min_w(0.0)),
        )
}

impl Host {
    /// What the server said of the bot's browser that the screen opened under `id` shows.
    pub(crate) fn browser_said(&mut self, id: u64, says: BrowserSays) {
        if !self.desk.shows(id) {
            return;
        }
        let w = &mut self.desk.watched;
        match says {
            BrowserSays::Watching => w.watching = true,
            BrowserSays::View(view) => {
                let moved = w.view.as_ref().is_none_or(|old| old.shown != view.shown || shown_url(old) != shown_url(&view));
                if (moved || !w.edited) && !w.typing {
                    w.address = TextEdit::new(shown_url(&view));
                    w.edited = false;
                }
                w.pointer.heard(self.clock, view.pointer, view.clicks);
                w.view = Some(view);
            }
            BrowserSays::Failed { error } => self.said = Some(error),
            BrowserSays::Closed => self.said = Some(t!("browser_closed").into()),
        }
    }

    /// Sends what is in the box under the browser to the bot, in its chat open beside it, as its words alone: the
    /// files and the reply waiting in the chat's own composer stay there. A card the bot waits on is answered in the
    /// chat, where it is seen: the words go to the composer, after what is written there, and the chat is shown.
    fn send_from_browser(&mut self) {
        let words = self.desk.watched.note.text.trim().to_owned();
        let Some(chat) = self.chat.clone() else { return };
        if words.is_empty() {
            return;
        }
        if self.desk.watched.watching && self.desk.watched.view.as_ref().is_some_and(|v| v.held || v.waiting) {
            self.browser_ask(BrowserAsk::Release);
        }
        self.desk.watched.note = TextEdit::new("");
        if self.store.waiting_card(&chat).is_some() {
            // What the person had begun to write there stays, with these words after it.
            let begun = self.edit.text.trim_end();
            self.edit = TextEdit::new(&if begun.is_empty() { words } else { format!("{begun}\n\n{words}") });
            self.close_computer();
            return;
        }
        if self.me.is_none() {
            self.outbox.push(crate::outbox::Unsent {
                chat,
                nonce: client::nonce(),
                words,
                files: Vec::new(),
                reply: None,
                beside: None,
                error: Some(t!("outbox_waits_for_connection").into()),
                offline: true,
            });
            self.rebuild();
            return;
        }
        let nonce = client::nonce();
        self.sent_nonce = Some(nonce.clone());
        self.chat_notes.clear(&chat);
        self.send_out(crate::outbox::Unsent { chat, nonce, words, files: Vec::new(), reply: None, beside: None, error: None, offline: false });
        self.rebuild();
    }
}

/// The address of the tab on the screen.
fn shown_url(view: &BrowserView) -> String {
    view.tabs.iter().find(|t| t.id == view.shown).map(|t| t.url.clone()).filter(|u| u != "about:blank").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bot_pointer_glides_to_a_point_and_rings_where_it_clicks() {
        let mut pointer = Pointer::default();
        pointer.heard(10.0, Some([100.0, 50.0]), 0);
        pointer.heard(11.0, Some([300.0, 250.0]), 0);
        assert_eq!(pointer.at(11.0), Some([100.0, 50.0]));
        assert_eq!(pointer.at(11.0 + GLIDE), Some([300.0, 250.0]));
        pointer.heard(11.05, Some([300.0, 250.0]), 1);
        assert_eq!(pointer.clicked_at, Some(11.0 + GLIDE));
        assert!(pointer.moving(11.0 + GLIDE + RING / 2.0));
        assert!(pointer.shown(11.0 + LINGER, false));
        assert!(!pointer.shown(11.0 + GLIDE + LINGER + 0.1, false));
        assert!(pointer.shown(100.0, true));
    }

    #[test]
    fn a_tab_is_named_by_its_title_else_its_address() {
        assert_eq!(tab_name("Example Domain", "https://example.com/"), "Example Domain");
        assert_eq!(tab_name(" ", "https://example.com/"), "https://example.com/");
        assert_eq!(tab_name("", "about:blank"), t!("browser_untitled"));
        assert_eq!(tab_name("about:blank", "about:blank"), t!("browser_untitled"));
        assert_eq!(tab_name(&"a".repeat(40), ""), format!("{}…", "a".repeat(28)));
    }

    #[test]
    fn the_browser_is_the_persons_on_a_server_that_does_not_watch() {
        let mut w = Watched::default();
        assert!(w.held());
        w.watching = true;
        assert!(!w.held());
        w.view = Some(BrowserView { held: true, ..BrowserView::default() });
        assert!(w.held());
    }
}
