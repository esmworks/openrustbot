//! A picture or a video opened large over the whole window, instead of in the pane beside the chat: what is looked at
//! gets the room, and the arrows at its sides (← and → on the keyboard) go on to the one before and after it, so the
//! pictures of a chat are looked through without closing each. In a chat they are all its pictures and videos in the
//! order they came; in a bot's library, the ones its list shows.
//!
//! A picture is shown at once as the chat holds it, small, and sharpens when the file itself has come; it zooms and
//! moves as the ones in a reply do, and an animated one plays. A video plays with its own controls. A kind neither can
//! show (a HEIC picture, also one named as another kind) opens in the pane (`file_preview`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune::{ClipboardContent, ClipboardImage, Color, Cx, El, ImageCache, Key, KeyEvent, Pixels, Player, PlayerState, SurfaceFit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{ImageZoom, Loader, Preview, PreviewFrame};
use session_view::Film;
use session_view::palette::{Pal, kit, pal};

use crate::{Host, Incoming};
use crate::chat_media::{self, Kind};
use crate::file_preview::{self, Arrived, Source};
use crate::panels::{Loaded, Screen};
use crate::shell::{CHEVRON_LEFT, CHEVRON_RIGHT, COPY, DOWNLOAD, EXTERNAL_LINK};
use crate::text::t;

/// The longest side a picture is drawn at and the most pixels: past what a screen shows zoomed in, and within what
/// every graphics card takes as one picture.
const SIDE_MAX: u32 = 8192;
const PIXELS_MAX: u64 = 32_000_000;
/// The arrows at the sides, and their distance from the window's edge.
const ARROW: f32 = 44.0;
const ARROW_IN: f32 = 16.0;
/// The key of the chat's message box.
const PROMPT: &str = "prompt";
/// The room kept around a video: the bar under it, the name over it and the arrows beside it.
const FILM_X: f32 = ARROW + 2.0 * ARROW_IN;
const FILM_Y: f32 = 64.0;
/// How long one gone to with an arrow stays before it is fetched: those only passed on the way are not.
const PASSING: Duration = Duration::from_millis(120);

/// A picture or a video that can be gone to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub source: Source,
    pub name: String,
    pub kind: Kind,
}

impl Item {
    /// The file as one to look at, when it is a picture or a video this app shows.
    pub fn new(source: Source, name: &str) -> Option<Item> {
        Some(Item { source, name: name.to_owned(), kind: chat_media::kind(name)? })
    }
}

/// A file fetched to be looked at: where it is on this computer and, for a picture, what is drawn of it and its size.
pub struct Fetched {
    at: PathBuf,
    picture: Option<(Pixels, (u32, u32))>,
}

/// Why a file could not be looked at.
pub struct Lost {
    why: String,
    /// The server answered that a file a bot named is not there; any other failure is one to tell.
    gone: bool,
    /// The file came, but is not a picture that can be drawn here.
    unread: Option<PathBuf>,
}

enum Content {
    /// Still on its way: what the chat holds of it shows meanwhile.
    Coming,
    Picture { pixels: Pixels, size: (u32, u32), at: PathBuf },
    Film(Film),
    /// Could not be fetched or read, and why.
    Failed(String),
}

struct Open {
    set: Vec<Item>,
    at: usize,
    /// The way it was come to from the one before, 0 when it was pressed itself.
    by: isize,
    /// The message box the keyboard goes back to: the one of the chat it was opened from.
    back: &'static str,
    /// Its file on the way. Dropped with it when something else is looked at, which gives the fetch up.
    _fetch: tokio::sync::oneshot::Sender<()>,
    content: Content,
}

impl Open {
    fn item(&self) -> Option<&Item> {
        self.set.get(self.at)
    }
}

/// What the window has open under or over what is looked at.
#[derive(Clone, PartialEq)]
struct Around {
    screen: Screen,
    front: bool,
    finder: bool,
    find: bool,
}

impl Around {
    fn of(s: &Host) -> Around {
        Around { screen: s.screen.clone(), front: s.front_open(), finder: s.finder_open, find: s.find.is_open() }
    }

    /// Whether something was opened since `before`: another page, or a box, a menu or a search.
    fn opened_since(&self, before: &Around) -> bool {
        self.screen != before.screen || (self.front && !before.front) || (self.finder && !before.finder) || (self.find && !before.find)
    }
}

/// What is looked at now, if anything.
#[derive(Default)]
pub struct Viewer {
    open: Option<Open>,
    zoom: ImageZoom,
    /// What the window had open at the last frame.
    around: Option<Around>,
    /// The frames of animated pictures, made with the first picture looked at.
    moving: Option<Arc<ImageCache>>,
    /// A picture made ready for the clipboard, which takes it at the next frame.
    to_copy: Option<ClipboardContent>,
}

impl Viewer {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether what is looked at is still on its way: a check of the window waits for it.
    pub fn fetching(&self) -> bool {
        self.open.as_ref().is_some_and(|o| match &o.content {
            Content::Coming => true,
            Content::Film(film) => film.player().state() == PlayerState::Loading,
            _ => false,
        })
    }
}

/// The pictures and videos of a chat in the order it shows them. One the chat has more than once counts where it came
/// last: that is the one most likely looked at, and going on from it leads to what is around it.
pub fn of_chat(chat: &str, messages: &[protocol::ChatMessage]) -> Vec<Item> {
    let mut all: Vec<Item> = Vec::new();
    for m in messages.iter().filter(|m| m.event.is_none()) {
        let by_bot = matches!(m.author, protocol::Author::Bot { .. });
        for part in &m.parts {
            match part {
                protocol::Part::File { id, name, .. } => all.extend(Item::new(Source::Sent(id.clone()), name)),
                // Only a bot's words name files of its folders; the chat shows those under them.
                protocol::Part::Text { text } if by_bot => {
                    let named = chat_media::named_paths(text);
                    all.extend(named.iter().filter_map(|path| {
                        Item::new(Source::Named { chat: chat.to_owned(), path: path.clone() }, chat_media::file_name(path)?)
                    }));
                }
                _ => {}
            }
        }
    }
    let mut seen = HashSet::new();
    let mut kept: Vec<Item> = all.into_iter().rev().filter(|i| seen.insert(i.source.place())).collect();
    kept.reverse();
    kept
}

/// The place `by` steps from `at` among `count`, or none past either end: the arrow that leads nowhere is not shown.
fn stepped(at: usize, by: isize, count: usize) -> Option<usize> {
    at.checked_add_signed(by).filter(|to| *to < count)
}

/// The set without the one at `at`, which turned out not to be there, and the place to go on to the way `by` leads;
/// past the last one that way, back to the one it was come from. None when nothing else is left.
fn passed_over(mut set: Vec<Item>, at: usize, by: isize) -> Option<(Vec<Item>, usize)> {
    if at < set.len() {
        set.remove(at);
    }
    let to = if by < 0 { at.saturating_sub(1) } else { at };
    let last = set.len().checked_sub(1)?;
    Some((set, to.min(last)))
}

/// The box the person goes on writing in after looking at something of `chat`: the side chat's when it is the one
/// beside the main one, else the main one's.
fn back_to(chat: Option<&str>, main: Option<&str>, beside: Option<&str>) -> &'static str {
    if chat.is_some() && chat == beside && chat != main { crate::side_chat::PROMPT } else { PROMPT }
}

/// How much a picture of `w` by `h` is shrunk to be drawn, 1 when it is not.
fn shrink(w: u32, h: u32) -> f64 {
    let side = f64::from(SIDE_MAX) / f64::from(w.max(h).max(1));
    let area = (PIXELS_MAX as f64 / (f64::from(w.max(1)) * f64::from(h.max(1)))).sqrt();
    side.min(area).min(1.0)
}

async fn fetched(api: &client::Api, item: &Item, moving: Option<Arc<ImageCache>>) -> Result<Fetched, Lost> {
    let at = file_preview::fetch(api, &item.source, &item.name, false).await.map_err(|e| Lost {
        why: format!("{e:#}"),
        gone: matches!(item.source, Source::Named { .. }) && client::not_there(&e),
        unread: None,
    })?;
    if item.kind == Kind::Video {
        return Ok(Fetched { at, picture: None });
    }
    let from = at.clone();
    let read = tokio::task::spawn_blocking(move || drawn(std::fs::read(from)?, moving.as_deref())).await;
    match read.map_err(anyhow::Error::from).and_then(|drawn| drawn) {
        Ok(picture) => Ok(Fetched { at, picture: Some(picture) }),
        Err(e) => Err(Lost { why: format!("{e:#}"), gone: false, unread: Some(at) }),
    }
}

/// A picture's pixels as they are drawn, an animated one's as they move, and the size it has.
fn drawn(bytes: Vec<u8>, moving: Option<&ImageCache>) -> anyhow::Result<(Pixels, (u32, u32))> {
    if let Some(image) = moving.and_then(|cache| session_view::images::moving(cache, &bytes))
        && let Some([w, h]) = image.size()
    {
        return Ok((image.pixels().clone(), (w, h)));
    }
    let img = chat_media::upright(&bytes)?;
    let size = (img.width(), img.height());
    let k = shrink(size.0, size.1);
    let img = if k < 1.0 {
        let to = |side: u32| ((f64::from(side) * k) as u32).max(1);
        img.resize(to(size.0), to(size.1), image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Ok((Pixels::from_rgba(img.width(), img.height(), img.into_rgba8().into_raw()), size))
}

/// A picture's file as the clipboard takes it: the picture itself, and its file for a program that pastes files.
fn to_copy(at: &Path) -> anyhow::Result<ClipboardContent> {
    let bytes = std::fs::read(at)?;
    let png = if bytes.starts_with(b"\x89PNG") {
        bytes
    } else {
        let mut out = std::io::Cursor::new(Vec::new());
        chat_media::upright(&bytes)?.write_to(&mut out, image::ImageFormat::Png)?;
        out.into_inner()
    };
    let content = ClipboardContent::new("").with_files([at.to_path_buf()]);
    // One too large for the clipboard as a picture is still pasted as its file.
    Ok(match ClipboardImage::from_png(png) {
        Some(picture) => content.with_image(picture),
        None => content,
    })
}

impl Host {
    /// Opens a picture or a video over the window, with the others of the chat it is in to go on to.
    pub(crate) fn look_at(&mut self, item: Item) {
        let beside = self.side.as_ref().map(|s| s.chat.clone());
        let named = if let Source::Named { chat, .. } = &item.source { Some(chat.clone()) } else { None };
        let found = [named, self.chat.clone(), beside.clone()]
            .into_iter()
            .flatten()
            .map(|chat| (of_chat(&chat, self.store.messages(&chat)), chat))
            .find(|(set, _)| set.iter().any(|i| i.source == item.source));
        let (mut set, chat) = found.map_or_else(Default::default, |(set, chat)| (set, Some(chat)));
        // A file a bot named that is not there is not shown in the chat, so the arrows do not lead to it either.
        set.retain(|i| i.source == item.source || !self.media.unseen(&i.source));
        let back = back_to(chat.as_deref(), self.chat.as_deref(), beside.as_deref());
        self.look_from(set, item, back);
    }

    /// Opens `item` with `set` to go through; alone when it is not among them.
    pub(crate) fn look_through(&mut self, set: Vec<Item>, item: Item) {
        self.look_from(set, item, PROMPT);
    }

    fn look_from(&mut self, set: Vec<Item>, item: Item, back: &'static str) {
        let (set, at) = match set.iter().position(|i| i.source == item.source) {
            Some(at) => (set, at),
            None => (vec![item], 0),
        };
        self.media.viewer.around = Some(Around::of(self));
        self.look(set, at, 0, back);
        // The keys go to the viewer itself, so Space plays and stops a video instead of pressing its close button.
        self.focus_soon = Some(rune_kit::image_zoom::KEY.into());
    }

    fn look(&mut self, set: Vec<Item>, at: usize, by: isize, back: &'static str) {
        let Some(item) = set.get(at).cloned() else { return };
        let wake = self.waker.clone();
        let viewer = &mut self.media.viewer;
        viewer.zoom.reset();
        if viewer.moving.is_none() {
            viewer.moving = wake.map(|wake| Arc::new(ImageCache::new(wake)));
        }
        let (fetch, given_up) = tokio::sync::oneshot::channel::<()>();
        // What was shown goes first: a video left behind stops, and a file still on its way is given up.
        viewer.open = Some(Open { set, at, by, back, _fetch: fetch, content: Content::Coming });
        let (api, moving) = (self.api.clone(), viewer.moving.clone());
        self.spawn(async move {
            let fetch = async {
                if by != 0 {
                    tokio::time::sleep(PASSING).await;
                }
                fetched(&api, &item, moving).await
            };
            tokio::select! {
                came = fetch => Some(Incoming::Panel(Loaded::FilePreview(Arrived::Looked(item.source.place(), came)))),
                _ = given_up => None,
            }
        });
        self.version += 1;
    }

    fn look_on(&mut self, by: isize) {
        let Some(open) = self.media.viewer.open.take() else { return };
        match stepped(open.at, by, open.set.len()) {
            Some(to) => self.look(open.set, to, by, open.back),
            None => self.media.viewer.open = Some(open),
        }
    }

    /// The file came, or could not; one gone past meanwhile is left. A named file that is not there is passed over when
    /// an arrow led to it: the chat does not show it, and the person asked for the next one that can be seen.
    pub(crate) fn looked(&mut self, place: &str, came: Result<Fetched, Lost>) {
        let wake = self.waker.clone();
        let Some(open) = self.media.viewer.open.as_mut() else { return };
        if !matches!(open.content, Content::Coming) || open.item().is_none_or(|i| i.source.place() != place) {
            return;
        }
        if open.by != 0 && came.as_ref().is_err_and(|lost| lost.gone) {
            let (set, at, by, back) = (std::mem::take(&mut open.set), open.at, open.by, open.back);
            match passed_over(set, at, by) {
                Some((set, to)) => self.look(set, to, by, back),
                None => self.stop_looking(),
            }
            return;
        }
        // Pressed itself, one that cannot be drawn here opens where the web view reads it by what it is. One an arrow
        // led to says so instead: the person is looking through the others.
        if open.by == 0
            && let Some(item) = open.item().cloned()
            && let Err(Lost { unread: Some(at), .. }) = &came
            && self.show_beside(item.source, item.name, at.clone())
        {
            self.stop_looking();
            return;
        }
        let Some(open) = self.media.viewer.open.as_mut() else { return };
        open.content = match came {
            Ok(Fetched { at, picture: Some((pixels, size)) }) => Content::Picture { pixels, size, at },
            Ok(Fetched { at, picture: None }) => {
                let player = Player::file(at);
                // Pressing a video asks to watch it, with its sound.
                player.set_muted(false);
                if let Some(wake) = wake {
                    player.set_waker(wake);
                }
                player.play();
                Content::Film(Film::new(player))
            }
            Err(lost) => Content::Failed(lost.why),
        };
        self.version += 1;
    }

    pub(crate) fn stop_looking(&mut self) {
        if self.media.viewer.open.take().is_some() {
            self.version += 1;
        }
    }

    /// Copies a picture. A photo is made a PNG for it, which takes seconds for a large one, so not on the window's
    /// thread.
    fn copy_picture(&self, at: PathBuf) {
        self.job(async move {
            let picture = tokio::task::spawn_blocking(move || to_copy(&at)).await??;
            Ok(Loaded::FilePreview(Arrived::PictureCopied(picture)))
        });
    }

    pub(crate) fn picture_copied(&mut self, picture: ClipboardContent) {
        self.media.viewer.to_copy = Some(picture);
    }
}

/// The app goes on without its window, where nothing could stop a video left playing.
pub(crate) fn window_closed(s: &mut Host, _: &mut Tx) {
    s.stop_looking();
}

/// Moves a zoom along and a video's controls with it; whether what is drawn changed.
pub(crate) fn poll(s: &mut Host, now: f64, tx: &mut Tx) -> bool {
    if let Some(picture) = s.media.viewer.to_copy.take() {
        tx.copy_rich(picture);
    }
    if !s.media.viewer.is_open() {
        return false;
    }
    // What a shortcut or a link opened would be under it, out of sight: it makes way.
    let around = Around::of(s);
    let before = s.media.viewer.around.replace(around.clone());
    if before.is_some_and(|before| around.opened_since(&before)) {
        s.stop_looking();
        return true;
    }
    let viewer = &mut s.media.viewer;
    let Some(open) = &viewer.open else { return false };
    let film = if let Content::Film(film) = &open.content { film.poll(tx) } else { false };
    film | (viewer.zoom.gliding() && viewer.zoom.poll(now, tx))
}

fn close(s: &mut Host, _: &mut Tx) {
    s.stop_looking();
}

fn on_key(s: &mut Host, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if m.cmd || m.ctrl || m.alt || m.logo || m.shift {
        return false;
    }
    match &ev.key {
        Key::Left => s.look_on(-1),
        Key::Right => s.look_on(1),
        Key::Text(t) if t == " " => match s.media.viewer.open.as_ref().map(|o| &o.content) {
            Some(Content::Film(film)) => film.toggle(),
            _ => return false,
        },
        _ => return false,
    }
    tx.instant();
    true
}

/// A round button, filled so that it stands out on the dark around a picture and on a light picture alike.
fn button(p: &Pal, key: &str, what: &'static rune::Icon, label: &str, size: f32) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .size(size, size)
        .radius(size / 2.0)
        .center()
        .fill(p.layer2)
        .hover(p.layer3)
        .border(1.0, p.border_muted)
        .child(icon(what, size * 0.5).color(p.text))
}

/// The arrows at the sides, each while there is something that way.
fn arrows(p: &Pal, open: &Open, h: f32) -> Vec<El> {
    let arrow = |key: &str, what: &'static rune::Icon, label: &str, by: isize| {
        stepped(open.at, by, open.set.len()).map(|_| button(p, key, what, label, ARROW).on_press(move |s: &mut Host, tx: &mut Tx| {
            s.look_on(by);
            tx.instant();
        }))
    };
    let y = (h - ARROW) / 2.0;
    let before = arrow("viewer-previous", &CHEVRON_LEFT, t!("viewer_previous"), -1).map(|b| b.pin(Some(ARROW_IN), Some(y), None, None));
    let after = arrow("viewer-next", &CHEVRON_RIGHT, t!("viewer_next"), 1).map(|b| b.pin(None, Some(y), Some(ARROW_IN), None));
    before.into_iter().chain(after).collect()
}

/// Which of how many this is, beside the bar; nothing for one alone.
fn counter(p: &Pal, open: &Open) -> El {
    if open.set.len() < 2 {
        return el();
    }
    text(format!("{} / {}", open.at + 1, open.set.len())).font(TextStyle::new(13.0, 500.0).features("'tnum' 1")).color(p.text)
}

/// Copying a picture, opening the file in its own program and saving it, beside the bar.
fn tools(p: &Pal, open: &Open, item: &Item) -> El {
    let copy = if let Content::Picture { at, .. } = &open.content { Some(at.clone()) } else { None };
    let fetch = |save: bool| {
        let (source, name) = (item.source.clone(), item.name.clone());
        move |s: &mut Host| s.fetch_file(source.clone(), name.clone(), save)
    };
    row()
        .gap(4.0)
        .center_y()
        .children(copy.map(|at| {
            button(p, "viewer-copy", &COPY, opencode_i18n::t!("rune.image.copy"), 32.0).on_press(move |s: &mut Host| s.copy_picture(at.clone()))
        }))
        .child(button(p, "viewer-outside", &EXTERNAL_LINK, t!("preview_open_outside"), 32.0).on_press(fetch(false)))
        .child(button(p, "viewer-save", &DOWNLOAD, &t!("cards_save_file", name = item.name), 32.0).on_press(fetch(true)))
}

/// What stands for a file while it comes, or in place of one that cannot be shown.
fn words(p: &Pal, words: String) -> El {
    col().key("viewer-words").max_w(420.0).center().child(text(words).font(TextStyle::new(15.0, 400.0).lh(22.0)).color(p.text).wrap())
}

/// What is looked at, over the whole window; nothing while nothing is.
pub(crate) fn view(s: &Host, cx: &Cx<Host>) -> Vec<El> {
    let Some(open) = &s.media.viewer.open else { return Vec::new() };
    let Some(item) = open.item() else { return Vec::new() };
    // Always dark, whatever the window's look: a picture's own colours read best so.
    let p: &Pal = &pal(true);
    let k = &kit(p);
    let room = s.window.get();
    let picture = match &open.content {
        Content::Picture { pixels, size, .. } => Some((pixels.clone(), *size)),
        // The chat's small copy stands in for the picture, as large as the picture will about be.
        Content::Coming if item.kind == Kind::Picture => s.media.small(&item.source).map(|(px, (w, h))| {
            let k = if w.max(h) >= chat_media::KEPT_PX { 4 } else { 1 };
            (px, (w * k, h * k))
        }),
        _ => None,
    };
    let close_label = t!("preview_close");
    let shown = if let Some((pixels, (w, h))) = picture {
        let drawn = el().key("viewer-picture").role("img").label(item.name.clone()).pixels_fit(&pixels, SurfaceFit::Fill);
        Preview::new(|s: &mut Host| &mut s.media.viewer.zoom, [w as f32, h as f32], drawn)
            .labels(
                opencode_i18n::t!("ui.imagePreview.zoomOut"),
                opencode_i18n::t!("ui.imagePreview.zoomToFit"),
                opencode_i18n::t!("ui.imagePreview.zoomIn"),
                close_label,
            )
            .format_level(|n| t!("preview_percent", n = n))
            .leading(counter(p, open))
            .trailing(tools(p, open, item))
            .label(item.name.clone())
            // Closed, the keyboard is back in the message box rather than on whatever stands first in the chat.
            .focus_return(open.back)
            .on_key(on_key)
            .on_close(close)
            .build(&s.media.viewer.zoom, k, [room.w, room.h], cx.is_reduced_motion())
    } else {
        let content = match &open.content {
            Content::Film(film) if matches!(film.player().state(), PlayerState::Failed(_)) => words(p, t!("viewer_no_play").into()),
            Content::Film(film) => {
                let shape = s.media.small(&item.source).map(|(_, size)| size);
                film.view::<Host>(p, &item.name, shape, [(room.w - 2.0 * FILM_X).max(1.0), (room.h - 2.0 * FILM_Y).max(1.0)])
            }
            Content::Failed(why) => words(p, t!("main_file_open_failed", why = why)),
            _ => Loader::new().size(28.0).color(p.text).build(k),
        };
        PreviewFrame::new(content)
            .close_label(close_label)
            .leading(counter(p, open))
            .trailing(tools(p, open, item))
            .label(item.name.clone())
            .focus_return(open.back)
            .on_key(on_key)
            .on_close(close)
            .build(k)
    };
    let name = text(item.name.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate().max_w((room.w - 240.0).max(80.0));
    let title = row().key("viewer-name").pin(Some(0.0), Some(16.0), Some(0.0), None).justify_center().inert().child(name);
    let scrim = el().key("viewer-scrim").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.94));
    // The arrow keys go back to the left and on to the right, so the arrows on screen stay on those sides.
    vec![scrim, shown.child(title).children(arrows(p, open, room.h)).dir(rune::Direction::Ltr)]
}

#[cfg(test)]
#[path = "media_viewer_tests.rs"]
mod tests;
