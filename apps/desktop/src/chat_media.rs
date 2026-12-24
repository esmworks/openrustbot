//! Pictures and videos in the chat as themselves, not as a file's name: a picture shown where it is, a video as its
//! first frame with a play mark, and a press opens either large over the window (`media_viewer`). Both a file sent
//! with a message and a file a bot names in its reply by the path it wrote are shown so: a bot that made a video with
//! its own commands writes where it put it, and the person should see the video, not a path to copy. Every other file
//! a reply names by its path opens in the preview from the path, which reads as a link.
//!
//! What is shown is fetched once, when it is first drawn, and kept small: a picture shrunk to the size it shows at,
//! a video's first frame alone. A named file larger than [`SHOWN_MAX`] is not brought down to be shown; it still
//! opens with a press.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use opencode_kit::model::Part;
use rune::{El, Pixels, SurfaceFit, TextStyle, col, el, icon, text};
use session_view::HOST_PART;
use session_view::palette::Pal;
use session_view::timeline::parts::REPLY_MAX;

use crate::Host;
use crate::file_preview::Source;
use crate::panels::Loaded;
use crate::text::t;

/// The part that stands for a file a reply names: the chat, then the path as the bot wrote it.
const NAMED: &str = "named:";
/// The largest named file fetched only to be shown.
const SHOWN_MAX: u64 = 25 << 20;
/// A picture's box, as wide and as tall as it may be.
const PICTURE_W: f32 = 256.0;
const PICTURE_H: f32 = 224.0;
/// A video's card, and the tallest its frame may be, so a phone recording stands tall rather than shrinking into a
/// wide box.
const VIDEO_W: f32 = 288.0;
const FRAME_H: f32 = 256.0;
/// The pixels a picture is kept at: the box at the sharpest screen's scale.
pub(crate) const KEPT_PX: u32 = 640;

/// A filled triangle: the play mark over a video's frame.
static PLAY: rune::Icon = rune::Icon {
    name: "chat-media-play",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Picture,
    Video,
}

/// A picture or a video, from its name; the kinds this app can show. Any other file stays a file.
pub fn kind(name: &str) -> Option<Kind> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Some(Kind::Picture),
        "mp4" | "mov" | "m4v" => Some(Kind::Video),
        _ => None,
    }
}

/// What is known of a file being shown.
#[derive(Clone)]
pub enum Shown {
    Fetching,
    /// The picture, or a video's first frame (none where this computer cannot read one), and its size.
    Ready { pixels: Option<Pixels>, size: Option<(u32, u32)> },
    /// Too large to bring down only to show it.
    Large,
    /// Not there, or not one the person may have.
    Missing,
}

/// The files shown in the chats, by their place: drawn with the chat, filled as they arrive.
#[derive(Default)]
pub struct ChatMedia {
    shown: RefCell<crate::shown_files::Files>,
    /// The one looked at large, over the window.
    pub(crate) viewer: crate::media_viewer::Viewer,
}

impl ChatMedia {
    /// Whether a picture or a video is still on its way: a check of the window waits for it.
    pub fn fetching(&self) -> bool {
        // A bot's picture on its way is waited for the same way.
        self.shown.borrow().fetching() || crate::botpage::picture::fetching() || self.viewer.fetching()
    }

    /// Forgets the files that could not be fetched, so the next drawing asks again: a connection that dropped while
    /// they were fetched does not leave them unshown.
    pub fn forget_missing(&self) {
        self.shown.borrow_mut().forget_missing();
        // So are the bots' pictures.
        crate::botpage::picture::forget_missing();
    }

    /// What the chat shows of a file, once it came: a picture shrunk or a video's first frame, and its size.
    pub(crate) fn small(&self, source: &Source) -> Option<(Pixels, (u32, u32))> {
        match self.get(&source.place())? {
            Shown::Ready { pixels: Some(pixels), size: Some(size) } => Some((pixels, size)),
            _ => None,
        }
    }

    /// Whether a file a bot named could not be had, so nothing of it is shown. A sent file that could not be is still
    /// in the chat, as a card that opens it.
    pub(crate) fn unseen(&self, source: &Source) -> bool {
        matches!(source, Source::Named { .. }) && matches!(self.get(&source.place()), Some(Shown::Missing))
    }

    fn get(&self, key: &str) -> Option<Shown> {
        self.shown.borrow_mut().get(key)
    }

    /// Another chat opens: what the ones before showed is not all kept.
    pub(crate) fn chat_changed(&self) {
        self.shown.borrow_mut().chat_changed();
    }
}

/// The part that stands for a file named in a reply in `chat`.
pub fn named_body(chat: &str, path: &str) -> String {
    format!("{HOST_PART}{NAMED}{chat}:{path}")
}

/// After a finished reply's words, a part for each picture or video they name, each once: drawn under them.
pub fn with_named(chat: &str, parts: Vec<Part>) -> Vec<Part> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let named: Vec<String> = match &part {
            Part::Text { text } if !text.with_str(|t| t.starts_with(HOST_PART)) => text
                .with_str(named_paths)
                .iter()
                .map(|p| plain_path(p).to_owned())
                .filter(|p| file_name(p).and_then(kind).is_some() && seen.insert(p.clone()))
                .collect(),
            _ => Vec::new(),
        };
        out.push(part);
        out.extend(named.into_iter().map(|p| Part::Text { text: named_body(chat, &p).into() }));
    }
    out
}

/// The paths of files a text names: in inline code (`` `out/kapak.png` ``) and as a link's target, each once, in the
/// order they come. A code block's lines are code, not names.
pub fn named_paths(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |path: String| {
        if !out.contains(&path) {
            out.push(path);
        }
    };
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find('`') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('`') else { break };
            let code = after[..close].trim();
            if looks_like_file(code) {
                add(code.to_owned());
            }
            rest = &after[close + 1..];
        }
        let mut rest = line;
        while let Some(at) = rest.find("](") {
            let Some((target, after)) = link_target(&rest[at + 2..]) else { break };
            if let Some(path) = linked_file(target) {
                add(path);
            }
            rest = after;
        }
    }
    out
}

/// A file's path as the server takes it. Codex links a file it made as `sandbox:/data/…/x.csv`: the word before the
/// path only says the file is on the agent's computer, where the server looks for it anyway.
fn plain_path(s: &str) -> &str {
    s.strip_prefix("sandbox:").unwrap_or(s)
}

/// A Markdown link's target, from just after its `](`, and what follows it. One between `<` and `>` may hold spaces
/// and brackets, but no other `<`; one written without them ends at the bracket, and with a space in it is no target.
fn link_target(after: &str) -> Option<(&str, &str)> {
    let marked = after.trim_start().strip_prefix('<').and_then(|inside| inside.split_once('>'));
    if let Some((target, rest)) = marked.filter(|(target, _)| !target.contains('<')) {
        return Some((target, rest));
    }
    let (target, rest) = after.split_once(')')?;
    let target = target.trim();
    Some((if target.contains(' ') { "" } else { target }, rest))
}

/// The path of the file a link's target names, as the server takes it, or none for a target that is no file. The bot
/// may escape what a link cannot hold, such as a space (`%20`), and the server looks for the name as it is.
pub fn linked_file(target: &str) -> Option<String> {
    let path = percent_encoding::percent_decode_str(target).decode_utf8().unwrap_or(target.into());
    names_file(&path).then(|| plain_path(&path).to_owned())
}

/// Whether text written as code is a file's name or path. Its name holds no space: code with one is more often a
/// command (`cat notes.txt`), where a link's target can only be the file.
pub fn looks_like_file(s: &str) -> bool {
    names_file(s) && file_name(s).is_some_and(|name| !name.contains(' '))
}

/// Whether text ends in the name of a file of a kind bots make: a web address does not, nor words with a dot in them.
fn names_file(s: &str) -> bool {
    const KINDS: &[&str] = &[
        "pdf", "md", "txt", "csv", "tsv", "json", "xls", "xlsx", "doc", "docx", "ppt", "pptx", "odt", "ods", "html", "htm",
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "zip", "mp3", "wav", "m4a", "aac", "mp4", "m4v", "mov", "webm",
    ];
    let s = plain_path(s);
    let path = s.strip_prefix("file://").unwrap_or(s);
    if path.is_empty() || path.len() > 300 || path.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '`')) {
        return false;
    }
    if !s.starts_with("file://") && path.split_once(':').is_some_and(|(scheme, _)| !scheme.contains('/')) {
        return false;
    }
    let Some(name) = file_name(path) else { return false };
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    !stem.is_empty() && KINDS.contains(&ext.to_ascii_lowercase().as_str())
}

/// The last part of a path: the file's name.
pub(crate) fn file_name(path: &str) -> Option<&str> {
    path.rsplit('/').next().filter(|n| !n.is_empty())
}

/// A reply's Markdown with a picture of the bot's folders written as a link to it: the timeline reads such a picture
/// from this computer, where it is not, and would draw it broken. The picture itself is drawn under the reply
/// ([`with_named`]) and the link opens it. A picture from the web is left as written.
pub fn rewrite_markdown(src: &str) -> Option<String> {
    let mut out = String::with_capacity(src.len());
    let mut changed = false;
    let mut rest = src;
    while let Some(at) = rest.find("![") {
        let after = &rest[at + 1..];
        let local = after.find("](").and_then(|mid| link_target(&after[mid + 2..])).and_then(|(target, _)| linked_file(target));
        out.push_str(&rest[..at]);
        if local.is_some() {
            changed = true;
        } else {
            out.push('!');
        }
        rest = after;
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// The inline code of a reply that names a file, drawn as a link to it; none while the reply is still coming.
pub fn code_links(body: &str, live: bool) -> Option<Rc<HashMap<String, Option<String>>>> {
    if live || body.starts_with(HOST_PART) || !body.contains('`') {
        return None;
    }
    let found: HashMap<String, Option<String>> = named_paths(body).into_iter().map(|p| (p, None)).collect();
    (!found.is_empty()).then(|| Rc::new(found))
}

impl Host {
    /// A press on a path in a reply: the file opens from the chat's folders in the preview.
    pub(crate) fn open_named(&mut self, path: &str) -> bool {
        let Some(chat) = self.chat.clone() else { return false };
        if !names_file(path) {
            return false;
        }
        let path = plain_path(path);
        let name = file_name(path).unwrap_or(path).to_owned();
        self.open_file(Source::Named { chat, path: path.to_owned() }, name);
        true
    }

    /// A file being shown arrived, or could not be.
    pub(crate) fn media_arrived(&mut self, key: String, shown: Shown) {
        self.media.shown.borrow_mut().insert(key, shown);
        self.version += 1;
    }

    /// What is shown of `source`, fetching it the first time it is asked for.
    fn media(&self, source: &Source, name: &str, kind: Kind) -> Shown {
        let key = source.place();
        if let Some(shown) = self.media.get(&key) {
            return shown;
        }
        self.media.shown.borrow_mut().insert(key.clone(), Shown::Fetching);
        let (api, source, name) = (self.api.clone(), source.clone(), name.to_owned());
        self.job(async move {
            let shown = match fetch(&api, &source, &name, kind).await {
                Ok(shown) => shown,
                Err(_) => Shown::Missing,
            };
            Ok(Loaded::Shown(key, shown))
        });
        Shown::Fetching
    }
}

/// Brings a file down and reads what is shown of it: a picture shrunk, a video's first frame.
async fn fetch(api: &client::Api, source: &Source, name: &str, kind: Kind) -> anyhow::Result<Shown> {
    // A sent file never changes under its id: a copy brought down before (this run or an earlier one) is used again.
    if let Source::Sent(id) = source {
        match kind {
            Kind::Picture => {
                let at = crate::cards::file_place(&source.place(), SMALL_COPY, false).ok_or_else(|| anyhow::anyhow!("no place for {name}"))?;
                if let Ok(bytes) = tokio::fs::read(&at).await {
                    match tokio::task::spawn_blocking(move || picture(&bytes)).await? {
                        Ok(shown) => return Ok(shown),
                        // A copy that does not read as a picture is brought again.
                        Err(_) => _ = tokio::fs::remove_file(&at).await,
                    }
                }
                let bytes = api.download_small(id, KEPT_PX).await?;
                // Only a copy for the next time: one that cannot be written is brought again then.
                let _ = crate::file_preview::write_whole(&at, bytes.clone()).await;
                return tokio::task::spawn_blocking(move || picture(&bytes)).await?;
            }
            Kind::Video => {
                let at = crate::cards::file_place(&source.place(), name, false).ok_or_else(|| anyhow::anyhow!("no place for {name}"))?;
                if tokio::fs::try_exists(&at).await.unwrap_or(false) {
                    let again = at.clone();
                    match tokio::task::spawn_blocking(move || first_frame(again)).await? {
                        Ok(Shown::Ready { pixels: None, .. }) | Err(_) => _ = tokio::fs::remove_file(&at).await,
                        // A copy with no frame (written by a version that could leave it half) is brought again.
                        shown => return shown,
                    }
                }
            }
        }
    }
    let bytes = match source {
        Source::Sent(id) => api.download(id).await?,
        Source::Named { chat, path } => match api.chat_file(chat, path, SHOWN_MAX).await? {
            Some(bytes) => bytes,
            None => return Ok(Shown::Large),
        },
        Source::Folder { bot, path } => api.library_file(bot, path).await?,
    };
    match kind {
        Kind::Picture => tokio::task::spawn_blocking(move || picture(&bytes)).await?,
        Kind::Video => {
            // The frame is read from a file: the copy the preview opens later.
            let at = crate::cards::file_place(&source.place(), name, false).ok_or_else(|| anyhow::anyhow!("no place for {name}"))?;
            crate::file_preview::write_whole(&at, bytes.clone()).await?;
            tokio::task::spawn_blocking(move || first_frame(at)).await?
        }
    }
}

/// The name a sent picture's small copy is kept under, beside where the file itself goes when it is opened.
const SMALL_COPY: &str = ".shown-small";

/// A picture read and turned as its camera noted it was held: a phone writes the picture lying down and says so.
pub(crate) fn upright(bytes: &[u8]) -> anyhow::Result<image::DynamicImage> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    // What `decode` checks first, and `from_decoder` does not: a small file can say it is a picture larger than memory.
    let mut limits = image::Limits::default();
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    let turn = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(turn);
    Ok(img)
}

/// A picture's pixels, shrunk to the size it is shown at.
fn picture(bytes: &[u8]) -> anyhow::Result<Shown> {
    let img = upright(bytes)?;
    let img = if img.width().max(img.height()) > KEPT_PX { img.thumbnail(KEPT_PX, KEPT_PX) } else { img };
    let (w, h) = (img.width(), img.height());
    Ok(Shown::Ready { pixels: Some(Pixels::from_rgba(w, h, img.into_rgba8().into_raw())), size: Some((w, h)) })
}

/// A video's first frame, by the system's own decoder; where there is none (Linux), the tile shows without one.
fn first_frame(at: std::path::PathBuf) -> anyhow::Result<Shown> {
    let frames = rune::Thumbnails::request(at).at(0.0).max_size(KEPT_PX).start();
    frames.wait();
    let frame = frames.frame(0).filter(|f| f.is_ready() && f.error().is_none());
    Ok(Shown::Ready { pixels: frame.map(|f| f.pixels().clone()), size: frame.and_then(|f| f.size()) })
}

/// Draws a part made by [`named_body`]: the picture or the video a reply names, or nothing while it cannot be shown.
pub fn part(s: &Host, p: &Pal, body: &str) -> Option<El> {
    let (chat, path) = body.strip_prefix(HOST_PART)?.strip_prefix(NAMED)?.split_once(':')?;
    let name = file_name(path)?;
    let kind = kind(name)?;
    let source = Source::Named { chat: chat.to_owned(), path: path.to_owned() };
    let shown = s.media(&source, name, kind);
    Some(match (kind, shown) {
        (_, Shown::Missing) | (Kind::Picture, Shown::Large) => el().key(format!("named-{path}")),
        (Kind::Picture, shown) => picture_el(p, source, name, &shown),
        (Kind::Video, shown) => video_el(p, source, name, None, &shown),
    })
}

/// A picture a card names by its path in `chat`'s folders (an item's picture): its pixels once they came, none while
/// they come or when it is not a picture that can be shown.
pub(crate) fn named_picture(s: &Host, chat: &str, path: &str) -> Option<Pixels> {
    let name = file_name(path)?;
    if kind(name)? != Kind::Picture {
        return None;
    }
    match s.media(&Source::Named { chat: chat.to_owned(), path: path.to_owned() }, name, Kind::Picture) {
        Shown::Ready { pixels, .. } => pixels,
        _ => None,
    }
}

/// A file sent with a message, when it is a picture or a video: drawn as itself instead of as a file's card.
pub fn sent(s: &Host, p: &Pal, id: &str, name: &str, size: u64) -> Option<El> {
    let kind = kind(name)?;
    let source = Source::Sent(id.to_owned());
    let shown = s.media(&source, name, kind);
    match (kind, shown) {
        (_, Shown::Missing | Shown::Large) => None,
        (Kind::Picture, shown) => Some(picture_el(p, source, name, &shown)),
        (Kind::Video, shown) => Some(video_el(p, source, name, Some(size), &shown)),
    }
}

/// `size` fitted in a box of `w` by `h`, keeping its shape; the box itself while the size is not known.
fn fitted(size: Option<(u32, u32)>, w: f32, h: f32) -> (f32, f32) {
    match size {
        Some((sw, sh)) if sw > 0 && sh > 0 => {
            let scale = (w / sw as f32).min(h / sh as f32).min(1.0);
            ((sw as f32 * scale).round().max(48.0), (sh as f32 * scale).round().max(48.0))
        }
        _ => (w, h * 0.7),
    }
}

/// A picture: as large as its box lets it be, rounded, and opened large with a press.
fn picture_el(p: &Pal, source: Source, name: &str, shown: &Shown) -> El {
    let (pixels, size) = match shown {
        Shown::Ready { pixels, size } => (pixels.clone(), *size),
        _ => (None, None),
    };
    let (w, h) = fitted(size, PICTURE_W, PICTURE_H);
    let open_name = name.to_owned();
    let mut picture = el()
        .key(format!("picture-{}", source.place()))
        .role("button")
        .label(t!("cards_open_file", name = name))
        .w(w)
        .h(h)
        .max_w(REPLY_MAX)
        .radius(16.0)
        .clip_rounded(16.0)
        .border(1.0, p.border)
        .fill(p.layer2)
        .on_press(move |s: &mut Host| s.open_file(source.clone(), open_name.clone()));
    if let Some(px) = &pixels {
        picture = picture.pixels_fit(px, SurfaceFit::Fill);
    }
    picture
}

/// A video: its name over its first frame with a play mark; a press on either opens it large, where the player has
/// room for its controls and the picture both.
fn video_el(p: &Pal, source: Source, name: &str, size: Option<u64>, shown: &Shown) -> El {
    let (pixels, frame_size) = match shown {
        Shown::Ready { pixels, size } => (pixels.clone(), *size),
        _ => (None, None),
    };
    let inner = VIDEO_W - 16.0;
    let fh = match frame_size {
        Some(_) => fitted(frame_size, inner, FRAME_H).1,
        None => (inner * 9.0 / 16.0).round(),
    };
    let caption = match size {
        Some(size) => format!("{name} · {}", crate::cards::file_size(size)),
        None => name.to_owned(),
    };
    let label = t!("cards_open_file", name = name);
    let (open_source, open_name) = (source.clone(), name.to_owned());
    // The frame keeps its shape on black, with the play mark over it.
    let mut frame = el().w(inner).h(fh).radius(12.0).clip_rounded(12.0).fill(rune::Color::BLACK).center();
    if let Some(px) = &pixels {
        frame = frame.pixels_fit(px, SurfaceFit::Fit);
    }
    let frame = frame.child(
        el().w(48.0).h(48.0).radius(24.0).fill(rune::Color::BLACK.alpha(0.6)).center().child(icon(&PLAY, 20.0).color(rune::Color::WHITE)),
    );
    col()
        .key(format!("video-{}", source.place()))
        .role("button")
        .label(label)
        .w(VIDEO_W)
        .max_w(REPLY_MAX)
        .padding(8.0)
        .gap(6.0)
        .radius(16.0)
        .border(1.0, p.border)
        .fill(p.layer1)
        .hover(p.hover)
        .child(text(caption).font(TextStyle::new(12.0, 400.0)).color(p.muted).truncate().px(4.0))
        .child(frame)
        .on_press(move |s: &mut Host| s.open_file(open_source.clone(), open_name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_names_files_in_its_code_and_links_but_not_in_a_code_block() {
        let text = "Dosya ortak klasörde: `/data/shared/p/esmworks-sosyal/video-2026-12-13.mp4`\n\
                    Kapak: [kapak](out/kapak.png), metin `notes.txt`, komut `ls -la`, adres `https://x.example/a.png`.\n\
                    ```\ncat `x.png`\n```\nYine `out/kapak.png`.";
        assert_eq!(named_paths(text), ["/data/shared/p/esmworks-sosyal/video-2026-12-13.mp4", "notes.txt", "out/kapak.png"]);
    }

    #[test]
    fn a_finished_reply_shows_each_picture_and_video_it_names_once_after_its_words() {
        let words = Part::Text { text: "`a.mp4` ve `b.png`, yine `a.mp4`, ve `c.pdf`".into() };
        let parts = with_named("c1", vec![words.clone()]);
        let bodies: Vec<String> = parts.iter().map(|p| if let Part::Text { text } = p { text.as_cow().into_owned() } else { String::new() }).collect();
        assert_eq!(bodies[1..], [named_body("c1", "a.mp4"), named_body("c1", "b.png")]);
    }

    #[test]
    fn a_file_linked_as_in_the_agents_sandbox_is_the_file_at_that_path() {
        assert!(looks_like_file("sandbox:/data/group-workspaces/c-1/tablo.csv"));
        assert_eq!(plain_path("sandbox:/data/group-workspaces/c-1/tablo.csv"), "/data/group-workspaces/c-1/tablo.csv");
        for other in ["sandbox:https://x.example/a.png", "sandbox:javascript:x.html", "sandbox:", "other:/data/x.csv"] {
            assert!(!looks_like_file(other), "{other}");
        }
        // The same picture named both ways is drawn once, asked for by its path alone.
        let words = Part::Text { text: "[kapak](sandbox:/data/k.png), `/data/k.png`".into() };
        let parts = with_named("c1", vec![words]);
        let bodies: Vec<String> = parts.iter().skip(1).map(|p| if let Part::Text { text } = p { text.as_cow().into_owned() } else { String::new() }).collect();
        assert_eq!(bodies, [named_body("c1", "/data/k.png")]);
    }

    #[test]
    fn a_link_opens_a_file_whose_name_has_spaces_however_the_bot_wrote_them() {
        let path = "/data/bots/b-1/3E Mevzuat Kural Defteri.md";
        for target in [path, "/data/bots/b-1/3E%20Mevzuat%20Kural%20Defteri.md", "sandbox:/data/bots/b-1/3E Mevzuat Kural Defteri.md"] {
            assert_eq!(linked_file(target).as_deref(), Some(path), "{target}");
        }
        assert_eq!(linked_file("/data/50%.csv").as_deref(), Some("/data/50%.csv"));
        assert_eq!(linked_file("/data/%C3%A7izelge.csv").as_deref(), Some("/data/çizelge.csv"));
        for other in ["https://x.example/a%20b.pdf", "javascript%3Ax.html", "a%0Ab.md", "/data/out/", ""] {
            assert_eq!(linked_file(other), None, "{other}");
        }
        // Code with a space in its name is a command, not a file.
        assert!(!looks_like_file("cat notes.txt"));
    }

    #[test]
    fn a_picture_whose_name_has_spaces_or_brackets_is_shown_from_its_link() {
        assert_eq!(
            named_paths("[a](<out/yeni kapak (1).png>), [b](out/yeni%20kapak.png), [c](not a link.png)"),
            ["out/yeni kapak (1).png", "out/yeni kapak.png"]
        );
        // A `<` never closed ends with its own link, not with the line.
        assert_eq!(named_paths("[a](<b) ve [kapak](out/k.png)"), ["out/k.png"]);
        assert_eq!(named_paths("[a](<b) ve [kapak](<out/k.png>)"), ["out/k.png"]);
        assert_eq!(rewrite_markdown("![k](<out/yeni kapak (1).png>)").as_deref(), Some("[k](<out/yeni kapak (1).png>)"));
    }

    #[test]
    fn a_picture_of_the_bots_folders_is_written_as_a_link_and_one_from_the_web_as_it_was() {
        assert_eq!(rewrite_markdown("Kapak:\n\n![kapak](/data/shared/p/k.png) bitti").as_deref(), Some("Kapak:\n\n[kapak](/data/shared/p/k.png) bitti"));
        assert_eq!(rewrite_markdown("![logo](https://x.example/logo.png) and a!"), None);
        assert_eq!(rewrite_markdown("nothing here"), None);
    }

    #[test]
    fn a_shown_kind_comes_from_the_name() {
        assert_eq!(kind("KAPAK.PNG"), Some(Kind::Picture));
        assert_eq!(kind("klip.mov"), Some(Kind::Video));
        assert_eq!(kind("rapor.pdf"), None);
        assert!(looks_like_file("file:///data/x.png"));
        assert!(!looks_like_file("http://x.example/a.png"));
        assert!(!looks_like_file("v1.2"));
    }

    #[test]
    fn a_frame_keeps_its_shape_inside_its_box() {
        assert_eq!(fitted(Some((1920, 1080)), 272.0, 256.0), (272.0, 153.0));
        assert_eq!(fitted(Some((1080, 1920)), 272.0, 256.0), (144.0, 256.0));
        assert_eq!(fitted(Some((100, 50)), 256.0, 224.0), (100.0, 50.0));
    }

    #[test]
    fn a_picture_said_to_be_larger_than_memory_is_refused_before_it_is_read() {
        // A BMP's header alone: 30000 by 30000 pixels of 24 bits, with none of them there.
        let mut bmp = b"BM".to_vec();
        for n in [54u32, 0, 54, 40, 30_000, 30_000] {
            bmp.extend(n.to_le_bytes());
        }
        bmp.extend([1, 0, 24, 0]);
        bmp.extend([0; 24]);
        let refused = upright(&bmp).unwrap_err();
        assert!(matches!(refused.downcast_ref(), Some(image::ImageError::Limits(_))), "{refused:#}");
    }

    #[test]
    fn only_a_named_file_that_could_not_be_had_is_out_of_sight() {
        let media = ChatMedia::default();
        let (sent, named) = (Source::Sent("f1".into()), Source::Named { chat: "c1".into(), path: "out/a.png".into() });
        for source in [&sent, &named] {
            media.shown.borrow_mut().insert(source.place(), Shown::Missing);
        }
        assert!(media.unseen(&named));
        assert!(!media.unseen(&sent), "its card still opens it");
    }
}
