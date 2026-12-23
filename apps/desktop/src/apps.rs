//! Uygulamalar: the pages the bots made that the person keeps. Each opens at the address the server gives it, which
//! opens that page and its data only; the page keeps its data on the server. Where the window can show a web page
//! (`web_pane`) it opens here, in place of the list, else in the browser. A page a bot shows in a chat comes as a card
//! with the same two things: open it, and keep it here.

use protocol::PageApp;
use rune::tok::type_;
use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::wide_page;
use crate::panels::{self, Loaded, Screen};
use crate::shell::{CHEVRON_LEFT, EXTERNAL_LINK, LAYOUT_GRID, ROTATE_CW};
use crate::text::{plural, t};
use crate::today::Tool;
use crate::ui::{Ask, YesFor};
use crate::Host;

#[derive(Default)]
pub struct Apps {
    /// Whether the list was read since the app connected.
    pub read: bool,
    pub list: Vec<PageApp>,
    /// The page shown in the window, while it is.
    pub open: Option<OpenApp>,
}

/// A page shown in the window: its name and whole address.
#[derive(Clone)]
pub struct OpenApp {
    pub name: String,
    pub url: String,
}

impl Apps {
    /// Whether the person keeps the page `id` among their apps.
    pub fn saved(&self, id: &str) -> bool {
        self.list.iter().any(|a| a.id == id)
    }
}

impl Host {
    pub(crate) fn ask_apps(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Apps(api.apps().await?.apps)) });
    }

    /// Reads the list for the page cards, saying nothing when it cannot: an older server has no apps.
    pub(crate) fn ask_apps_quietly(&self) {
        let api = self.api.clone();
        self.spawn(async move { api.apps().await.ok().map(|a| crate::Incoming::Panel(Loaded::Apps(a.apps))) });
    }

    pub(crate) fn apps_loaded(&mut self, list: Vec<PageApp>) {
        self.apps.read = true;
        self.apps.list = list;
    }

    /// Opens a page, the server's address with the page's own path: in the window on the apps page where it can show
    /// one, else in the browser.
    pub(crate) fn open_page(&mut self, link: &str, name: &str) {
        let url = format!("{}{link}", self.api.endpoint().base);
        if crate::web_pane::available()
            && let Some(origin) = crate::web_pane::origin_of(&url)
            && crate::web_pane::load(&url, &origin)
        {
            if self.screen != Screen::Tool(Tool::Apps) {
                self.open_tool(Tool::Apps);
            }
            // The view shows one thing: a file looked at in the chat gives it up.
            self.preview = None;
            self.apps.open = Some(OpenApp { name: name.to_owned(), url });
            self.rebuild();
            return;
        }
        self.open_in_browser(&url);
    }

    pub(crate) fn open_in_browser(&mut self, url: &str) {
        if let Err(e) = crate::system_open::open_link(url) {
            self.say(t!("apps_open_failed", error = e), None);
        }
    }

    /// Puts the page shown in the window away, back to the list.
    pub(crate) fn close_page(&mut self) {
        self.apps.open = None;
        crate::web_pane::close();
        self.rebuild();
    }

    /// Keeps a page shown in a chat among the person's apps.
    pub(crate) fn keep_page(&mut self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.save_app(&id).await?;
            Ok(Loaded::AppSaved(api.apps().await?.apps))
        });
    }

    fn ask_delete_app(&mut self, id: &str) {
        let Some(a) = self.apps.list.iter().find(|a| a.id == id) else { return };
        self.asking = Some(Ask::Yes {
            title: t!("apps_delete_title").into(),
            words: t!("apps_delete_words", name = a.name),
            yes: t!("apps_delete"),
            then: YesFor::DeleteApp(a.id.clone()),
        });
    }

    pub(crate) fn app_deleted(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_app(&id).await?;
            Ok(Loaded::Apps(api.apps().await?.apps))
        });
    }
}

/// Whether the page shown in the window is in sight: on the apps page, with nothing drawn over it.
pub(crate) fn page_in_sight(s: &Host) -> bool {
    s.apps.open.is_some()
        && s.screen == Screen::Tool(Tool::Apps)
        && s.asking.is_none()
        && !s.finder_open
        && !s.account_menu
        && !s.chats_menu
        && s.model_menu.is_none()
}

/// The page shown in the window: a bar with its name, and below it the place the web view is laid over.
fn open_view(p: &Pal, open: &OpenApp) -> El {
    let url = open.url.clone();
    let bar = row()
        .key("app-page-bar")
        .w_full()
        .h(crate::shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(crate::botpage::round(p, "app-page-back", &CHEVRON_LEFT, t!("apps_back")).on_press(|s: &mut Host| s.close_page()))
        .child(text(open.name.clone()).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .child(crate::botpage::round(p, "app-page-reload", &ROTATE_CW, t!("apps_reload")).on_press(|_: &mut Host| crate::web_pane::reload()))
        .child(
            crate::botpage::round(p, "app-page-browser", &EXTERNAL_LINK, t!("apps_in_browser"))
                .on_press(move |s: &mut Host| s.open_in_browser(&url)),
        );
    let place = rune::el()
        .key("app-page-place")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(p.layer1)
        .on_layout_tx(|s: &mut Host, rect, tx| {
            crate::web_pane::place(rect, s.zoom_now());
            tx.live_only();
        });
    // Like the other pages, it takes what the list leaves beside it: a full-width column would be the window's width
    // and run past its edge by the list's.
    col().key("app-page").grow(1.0).min_w(0.0).h_full().fill(p.bg_base).child(bar).child(place)
}

/// The width of an app on the grid, and of its square.
const TILE_W: f32 = 120.0;
const TILE_MARK: f32 = 76.0;

pub fn view(s: &Host, p: &Pal, header: El) -> El {
    if let Some(open) = &s.apps.open {
        return open_view(p, open);
    }
    let a = &s.apps;
    let mut sections: Vec<El> = Vec::new();
    if !a.read {
        sections.push(panels::faint(p, t!("apps_reading")));
    } else if a.list.is_empty() {
        sections.push(
            col()
                .key("apps-empty")
                .w_full()
                .px(20.0)
                .py(18.0)
                .gap(6.0)
                .radius(16.0)
                .border(1.0, p.border_muted)
                .child(text(t!("apps_none")).font(TextStyle::new(15.0, 600.0)).color(p.text))
                .child(text(t!("apps_none_hint")).color(p.muted).wrap()),
        );
    } else {
        let mut grid = row().key("apps-grid").w_full().flex_wrap().gaps(8.0, 12.0);
        for app in &a.list {
            grid = grid.child(tile(s, p, app));
        }
        sections.push(text(t!("apps_grid_hint")).font(type_::LABEL).color(p.muted).wrap());
        sections.push(grid);
    }
    wide_page(s, p, header, sections)
}

/// An app on the grid, the way the computer shows its own: a lit square in its bot's colour with the name's first
/// letter, and the name under it. A press opens it; a right click asks to delete it.
fn tile(s: &Host, p: &Pal, a: &PageApp) -> El {
    let bot = a.bot.as_deref().and_then(|id| s.store.bots().iter().find(|b| b.id == id));
    let base = bot.map(crate::shell::bot_color).unwrap_or_else(|| crate::shell::hex("#2b8152"));
    let letter = a.name.trim().chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_else(|| "?".into());
    let mut about = vec![bot.map(|b| b.name.clone()).unwrap_or_else(|| t!("apps_deleted_bot").into()), crate::routine::when_words(a.updated_at)];
    if a.kept > 0 {
        about.push(plural!("apps_kept", a.kept));
    }
    if let Some(drawn) = a.icon.as_deref().and_then(icon_pixels) {
        return tile_of(p, a, &about, el().key("app-mark").w(TILE_MARK).h(TILE_MARK).radius(TILE_MARK * 0.22).pixels(&drawn));
    }
    let mark = el()
        .key("app-mark")
        .w(TILE_MARK)
        .h(TILE_MARK)
        .radius(TILE_MARK * 0.28)
        .fill(base)
        // Lighter at the top left, as a lit tile.
        .linear_gradient(2.53, [(0.0, base.mix(Color::WHITE, 0.38)), (0.7, base)])
        .shadow(1.0, 3.0, Color::BLACK.alpha(0.18))
        .center()
        .child(text(letter).font(TextStyle::new(32.0, 600.0)).color(Color::WHITE));
    tile_of(p, a, &about, mark)
}

/// The icon its bot drew, drawn once at a size that stays sharp on any screen; none when it does not draw, so the
/// tile shows its letter instead of an empty square.
fn icon_pixels(svg: &str) -> Option<rune::Pixels> {
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    thread_local! {
        static DRAWN: std::cell::RefCell<HashMap<u64, Option<rune::Pixels>>> = Default::default();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    svg.hash(&mut h);
    let key = h.finish();
    /// Icons kept: past them they are all drawn again as asked for, since a bot that redraws its icon leaves the one
    /// before here for good.
    const KEPT: usize = 512;
    DRAWN.with_borrow_mut(|drawn| {
        if drawn.len() >= KEPT && !drawn.contains_key(&key) {
            drawn.clear();
        }
        drawn
            .entry(key)
            .or_insert_with(|| {
                let px = (TILE_MARK * 3.0) as u32;
                rune::image::svg_rgba(svg.as_bytes(), px).ok().map(|(w, h, rgba)| rune::Pixels::from_rgba(w, h, rgba))
            })
            .clone()
    })
}

fn tile_of(p: &Pal, a: &PageApp, about: &[String], mark: El) -> El {
    let (id, link, name) = (a.id.clone(), a.link.clone(), a.name.clone());
    col()
        .key(format!("app-{}", a.id))
        .role("button")
        .label(format!("{} — {}", a.name, about.join(" · ")))
        .w(TILE_W)
        .px(4.0)
        .py(12.0)
        .gap(10.0)
        .items_center()
        .radius(16.0)
        .hover(crate::shell::soft(p))
        .child(mark)
        .child(text(a.name.clone()).font(TextStyle::new(13.0, 500.0)).color(p.text).wrap().max_lines(2).align(rune::Align::Center).w_full())
        .on_press(move |s: &mut Host| s.open_page(&link, &name))
        .on_secondary_press(move |s: &mut Host, _: rune::PointerPress, _: &mut Tx| s.ask_delete_app(&id))
}

/// The card of a page a bot showed: its title, open, and keep among the apps (or that it is kept).
pub fn card(s: &Host, p: &Pal, body: El, title: &str, app: &str, link: &str) -> El {
    let kept = s.apps.saved(app);
    let (id, link, name) = (app.to_owned(), link.to_owned(), title.to_owned());
    let head = row()
        .key("page-head")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .key("page-icon")
                .w(40.0)
                .h(40.0)
                .radius(12.0)
                .fill(p.layer2)
                .center()
                .child(icon(&LAYOUT_GRID, 20.0).color(p.text)),
        )
        .child(
            col()
                .key("page-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(TextStyle::new(15.0, 500.0)).color(p.text).wrap())
                .child(text(t!("apps_card_hint")).font(type_::LABEL).color(p.muted).wrap()),
        );
    let save = if kept {
        button(p, &format!("page-saved-{app}"), t!("apps_card_saved"), Variant::GhostMuted, None, false)
    } else {
        button(p, &format!("page-save-{app}"), t!("apps_card_save"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.keep_page(id.clone()))
    };
    let foot = row()
        .key("page-foot")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(rune::spacer())
        .child(save)
        .child(button(p, &format!("page-open-{app}"), t!("apps_open"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.open_page(&link, &name)));
    body.child(head).child(foot)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_drawn_icon_becomes_a_picture_and_a_broken_one_none() {
        let drawn = super::icon_pixels("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" fill=\"#2b8152\"/></svg>");
        assert_eq!(drawn.map(|p| p.size()), Some((228, 228)));
        assert!(super::icon_pixels("<svg nope").is_none());
    }
}
