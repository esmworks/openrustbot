//! A bot's own picture as its face. On the bot page it is picked from a file or drawn from a description with the
//! person's own key for a provider that makes pictures, shown at once and given to the bot when the page is saved, as
//! everything on the page is. Wherever a face is drawn, a bot whose avatar names a kept picture (`picture:<hash>`) shows
//! it: the picture is fetched by that name the first time it is drawn and kept for the rest of the run. A new picture
//! has a new name, so a kept one never goes stale.

use std::cell::RefCell;
use std::collections::HashMap;

use base64::Engine as _;
use rune::tok::type_;
use rune::{El, Pixels, Tx, col, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::{self, BotPanel, Loaded};
use crate::text::t;
use crate::{Host, Incoming};

/// What a bot's avatar starts with when it names a kept picture.
pub const PREFIX: &str = "picture:";
/// The side of the square a picture is sent as, which the server keeps it at too.
const SIDE: u32 = 256;

/// A picture on the bot page.
#[derive(Clone)]
pub struct PagePicture {
    /// The avatar that names it once the server keeps it; empty for one picked or drawn here and not saved yet.
    pub avatar: String,
    /// A picture picked or drawn here and not saved yet: its data URL, to send, and its pixels, to show.
    pub new: Option<(String, Pixels)>,
}

impl PagePicture {
    /// The picture the bot has, by its avatar.
    pub fn kept(avatar: &str) -> Self {
        PagePicture { avatar: avatar.to_owned(), new: None }
    }
}

/// The bot page's picture and the work of picking or drawing one.
#[derive(Default)]
pub struct Picture {
    /// The bot's own picture as its face: the one it has, or one picked or drawn here waiting for Save. It wins over
    /// the figure picked, and an emoji written wins over it.
    pub shown: Option<PagePicture>,
    /// What the picture to draw shows, in the person's words.
    pub describe: rune::TextEdit,
    /// A picture is being read from its file or drawn, so a second press does not pay for another.
    pub busy: bool,
    /// Why the last picture could not be read or drawn.
    pub said: Option<String>,
}

/// A picture that came: one fetched for the faces by the avatar that names it (none when it could not be), or one
/// picked or drawn for the page of a bot (by its id, empty for one being made) with its data URL and pixels, or why not.
pub enum Came {
    Fetched(String, Option<Pixels>),
    Made(String, Result<(String, Pixels), String>),
}

/// Whether the page has a picture to give the bot when it is saved.
pub fn waiting(f: &BotPanel) -> Option<&str> {
    f.picture.shown.as_ref().and_then(|p| p.new.as_ref()).map(|(url, _)| url.as_str())
}

/// How the page opens on a bot's avatar: the figure or shape, the emoji, the picture, and the tab where that pick is
/// shown.
pub struct Opened {
    pub face: Option<String>,
    pub emoji: String,
    pub picture: Picture,
    pub tab: usize,
}

pub fn opened(avatar: Option<&str>) -> Opened {
    let avatar = avatar.unwrap_or("").trim();
    let face = avatar.strip_prefix("object:").map(str::to_owned);
    let shown = avatar.starts_with(PREFIX).then(|| PagePicture::kept(avatar));
    let tab = match &face {
        Some(id) => usize::from(!crate::mascots::is_one(id)),
        None if shown.is_some() => 3,
        None if !avatar.is_empty() => 2,
        None => 0,
    };
    let emoji = if face.is_some() || shown.is_some() { String::new() } else { avatar.to_owned() };
    Opened { face, emoji, picture: Picture { shown, ..Default::default() }, tab }
}

// ---------------------------------------------------------------------------------------------------------------
// Pictures kept for every face drawn

enum Kept {
    Fetching,
    Ready(Pixels),
    /// Not on the server, or it could not be reached: asked again once the app is back on the server.
    Missing,
}

thread_local! {
    static KEPT: RefCell<HashMap<String, Kept>> = RefCell::new(HashMap::new());
    /// Pictures drawn and not yet asked for: the window's drawing cannot start work, so they are asked for after it.
    static WANTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The picture an avatar names, when it is here; the first time it is asked for, it is fetched.
pub fn pixels(avatar: &str) -> Option<Pixels> {
    KEPT.with(|k| {
        let mut kept = k.borrow_mut();
        match kept.get(avatar) {
            Some(Kept::Ready(px)) => Some(px.clone()),
            Some(_) => None,
            None => {
                kept.insert(avatar.to_owned(), Kept::Fetching);
                WANTED.with(|w| w.borrow_mut().push(avatar.to_owned()));
                None
            }
        }
    })
}

/// Whether a picture is still on its way.
pub fn fetching() -> bool {
    KEPT.with(|k| k.borrow().values().any(|kept| matches!(kept, Kept::Fetching)))
}

/// Keeps a picture under its avatar: one this app just gave a bot, which needs no fetching.
fn keep(avatar: &str, px: Pixels) {
    KEPT.with(|k| k.borrow_mut().insert(avatar.to_owned(), Kept::Ready(px)));
}

/// Forgets the pictures that could not be fetched, so the next drawing asks again.
pub fn forget_missing() {
    KEPT.with(|k| k.borrow_mut().retain(|_, kept| !matches!(kept, Kept::Missing)));
}

/// The window as drawn, then the pictures that drawing met for the first time asked for; each redraws its faces as it
/// comes.
pub(crate) fn drawn(s: &Host, cx: &mut rune::Cx<Host>) -> El {
    let root = crate::view(s, cx);
    fetch_wanted(s);
    root
}

/// Asks the server for the pictures the last drawing wanted.
fn fetch_wanted(s: &Host) {
    for avatar in WANTED.with(|w| std::mem::take(&mut *w.borrow_mut())) {
        let api = s.api.clone();
        s.spawn(async move {
            let hash = avatar.strip_prefix(PREFIX).unwrap_or_default().to_owned();
            let px = match api.bot_picture(&hash).await {
                Ok(Some(url)) => tokio::task::spawn_blocking(move || pixels_of(&url)).await.ok().flatten(),
                _ => None,
            };
            Some(Incoming::Panel(Loaded::Picture(Came::Fetched(avatar, px))))
        });
    }
}

impl Host {
    pub(crate) fn picture_came(&mut self, came: Came) {
        match came {
            Came::Fetched(avatar, px) => {
                KEPT.with(|k| k.borrow_mut().insert(avatar, px.map_or(Kept::Missing, Kept::Ready)));
                // The chat's faces are drawn with it too.
                self.version += 1;
            }
            Came::Made(bot, result) => self.bot_picture_made(bot, result),
        }
    }
}

/// A face that is neither a figure nor an emoji: a bot's picture, round, at `size`, with a round tint of the bot's
/// colour while it is on its way; anything else is the drawn circle.
pub fn face(avatar: Option<&str>, size: f32, color: rune::Color) -> El {
    match avatar.filter(|a| a.starts_with(PREFIX)).map(|a| (a, pixels(a))) {
        Some((_, Some(px))) => round(&px, size),
        Some((_, None)) => el().w(size).h(size).radius(size / 2.0).fill(color.alpha(0.22)),
        None => rune::icon(crate::shell::face_icon("circle"), size).color(color),
    }
}

fn round(px: &Pixels, size: f32) -> El {
    el().w(size).h(size).radius(size / 2.0).clip_rounded(size / 2.0).child(el().w(size).h(size).pixels(px))
}

// ---------------------------------------------------------------------------------------------------------------
// Making one

/// A picture file made into the small square PNG it is sent as, as a data URL, with its pixels.
fn made(bytes: &[u8]) -> anyhow::Result<(String, Pixels)> {
    let img = image::load_from_memory(bytes)?.resize_to_fill(SIDE, SIDE, image::imageops::FilterType::Lanczos3);
    let mut png = std::io::Cursor::new(vec![]);
    img.write_to(&mut png, image::ImageFormat::Png)?;
    let rgba = img.to_rgba8();
    let px = Pixels::from_rgba(rgba.width(), rgba.height(), rgba.into_raw());
    Ok((format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.into_inner())), px))
}

/// The pixels of a data URL's picture.
fn pixels_of(url: &str) -> Option<Pixels> {
    let data = url.split_once(";base64,")?.1;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(Pixels::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Why a picture could not be made or given, in the person's words: an older server keeps none.
pub(crate) fn why(e: &anyhow::Error) -> String {
    if e.is::<client::NoBotPictures>() { t!("botpage_no_images").to_owned() } else { format!("{e:#}") }
}

impl Host {
    fn pick_bot_picture(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("botpage_picture_kind"), &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            match picked {
                Ok(Some(path)) => {
                    let bot = s.bot_panel.bot.clone();
                    s.bot_panel.picture.busy = true;
                    s.bot_panel.picture.said = None;
                    s.spawn(async move {
                        let read = tokio::task::spawn_blocking(move || std::fs::read(&path).map_err(anyhow::Error::from).and_then(|b| made(&b))).await;
                        let result = match read {
                            Ok(Ok(made)) => Ok(made),
                            _ => Err(t!("botpage_picture_unreadable").to_owned()),
                        };
                        Some(Incoming::Panel(Loaded::Picture(Came::Made(bot, result))))
                    });
                }
                Ok(None) => {}
                Err(e) => s.bot_panel.picture.said = Some(t!("botpage_picture_failed", error = e)),
            }
            s.rebuild();
            tx.instant();
        });
    }

    /// Asks the server to draw the description; each drawing is paid for, so one at a time.
    fn draw_bot_picture(&mut self) {
        let f = &mut self.bot_panel;
        let description = f.picture.describe.text.trim().to_owned();
        if f.picture.busy || description.is_empty() {
            return;
        }
        f.picture.busy = true;
        f.picture.said = None;
        let (api, bot) = (self.api.clone(), f.bot.clone());
        self.spawn(async move {
            let result = match api.draw_bot_picture(&description).await {
                Ok(url) => tokio::task::spawn_blocking(move || pixels_of(&url).map(|px| (url, px))).await.ok().flatten().ok_or_else(|| t!("botpage_picture_unreadable").to_owned()),
                Err(e) => Err(why(&e)),
            };
            Some(Incoming::Panel(Loaded::Picture(Came::Made(bot, result))))
        });
    }

    /// A picture picked or drawn for the page of `bot`: it is the face shown until the page is saved or left. One
    /// that comes after the page turned to another bot is let go.
    fn bot_picture_made(&mut self, bot: String, result: Result<(String, Pixels), String>) {
        let f = &mut self.bot_panel;
        if f.bot != bot {
            return;
        }
        f.picture.busy = false;
        match result {
            Ok(new) => {
                f.picture.shown = Some(PagePicture { avatar: String::new(), new: Some(new) });
                f.emoji = rune::TextEdit::new("");
            }
            Err(why) => f.picture.said = Some(why),
        }
    }

    /// The page's picture after a save that gave it to the bot: kept here under its name, so it is not fetched.
    pub(crate) fn bot_picture_saved(&mut self, bot: &protocol::Bot) {
        let f = &mut self.bot_panel;
        let Some(avatar) = bot.avatar.as_deref().filter(|a| a.starts_with(PREFIX)) else { return };
        if let Some((_, px)) = f.picture.shown.as_ref().and_then(|p| p.new.clone()) {
            keep(avatar, px);
        }
        f.picture.shown = Some(PagePicture::kept(avatar));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The page's two tabs

/// The page's preview of a picture picked or drawn and not saved yet.
pub fn preview(f: &BotPanel, size: f32) -> Option<El> {
    if !f.emoji.text.trim().is_empty() {
        return None;
    }
    let (_, px) = f.picture.shown.as_ref()?.new.as_ref()?;
    Some(round(px, size))
}

/// What the page says under a tab: the last failure, or that a picture waits for Save.
fn status(p: &Pal, f: &BotPanel) -> Option<El> {
    if let Some(why) = &f.picture.said {
        return Some(text(why.clone()).font(type_::LABEL).color(p.danger).wrap());
    }
    waiting(f).map(|_| text(t!("botpage_picture_ready")).font(type_::LABEL).color(p.muted).wrap())
}

/// A picture from a file, made into a small square.
pub fn upload_tab(p: &Pal, f: &BotPanel) -> El {
    let label = if f.picture.busy { t!("botpage_picture_reading") } else { t!("botpage_picture_choose") };
    let pick = button(p, "picture-pick", label, Variant::Neutral, None, !f.busy && !f.picture.busy)
        .on_press(|s: &mut Host, tx: &mut Tx| s.pick_bot_picture(tx));
    col().key("upload")
        .w_full()
        .gap(10.0)
        .child(text(t!("botpage_image_resized")).font(type_::LABEL).color(p.muted).wrap())
        .child(row().key("upload-actions").gap(8.0).child(pick))
        .children(status(p, f))
}

/// A picture drawn from what the person writes, with their own key.
pub fn describe_tab(p: &Pal, f: &BotPanel) -> El {
    let field = crate::botpage::input(p, "describe", t!("botpage_tab_describe"), t!("botpage_describe_placeholder"), &f.picture.describe, true, |s| &mut s.bot_panel.picture.describe);
    let written = !f.picture.describe.text.trim().is_empty();
    let label = if f.picture.busy {
        t!("botpage_drawing")
    } else if waiting(f).is_some() {
        t!("botpage_draw_again")
    } else {
        t!("botpage_draw")
    };
    let draw = button(p, "describe-draw", label, Variant::Submit, None, written && !f.busy && !f.picture.busy).on_press(|s: &mut Host| s.draw_bot_picture());
    col().key("describe")
        .w_full()
        .gap(10.0)
        .child(panels::faint(p, t!("botpage_describe_hint")))
        .child(field)
        .child(row().key("describe-actions").gap(8.0).child(draw))
        .children(status(p, f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(w, h, image::Rgba([10, 200, 90, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picked_picture_is_sent_as_a_small_square_that_draws() {
        let (url, px) = made(&png(900, 400)).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert_eq!(px.size(), (SIDE, SIDE));
        assert_eq!(pixels_of(&url).map(|p| p.size()), Some((SIDE, SIDE)));
        assert!(made(b"not a picture").is_err());
    }

    #[test]
    fn a_picture_is_fetched_once_and_kept_once_it_came() {
        let avatar = "picture:00112233aabbccdd";
        assert!(pixels(avatar).is_none());
        assert!(pixels(avatar).is_none());
        assert_eq!(WANTED.with(|w| w.borrow().iter().filter(|a| *a == avatar).count()), 1, "asked for once while on its way");
        keep(avatar, Pixels::from_rgba(1, 1, vec![0, 0, 0, 255]));
        assert!(pixels(avatar).is_some());
    }

    #[test]
    fn one_that_could_not_be_fetched_is_asked_for_again_once_back_on_the_server() {
        let avatar = "picture:ffeeddccbbaa9988";
        let _ = pixels(avatar);
        KEPT.with(|k| k.borrow_mut().insert(avatar.to_owned(), Kept::Missing));
        WANTED.with(|w| w.borrow_mut().clear());
        assert!(pixels(avatar).is_none());
        assert!(WANTED.with(|w| w.borrow().is_empty()), "not asked again while missing");
        forget_missing();
        let _ = pixels(avatar);
        assert_eq!(WANTED.with(|w| w.borrow().len()), 1);
    }
}
