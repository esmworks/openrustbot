//! The library tab of a bot's panel: the files and pages of this person's chats with the bot and the files of the
//! bot's folder they may see, newest first, so one is found again without scrolling back. It is read from the server when the tab is opened and when another bot's
//! chat comes up with it open; a server too old to have it shows an empty library rather than an error. A row opens
//! its file in the chat's preview, or its page where pages open; a file also has a button that saves it.
//!
//! The icons are Lucide's (ISC): see `THIRD_PARTY_NOTICES.md`.

use crate::file_preview::Source;
use crate::media_viewer::Item;
use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, shell};
use protocol::{Library, LibraryFolder, LibraryItem, LibraryKind};
use std::collections::BTreeMap;
use rune::tok::type_;
use rune::{El, Icon, TextEdit, TextStyle, col, el, icon, row, text, text_input};
use session_view::palette::Pal;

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

lucide!(
    IMAGE,
    "lb-image",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>"#
);
lucide!(
    GLOBE,
    "lb-globe",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>"#
);

/// Rows shown before "show more".
const FIRST: usize = 5;
const DAY_MS: i64 = 86_400_000;

/// Which entries the library shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Pages,
    /// Pictures, sound and video.
    Media,
    /// Every other file.
    Files,
}

const FILTERS: [Filter; 4] = [Filter::All, Filter::Pages, Filter::Media, Filter::Files];

impl Filter {
    fn words(self) -> &'static str {
        match self {
            Filter::All => t!("library_all"),
            Filter::Pages => t!("library_pages"),
            Filter::Media => t!("library_media"),
            Filter::Files => t!("library_files"),
        }
    }

    fn takes(self, item: &LibraryItem) -> bool {
        match self {
            Filter::All => true,
            Filter::Pages => item.kind == LibraryKind::Page,
            Filter::Media => is_file(item) && is_media(item),
            Filter::Files => is_file(item) && !is_media(item),
        }
    }
}

/// A file sent in a chat or one of the bot's folder.
fn is_file(item: &LibraryItem) -> bool {
    matches!(item.kind, LibraryKind::File | LibraryKind::Folder)
}

/// Where an entry's file is on the server.
fn source(bot: &str, item: &LibraryItem) -> Option<Source> {
    let f = item.file.as_ref()?;
    match item.kind {
        LibraryKind::File => Some(Source::Sent(f.id.clone())),
        LibraryKind::Folder => Some(Source::Folder { bot: bot.to_owned(), path: f.id.clone() }),
        _ => None,
    }
}

fn is_media(item: &LibraryItem) -> bool {
    item.file.as_ref().is_some_and(|f| ["image/", "audio/", "video/"].iter().any(|k| f.mime.starts_with(k)))
}

/// The entries the list has: those of the chosen kind that a search finds in every folder, or without one those of the
/// folder looked into.
fn listed(shelf: &Shelf) -> impl Iterator<Item = &LibraryItem> {
    let find = shelf.find.text.trim().to_lowercase();
    let here = move |i: &LibraryItem| if find.is_empty() { crate::library_folders::here(shelf, i) } else { found_by(i, &find) };
    shelf.items.iter().flatten().filter(move |i| shelf.filter.takes(i) && here(i))
}

/// The library as this window holds it.
#[derive(Default)]
pub struct Shelf {
    /// The bot whose library was last asked for.
    bot: Option<String>,
    /// Its entries, once read.
    pub(crate) items: Option<Vec<LibraryItem>>,
    /// The person's folders of it, and the folder each placed entry is in (by its key).
    pub(crate) folders: Vec<LibraryFolder>,
    pub(crate) placement: BTreeMap<String, String>,
    /// The folder looked into; none for the top.
    pub(crate) open: Option<String>,
    /// An entry or a folder whose new place is being chosen.
    pub(crate) moving: Option<crate::library_folders::Moving>,
    pub filter: Filter,
    pub find: TextEdit,
    /// Every entry is shown, not only the first few.
    pub more: bool,
}

impl Host {
    /// Reads the bot's library afresh, keeping what is shown until the answer comes.
    pub(crate) fn load_library(&mut self, bot: String) {
        if self.shelf.bot.as_deref() != Some(bot.as_str()) {
            self.shelf = Shelf { bot: Some(bot.clone()), ..Default::default() };
        }
        let api = self.api.clone();
        self.job(async move {
            // A server without a library has none to show, which is not worth a line at the top of the window.
            let library = api.library(&bot).await.unwrap_or_default();
            Ok(Loaded::Library(bot, library))
        });
    }

    pub(crate) fn library_loaded(&mut self, bot: String, library: Library) {
        if self.shelf.bot.as_deref() == Some(bot.as_str()) {
            let shelf = &mut self.shelf;
            shelf.items = Some(library.items);
            shelf.folders = library.folders;
            shelf.placement = library.placement;
            // A folder deleted (here or on another device) is left for the top.
            if shelf.open.as_ref().is_some_and(|o| !shelf.folders.iter().any(|f| &f.id == o)) {
                shelf.open = None;
            }
        }
    }

    /// Opens the panel on its activity or its library, kept for the next start; the library is read again.
    /// Whether the panel shows the library: chosen by the person, and all a guest has there.
    pub(crate) fn library_shown(&self) -> bool {
        self.prefs.library || self.is_guest()
    }

    pub(crate) fn show_library(&mut self, on: bool) {
        if self.prefs.library != on {
            self.prefs.library = on;
            self.save_prefs();
        }
        if let Some(bot) = self.open_bot_id().filter(|_| on).map(str::to_owned) {
            self.load_library(bot);
        }
    }

    fn open_library_item(&mut self, bot: &str, item: &LibraryItem) {
        if let Some(from) = source(bot, item) {
            match Item::new(from.clone(), &item.name) {
                // A picture or a video opens with the others the list shows to go on to.
                Some(looked) => {
                    let set = listed(&self.shelf).filter_map(|i| Item::new(source(bot, i)?, &i.name)).collect();
                    self.look_through(set, looked);
                }
                None => self.open_file(from, item.name.clone()),
            }
        } else if let Some(link) = &item.link {
            self.open_page(link, &item.name);
        }
    }
}

/// The library tab's body: a search, the filters, then the entries under when they came.
pub fn view(s: &Host, p: &Pal, bot: &str) -> El {
    let shelf = &s.shelf;
    let search = row()
        .key("library-find")
        .w_full()
        .h(40.0)
        .px(14.0)
        .gap(8.0)
        .radius(12.0)
        .center_y()
        .fill(p.bg_base)
        .border(1.0, p.border_muted)
        .child(icon(&shell::SEARCH, 16.0).color(p.muted))
        .child(
            text_input(&shelf.find, type_::BODY)
                .key("library-find-input")
                .label(t!("library_find"))
                .single_line()
                .color(p.text)
                .placeholder(t!("library_find"), p.faint)
                .on_edit(|s: &mut Host| &mut s.shelf.find)
                .grow(1.0),
        );
    let mut chips = row().key("library-filters").w_full().flex_wrap().gaps(6.0, 6.0);
    for f in FILTERS {
        let on = shelf.filter == f;
        chips = chips.child(
            el().key(format!("library-filter-{f:?}"))
                .role("button")
                .label(f.words())
                .h(32.0)
                .px(12.0)
                .radius(10.0)
                .center()
                .fill(if on { p.text } else { shell::soft(p) })
                .hover(if on { p.text } else { p.layer2 })
                .child(text(f.words()).font(TextStyle::new(14.0, 500.0)).color(if on { p.bg_base } else { p.text }))
                .on_press(move |s: &mut Host| {
                    s.shelf.filter = f;
                    s.shelf.more = false;
                }),
        );
    }
    let mut body = col().key("library").w_full().gap(12.0).child(search).child(chips);
    let Some(items) = shelf.items.as_ref().filter(|_| shelf.bot.as_deref() == Some(bot)) else {
        return body.child(faint(p, t!("shell_reading")));
    };
    let find = shelf.find.text.trim().to_lowercase();
    // A search looks through every folder; otherwise the folder looked into shows its own folders and entries.
    let browsing = find.is_empty();
    if browsing {
        body = body.children(crate::library_folders::bar(s, p, bot));
    } else {
        // An entry found by a search is moved from here too.
        body = body.children(crate::library_folders::picker(s, p, bot));
    }
    let shown: Vec<&LibraryItem> = listed(shelf).collect();
    let inner = if browsing { crate::library_folders::rows(s, p, bot) } else { Vec::new() };
    if items.is_empty() && shelf.folders.is_empty() {
        return body.child(faint(p, t!("library_none")));
    }
    if shown.is_empty() && inner.is_empty() {
        return body.child(faint(p, if browsing && shelf.open.is_some() { t!("library_folder_empty") } else { t!("library_no_match") }));
    }
    if shown.is_empty() {
        return body.child(col().key("library-list").w_full().py(6.0).radius(16.0).fill(shell::soft(p)).children(inner));
    }
    let cut = if shelf.more { shown.len() } else { shown.len().min(FIRST) };
    let mut list = col().key("library-list").w_full().py(6.0).radius(16.0).fill(shell::soft(p)).children(inner);
    let mut heading = None;
    for item in shown.iter().take(cut) {
        let when = when_heading(item.at, s.now_ms);
        if heading != Some(when) {
            heading = Some(when);
            list = list.child(
                el().key(format!("library-when-{when}")).w_full().px(16.0).pt(10.0).pb(4.0).child(
                    text(when).font(type_::LABEL).color(p.muted),
                ),
            );
        }
        list = list.child(entry(s, p, bot, item));
    }
    if cut < shown.len() {
        list = list.child(
            el().key("library-more")
                .role("button")
                .label(t!("library_more"))
                .w_full()
                .h(40.0)
                .center()
                .child(text(t!("library_more")).font(TextStyle::new(14.0, 500.0)).color(p.muted))
                .on_press(|s: &mut Host| s.shelf.more = true),
        );
    }
    body = body.child(list);
    body
}

/// One entry: what it is, its name, and a line with how large it is or that it is a page, and when.
fn entry(s: &Host, p: &Pal, bot: &str, item: &LibraryItem) -> El {
    let glyph = match item.kind {
        LibraryKind::Page => &GLOBE,
        _ if item.file.as_ref().is_some_and(|f| f.mime.starts_with("image/")) => &IMAGE,
        _ => &shell::FILE,
    };
    let what = match &item.file {
        Some(f) => crate::cards::file_size(f.size),
        None => t!("library_page").to_owned(),
    };
    let by = if item.by_bot { None } else { Some(t!("library_by_you").to_owned()) };
    let key = item.key();
    // Found by a search, an entry in a folder says which.
    let sorted = (!s.shelf.find.text.trim().is_empty()).then(|| crate::library_folders::folder_name(&s.shelf, &key)).flatten();
    let line = [Some(what), Some(shell::short_time(item.at, s.now_ms)), by, folder_of(item), sorted].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let move_it = crate::library_folders::move_button(s, p, &key);
    let (opened, opened_in) = (item.clone(), bot.to_owned());
    let save = source(bot, item).map(|from| (from, item.name.clone()));
    row()
        .key(format!("library-{key}"))
        .w_full()
        .px(8.0)
        .center_y()
        .child(
            row()
                .key("library-open")
                .role("button")
                .label(t!("library_open", name = item.name))
                .grow(1.0)
                .min_w(0.0)
                .py(8.0)
                .px(8.0)
                .gap(12.0)
                .radius(12.0)
                .center_y()
                .hover(p.layer2)
                .child(el().key("library-glyph").w(32.0).h(32.0).radius(10.0).center().fill(p.bg_base).child(icon(glyph, 16.0).color(p.muted)))
                .child(
                    col()
                        .key("library-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(item.name.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                        .child(text(line).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate()),
                )
                .on_press(move |s: &mut Host| s.open_library_item(&opened_in, &opened)),
        )
        .children(save.map(|(from, name)| {
            let label = t!("library_save", name = name);
            el().key("library-save")
                .role("button")
                .label(label)
                .w(32.0)
                .h(32.0)
                .radius(16.0)
                .center()
                .hover(p.layer2)
                .child(icon(&shell::DOWNLOAD, 16.0).color(p.muted))
                .on_press(move |s: &mut Host| s.fetch_file(from.clone(), name.clone(), true))
        }))
        .children(move_it)
}

/// For a file of the bot's folder, the folder it is in, from the chat's own folder down: many files share a name.
fn folder_of(item: &LibraryItem) -> Option<String> {
    let path = item.file.as_ref().filter(|_| item.kind == LibraryKind::Folder)?.id.as_str();
    let (dir, _) = path.rsplit_once('/')?;
    let dir = match dir.split('/').collect::<Vec<_>>().as_slice() {
        ["threads", _] => return None,
        ["threads", _, rest @ ..] => rest.join("/"),
        _ => dir.to_owned(),
    };
    Some(dir)
}

/// What a search looks through: the name, and for a file of the bot's folder its path.
fn found_by(item: &LibraryItem, words: &str) -> bool {
    let path = item.file.as_ref().filter(|_| item.kind == LibraryKind::Folder).map(|f| f.id.as_str()).unwrap_or("");
    item.name.to_lowercase().contains(words) || path.to_lowercase().contains(words)
}

/// The heading an entry goes under: today, the last seven days, or before.
fn when_heading(at: i64, now: i64) -> &'static str {
    let (t, n) = (rune::LocalTime::at(at), rune::LocalTime::at(now));
    if (t.year, t.month, t.day) == (n.year, n.month, n.day) {
        t!("library_today")
    } else if now - at < 7 * DAY_MS {
        t!("library_week")
    } else {
        t!("library_older")
    }
}

fn faint(p: &Pal, words: &str) -> El {
    col().key("library-faint").w_full().px(16.0).py(12.0).radius(16.0).fill(shell::soft(p)).child(
        text(words.to_owned()).font(TextStyle::new(14.0, 400.0)).color(p.muted).wrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::FileInfo;

    fn file(name: &str, mime: &str) -> LibraryItem {
        LibraryItem {
            kind: LibraryKind::File,
            name: name.into(),
            by_bot: false,
            chat: Some("c".into()),
            at: 0,
            file: Some(FileInfo { id: name.into(), name: name.into(), mime: mime.into(), size: 1 }),
            link: None,
        }
    }

    #[test]
    fn the_filters_part_pages_media_and_other_files() {
        let page = LibraryItem { kind: LibraryKind::Page, file: None, link: Some("/a/".into()), ..file("Rapor", "") };
        let (picture, song, sheet) = (file("a.png", "image/png"), file("b.mp3", "audio/mpeg"), file("c.csv", "text/csv"));
        let kept = LibraryItem { kind: LibraryKind::Folder, ..file("d.jpg", "image/jpeg") };
        let all = [&page, &picture, &song, &sheet, &kept];
        let names = |f: Filter| all.iter().filter(|i| f.takes(i)).map(|i| i.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(Filter::All), ["Rapor", "a.png", "b.mp3", "c.csv", "d.jpg"]);
        assert_eq!(names(Filter::Pages), ["Rapor"]);
        assert_eq!(names(Filter::Media), ["a.png", "b.mp3", "d.jpg"]);
        assert_eq!(names(Filter::Files), ["c.csv"]);
    }

    #[test]
    fn a_folder_file_says_which_folder_it_is_in() {
        let at = |path: &str| {
            let mut item = LibraryItem { kind: LibraryKind::Folder, ..file("x.md", "text/markdown") };
            item.file = Some(FileInfo { id: path.into(), name: "x.md".into(), mime: "text/markdown".into(), size: 1 });
            folder_of(&item)
        };
        assert_eq!(at("files/teklif/x.md").as_deref(), Some("files/teklif"));
        assert_eq!(at("threads/c1/x.md"), None, "straight in the chat's folder");
        assert_eq!(at("threads/c1/out/x.md").as_deref(), Some("out"));
        assert_eq!(at("x.md"), None);
        assert_eq!(folder_of(&file("x.md", "text/markdown")), None, "a sent file");
    }
}
