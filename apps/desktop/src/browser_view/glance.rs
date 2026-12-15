//! The bot's browser in its panel's card while the bot browses: a green light and what the bot does in it, and a small
//! picture of its page kept fresh about twice a second, so the person sees the bot at work without opening the
//! browser. The picture comes over a glance at the browser (`client::Api::glance_browser`), opened only while a turn
//! of the bot's uses its browser: the glance starts no browser, keeps none open, and the bot is not told the person
//! looks. Once the bot is done the glance ends, and its last picture stays in the card.
//!
//! An engine given this server's tools as three (`find_tool`, `describe_tool`, `run_tool`) names its steps
//! `run_tool`, not by the browser tool they run, so a glance is opened for those steps as well, and the server's word
//! on what the bot does in its browser lights the card.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use client::browser_view::Glanced;
use protocol::computer::BrowserSays;
use protocol::{Bot, Part, ToolStatus};
use rune::{El, col, el, icon, row, text};
use session_view::palette::Pal;

use crate::Host;
use crate::computer::{LOADER, SCREEN_H, SCREEN_W, THUMB_W};
use crate::shell::{self, MONITOR, hex};
use crate::text::t;

/// The least time between two pictures of the page.
const EVERY: Duration = Duration::from_millis(500);
/// A glance that ended is opened again for the next step the bot takes; for the step it was opened in, once more
/// after this long, as one opened while the browser was still starting is told it is closed.
const AGAIN_AFTER: Duration = Duration::from_secs(2);
const TRIES: u8 = 2;
/// The widest picture kept, in pixels: twice the card's small screen, for a sharp one on a Retina display.
const KEPT_W: u32 = 360;
/// The tool that runs this server's tools by their name, for an engine given them as three.
const RUN_TOOL: &str = "mcp__openrustbot__run_tool";

/// The glance the bot's card shows, the bot whose card was drawn last, and the bots on servers that do not watch,
/// which are not glanced at again while the app runs.
#[derive(Default)]
pub(crate) struct Glances {
    now: Option<Glance>,
    shown: Option<String>,
    no_watching: std::collections::HashSet<String>,
}

/// A glance at one bot's browser, and the last picture of its page.
pub(crate) struct Glance {
    bot: String,
    pub(crate) pixels: rune::Pixels,
    /// A picture of the page came.
    pictured: Arc<AtomicBool>,
    /// The bot's browser tool running now, as the server says, and whether it said the bot did something there since
    /// the glance was opened for this turn.
    doing: Arc<Mutex<Option<String>>>,
    busy: Arc<AtomicBool>,
    /// How the last glance ended, once it has.
    ended: Arc<Mutex<Option<Glanced>>>,
    task: Option<tokio::task::JoinHandle<()>>,
    /// When it was last opened, for which of the bot's steps, and how many times for that one.
    opened: Option<Instant>,
    step: Option<String>,
    tries: u8,
}

impl Glance {
    fn new(bot: &str) -> Self {
        Glance {
            bot: bot.to_owned(),
            pixels: rune::Pixels::new(),
            pictured: Arc::new(AtomicBool::new(false)),
            doing: Arc::new(Mutex::new(None)),
            busy: Arc::new(AtomicBool::new(false)),
            ended: Arc::new(Mutex::new(None)),
            task: None,
            opened: None,
            step: None,
            tries: 0,
        }
    }

    fn open(&self) -> bool {
        self.task.as_ref().is_some_and(|t| !t.is_finished())
    }

    fn ended(&self) -> Option<Glanced> {
        *self.ended.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Ends the glance and forgets the turn it was opened for; the last picture stays.
    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        *self.doing.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self.ended.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.busy.store(false, Ordering::Relaxed);
        (self.opened, self.step, self.tries) = (None, None, 0);
    }
}

impl Drop for Glance {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The bot's browser as its card shows it.
pub(crate) struct Seen {
    /// A turn of the bot's uses its browser now.
    pub(crate) browsing: bool,
    /// The bot's browser tool running now, by its name.
    pub(crate) doing: Option<String>,
    /// The last picture of its page, once one came.
    pub(crate) picture: Option<rune::Pixels>,
    /// A picture may still come: the server did not refuse the glance.
    pub(crate) awaited: bool,
}

/// A browser tool of this server's, by its name with no server before it; none for another server's tool, such as a
/// browser of the person's own the bot reaches through another server.
fn browser_tool(name: &str) -> Option<&str> {
    let bare = match name.strip_prefix("mcp__") {
        Some(rest) => rest.strip_prefix("openrustbot__")?,
        None => name,
    };
    bare.starts_with("browser_").then_some(bare)
}

/// A step of the bot's running now that may be in its browser: one of this server's browser tools, by its part's id
/// and its tool, or a `run_tool` of this server's, which may run one, by its part's id alone.
type Step = (String, Option<String>);

/// Whether a turn of the bot's running now has used its browser by a tool's name, and the step running in it now that
/// may be in its browser.
fn browsing(s: &Host, bot: &str) -> (bool, Option<Step>) {
    let mut used = false;
    let mut running = None;
    for turn in s.store.live_turns().filter(|t| t.bot == bot) {
        for part in &turn.parts {
            let Part::Tool { id, name, status, .. } = part else { continue };
            let tool = browser_tool(name);
            used |= tool.is_some();
            if *status == ToolStatus::Running && (tool.is_some() || name == RUN_TOOL) {
                running = Some((id.clone(), tool.map(str::to_owned)));
            }
        }
    }
    (used, running)
}

/// Whether a turn of the bot's runs now.
fn in_turn(s: &Host, bot: &str) -> bool {
    s.store.live_turns().any(|t| t.bot == bot)
}

impl Host {
    /// The bot's browser as its card shows it, while the card is drawn: a glance is opened while the bot browses.
    pub(crate) fn browser_seen(&self, bot: &str) -> Seen {
        let (used, step) = browsing(self, bot);
        self.desk.glance_shown.set(true);
        self.desk.glance.borrow_mut().shown = Some(bot.to_owned());
        if (used || step.is_some()) && self.desk.full.is_none() {
            self.glance_at(bot, step.as_ref().map(|(id, _)| id.as_str()));
        }
        let glances = self.desk.glance.borrow();
        let glance = glances.now.as_ref().filter(|g| g.bot == bot);
        let said = glance.and_then(|g| g.doing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        let browsing = used || said.is_some() || glance.is_some_and(|g| g.busy.load(Ordering::Relaxed));
        let refused = glances.no_watching.contains(bot) || glance.is_some_and(|g| g.ended() == Some(Glanced::Refused));
        Seen {
            browsing,
            doing: if browsing { said.or(step.and_then(|(_, tool)| tool)) } else { None },
            picture: glance.filter(|g| g.pictured.load(Ordering::Relaxed)).map(|g| g.pixels.clone()),
            awaited: !refused,
        }
    }

    /// Opens a glance at the bot's browser, as the bot takes `step`, unless one is open, it was opened for that step
    /// as often as it may be, or the server refused it: for this turn, or for good where the server does not watch.
    /// The last picture of the page stays meanwhile.
    fn glance_at(&self, bot: &str, step: Option<&str>) {
        let mut glances = self.desk.glance.borrow_mut();
        let Glances { now, no_watching, .. } = &mut *glances;
        if no_watching.contains(bot) {
            return;
        }
        if now.as_ref().is_none_or(|g| g.bot != bot) {
            *now = Some(Glance::new(bot));
        }
        let Some(glance) = now.as_mut() else { return };
        match glance.ended() {
            Some(Glanced::NoWatching) => {
                no_watching.insert(bot.to_owned());
                return;
            }
            Some(Glanced::Refused) => return,
            _ => {}
        }
        let same = glance.step.as_deref() == step;
        if glance.open() || (same && (glance.tries >= TRIES || glance.opened.is_some_and(|at| at.elapsed() < AGAIN_AFTER))) {
            return;
        }
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return };
        if !same {
            glance.step = step.map(str::to_owned);
            glance.tries = 0;
        }
        glance.tries += 1;
        glance.opened = Some(Instant::now());
        let (api, bot) = (self.api.clone(), bot.to_owned());
        let (pixels, pictured, doing, busy, ended) =
            (glance.pixels.clone(), glance.pictured.clone(), glance.doing.clone(), glance.busy.clone(), glance.ended.clone());
        glance.task = Some(rt.spawn(async move {
            let said = doing.clone();
            let woken = waker.clone();
            let on = move |screen: client::Screen<'_>| match screen {
                client::Screen::Jpeg(jpeg) => match image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg) {
                    Ok(picture) => {
                        let picture = picture.thumbnail(KEPT_W, KEPT_W).into_rgba8();
                        pixels.set(picture.width(), picture.height(), picture.into_raw());
                        if !pictured.swap(true, Ordering::Relaxed) {
                            woken();
                        }
                    }
                    Err(e) => eprintln!("a picture of the bot's browser could not be read: {e}"),
                },
                client::Screen::Browser(BrowserSays::View(view)) => {
                    let mut now = said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if *now != view.doing {
                        busy.fetch_or(view.doing.is_some(), Ordering::Relaxed);
                        *now = view.doing;
                        woken();
                    }
                }
                _ => {}
            };
            let how = match api.glance_browser(&bot, EVERY, on).await {
                Ok(how) => how,
                Err(e) => {
                    eprintln!("the glance at the bot's browser ended: {e:#}");
                    Glanced::Ended
                }
            };
            *doing.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            *ended.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(how);
            waker();
        }));
    }

    /// Ends the glance once its bot's card is no longer drawn, the browser fills the window, or the bot's turn is over.
    pub(crate) fn glance_sync(&self) {
        let mut glances = self.desk.glance.borrow_mut();
        let shown = glances.shown.clone();
        let Some(glance) = glances.now.as_mut() else { return };
        let gone = !self.desk.glance_shown.get() || shown.as_deref() != Some(glance.bot.as_str());
        if (self.desk.full.is_some() || gone || !in_turn(self, &glance.bot)) && (glance.task.is_some() || glance.opened.is_some()) {
            glance.stop();
        }
    }
}

/// Where the server runs no computers, the bot browses in a browser of its own on the server that nobody sees: the
/// card opens it filling the window, where the person sees it and uses it, as when a page asks for a person.
pub(crate) fn card(s: &Host, p: &Pal, bot: &Bot) -> Option<El> {
    Some(
        col()
            .key("computer")
            .w_full()
            .gap(10.0)
            .child(row().key("computer-head").w_full().h(32.0).center_y().child(text(t!("browser_title")).font(rune::TextStyle::new(14.0, 600.0)).color(p.text)))
            .child(card_row(s, p, bot)),
    )
}

/// The row that opens the bot's browser on the server filling the window. While the bot browses, a green light and
/// what it does there, and a small picture of its page as it changes; once it is done, the last
/// picture stays.
pub(crate) fn card_row(s: &Host, p: &Pal, bot: &Bot) -> El {
    let open = bot.id.clone();
    let seen = s.browser_seen(&bot.id);
    let green = hex("#10b981");
    let small = rune::TextStyle::new(13.0, 400.0);
    let status = if seen.browsing {
        let words = seen.doing.as_deref().map_or(t!("browser_working"), crate::browser_view::doing_words);
        row()
            .key("browser-doing")
            .gap(6.0)
            .center_y()
            .min_w(0.0)
            .child(el().key("dot").w(8.0).h(8.0).radius(4.0).fill(green))
            .child(text(words).font(small).color(p.text).truncate())
    } else if seen.picture.is_some() {
        text(t!("browser_idle")).font(small).color(p.muted).truncate()
    } else {
        text(t!("browser_hint")).font(small).color(p.muted).wrap()
    };
    let thumb_h = THUMB_W * SCREEN_H / SCREEN_W;
    let frame = |key: &'static str| {
        el().key(key)
            .w(THUMB_W)
            .h(thumb_h)
            .radius(8.0)
            .clip_rounded(8.0)
            .border(if seen.browsing { 1.5 } else { 1.0 }, if seen.browsing { green } else { p.border_muted })
            .fill(rune::Color::BLACK.alpha(0.08))
            .center()
    };
    let thumb = match &seen.picture {
        Some(picture) => frame("browser-thumb").child(el().key("page").w(THUMB_W).h(thumb_h).pixels(picture)),
        None if seen.browsing && seen.awaited => frame("browser-thumb").child(icon(&LOADER, 18.0).color(p.muted)),
        None => icon(&MONITOR, 18.0).color(p.muted),
    };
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
                .child(status),
        )
        .child(thumb)
        .on_press(move |s: &mut Host| s.open_browser(&open))
}

#[cfg(test)]
mod tests {
    use super::browser_tool;

    #[test]
    fn only_this_servers_browser_tools_count() {
        assert_eq!(browser_tool("browser_open"), Some("browser_open"));
        assert_eq!(browser_tool("mcp__openrustbot__browser_click"), Some("browser_click"));
        assert_eq!(browser_tool("mcp__playwright__browser_navigate"), None);
        assert_eq!(browser_tool("mcp__openrustbot__notes_write"), None);
        assert_eq!(browser_tool("web_fetch"), None);
    }
}
