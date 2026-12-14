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
}

impl Default for Watched {
    fn default() -> Self {
        Watched { watching: false, view: None, address: TextEdit::new(""), note: TextEdit::new(""), typing: false, edited: false }
    }
}

impl Watched {
    /// The person holds the browser: on a server that watches, once it said so; elsewhere from the start.
    pub(crate) fn held(&self) -> bool {
        !self.watching || self.view.as_ref().is_some_and(|v| v.held)
    }
}

static BACK: Icon = lucide("lb-arrow-left", r#"<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>"#);
static FORWARD: Icon = lucide("lb-arrow-right", r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#);
static RELOAD: Icon = lucide("lb-rotate-cw", r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>"#);
static PLUS: Icon = lucide("lb-plus", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
static CLOSE: Icon = lucide("lb-x", r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#);

const fn lucide(name: &'static str, body: &'static str) -> Icon {
    Icon { name, view: 24.0, body }
}

/// The words for the bot's browser tool running now.
fn doing_words(tool: &str) -> &'static str {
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
    let name = if !title.trim().is_empty() {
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

/// The bot's own browser filling the window.
pub(crate) fn stage(s: &Host, p: &Pal, bot: &str, window: (f32, f32)) -> El {
    let w = &s.desk.watched;
    let held = w.held();
    let ring = if held { crate::shell::hex("#f59e0b") } else { p.accent.alpha(0.6) };
    let screen = crate::computer::screen_el(s, p, bot, held, ring, (window.0, window.1 - 140.0));
    let width = s.desk.drawn.get().0;
    let mut stage = col().key("stage").items_center().gap(10.0);
    if w.watching {
        stage = stage.child(tabs(p, w, held, width)).child(toolbar(p, w, held, width));
    }
    stage = stage.child(screen).child(control(p, w, width));
    if s.open_bot_id() == Some(bot) {
        stage = stage.child(note(p, w, width));
    }
    stage
}

fn tabs(p: &Pal, w: &Watched, held: bool, width: f32) -> El {
    let Some(view) = &w.view else { return el().key("tabs").h(32.0) };
    let mut strip = row().key("tabs").w(width).h(32.0).gap(6.0).center_y();
    for tab in &view.tabs {
        let shown = tab.id == view.shown;
        let (pick, shut) = (tab.id.clone(), tab.id.clone());
        let mut chip = row()
            .key(format!("tab-{}", tab.id))
            .role("button")
            .label(tab_name(&tab.title, &tab.url))
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .min_w(0.0)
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
    let b = el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(32.0)
        .h(32.0)
        .radius(6.0)
        .center()
        .child(icon(what, 16.0).color(if live { p.text } else { p.muted.alpha(0.4) }));
    if live { b.hover(rune::Color::WHITE.alpha(0.12)).on_press(move |s: &mut Host| s.browser_ask(ask.clone())) } else { b }
}

fn toolbar(p: &Pal, w: &Watched, held: bool, width: f32) -> El {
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
            if !address.is_empty() && s.desk.watched.held() {
                s.desk.watched.edited = false;
                s.browser_ask(BrowserAsk::Open { address });
                tx.blur();
            }
        });
    let field = row().key("browser-address-value").w_full().min_w(0.0).clip_rounded(0.0).child(field.grow(1.0).shrink().min_w(0.0));
    row()
        .key("toolbar")
        .w(width)
        .h(36.0)
        .gap(4.0)
        .center_y()
        .child(tool(p, "back", &BACK, t!("browser_back"), held && back, BrowserAsk::Back))
        .child(tool(p, "forward", &FORWARD, t!("browser_forward"), held && forward, BrowserAsk::Forward))
        .child(tool(p, "reload", &RELOAD, t!("browser_reload"), held, BrowserAsk::Reload))
        .child(el().key("address").grow(1.0).min_w(0.0).h(32.0).px(10.0).radius(6.0).center_y().fill(rune::Color::WHITE.alpha(0.08)).child(field))
}

/// What the bot does in the browser, or that the person holds it, with the button that changes hands.
fn control(p: &Pal, w: &Watched, width: f32) -> El {
    let view = w.view.as_ref();
    let (phase, words) = if !w.watching || view.is_some_and(|v| v.held) {
        (crate::computer::Phase::Mine, t!("browser_in_use"))
    } else if view.is_some_and(|v| v.waiting) {
        (crate::computer::Phase::Starting, t!("browser_waiting"))
    } else if let Some(tool) = view.and_then(|v| v.doing.as_deref()) {
        (crate::computer::Phase::Busy, doing_words(tool))
    } else {
        (crate::computer::Phase::Idle, t!("browser_idle"))
    };
    let status = row()
        .key("in-control")
        .gap(6.0)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(crate::computer::dot(p, phase))
        .child(text(words).font(type_::LABEL).color(p.text).single_line());
    let change = if !w.watching {
        button(p, "release", t!("browser_done"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.close_computer())
    } else if view.is_some_and(|v| v.held) {
        button(p, "give-back", t!("browser_give_back"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.browser_ask(BrowserAsk::Release))
    } else {
        let waiting = view.is_some_and(|v| v.waiting);
        button(p, "take", t!("browser_take"), Variant::Submit, None, !waiting).on_press(|s: &mut Host| s.browser_ask(BrowserAsk::Take))
    };
    row().key("control").w(width).h(40.0).gap(12.0).center_y().child(status).child(change)
}

/// A box to write to the bot in its chat without leaving its browser. A message gives the browser back first: the
/// bot needs it to do what it is told.
fn note(p: &Pal, w: &Watched, width: f32) -> El {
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
    el().key("browser-note")
        .w(width)
        .px(12.0)
        .py(8.0)
        .radius(10.0)
        .fill(rune::Color::WHITE.alpha(0.08))
        .border(1.0, rune::Color::WHITE.alpha(0.14))
        .child(row().key("browser-note-value").w_full().min_w(0.0).clip_rounded(0.0).child(field.grow(1.0).shrink().min_w(0.0)))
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
                w.view = Some(view);
            }
            BrowserSays::Failed { error } => self.said = Some(error),
            BrowserSays::Closed => self.said = Some(t!("browser_closed").into()),
        }
    }

    /// Sends what is in the box under the browser to the bot, in its chat open beside it, as its words alone: the
    /// files and the reply waiting in the chat's own composer stay there. A card the bot waits on is answered in the
    /// chat, where it is seen: the words go to the composer and the chat is shown.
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
            self.edit = TextEdit::new(&words);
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
                error: Some(t!("outbox_waits_for_connection").into()),
                offline: true,
            });
            self.rebuild();
            return;
        }
        let nonce = client::nonce();
        self.sent_nonce = Some(nonce.clone());
        self.chat_notes.clear(&chat);
        self.send_out(crate::outbox::Unsent { chat, nonce, words, files: Vec::new(), reply: None, error: None, offline: false });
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
    fn a_tab_is_named_by_its_title_else_its_address() {
        assert_eq!(tab_name("Example Domain", "https://example.com/"), "Example Domain");
        assert_eq!(tab_name(" ", "https://example.com/"), "https://example.com/");
        assert_eq!(tab_name("", "about:blank"), t!("browser_untitled"));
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
