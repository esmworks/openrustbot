//! A file a bot sent, looked at inside the window instead of in another program: a PDF, a sound or an animated picture
//! as the system's web view shows it, a Word document, a workbook or a Markdown file drawn here (`office_view`),
//! another office document as Quick Look draws it, a web page drawn without its scripts, words and tables as a page
//! made here. It opens beside the chat, which stays in sight, with a bar to close it, to open the file in its own
//! program or to save it; a window without room for both shows it in the chat's place. A file of another kind, or a run
//! without the web view, opens in the program the computer opens such files with, as before. Pictures and videos open
//! large over the window instead (`media_viewer`).

use std::path::PathBuf;

use client::Api;
use rune::{El, TextStyle, col, row, text};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::{Loaded, Screen};
use crate::shell::{BRACES, CHEVRON_LEFT, COPY, DOWNLOAD, EXTERNAL_LINK, EYE, X};
use crate::text::t;

/// The most of a file of words or a table read into its page.
const WORDS_MAX: usize = 2 * 1024 * 1024;
const ROWS_MAX: usize = 5000;
/// The most of a web page drawn: a page a bot made holds its pictures.
const PAGE_MAX: usize = 32 * 1024 * 1024;
/// The least the file takes beside the chat, and the most, unless the person drags its edge.
const BESIDE_MIN: f32 = 520.0;
const BESIDE_MAX: f32 = 960.0;
/// The least and the most the file's edge can be dragged to.
pub(crate) const BESIDE_LEAST: f32 = 360.0;
pub(crate) const BESIDE_MOST: f32 = 1400.0;
/// The strip at the file's left edge that is dragged; the native view is laid beside it, as it would take the pointer.
const GRIP: f32 = 6.0;

/// Where a file is on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file sent with a message, by its id.
    Sent(String),
    /// A file of a bot's folder, by its path there, as the bot's library lists it.
    Folder { bot: String, path: String },
    /// A file a bot named in its reply in a chat, by the path it wrote.
    Named { chat: String, path: String },
}

impl Source {
    /// The folder its copy is kept in, one for each file: a sent file's id, or for a file of a bot's folder a name made
    /// from its path, which may hold anything a name may.
    pub(crate) fn place(&self) -> String {
        let named = |kind: &str, of: &str, path: &str| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut h);
            let of: String = of.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            format!("{kind}-{of}-{:016x}", h.finish())
        };
        match self {
            // The id comes from the server; only its plain characters make the folder, so none can climb out of it.
            Source::Sent(id) => id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect(),
            Source::Folder { bot, path } => named("folder", bot, path),
            Source::Named { chat, path } => named("named", chat, path),
        }
    }
}

/// The file being looked at.
#[derive(Clone, Debug)]
pub struct Preview {
    /// The chat it was pressed in; a file that comes after the person left it is not laid over another.
    pub chat: Option<String>,
    pub source: Source,
    pub name: String,
    pub at: PathBuf,
    /// The file drawn here, for a Word document, a workbook or a Markdown file that could be read; the web view shows
    /// the rest.
    pub drawn: Option<crate::office_view::Drawn>,
    /// For a web page, whether its source is shown rather than the page.
    pub code: bool,
    /// Put aside from the header's panel button: kept open, and shown again from it, as the chat takes the room.
    pub hidden: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// The web view shows it as it is.
    Itself,
    /// A web page, drawn with nothing it would run or fetch.
    Page,
    /// A document only the system's Quick Look draws: Word, Excel, PowerPoint and their kin.
    Look,
    Words,
    Table,
}

fn kind(name: &str) -> Option<Kind> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "tif" | "tiff" | "mp3" | "m4a" | "wav"
        | "aac" | "mp4" | "mov" | "m4v" => Kind::Itself,
        "html" | "htm" => Kind::Page,
        "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "odt" | "ods" | "odp" | "rtf" | "pages" | "numbers" | "key" => Kind::Look,
        "csv" | "tsv" => Kind::Table,
        "txt" | "md" | "markdown" | "log" | "json" | "yaml" | "yml" | "toml" | "xml" | "ini" | "conf" | "sql" | "rs" | "py"
        | "js" | "ts" | "sh" | "swift" | "go" | "css" | "svg" => Kind::Words,
        _ => return None,
    })
}

/// Fetches a file to where it is opened from (or to Downloads, to save it). A sent file is fetched once, then that
/// copy is used; a file of a bot's folder each time, as the bot may have changed it since.
pub async fn fetch(api: &Api, source: &Source, name: &str, save: bool) -> anyhow::Result<PathBuf> {
    let at = crate::cards::file_place(&source.place(), name, save).ok_or_else(|| anyhow::anyhow!(t!("main_file_no_place", name = name)))?;
    let again = !matches!(source, Source::Sent(_));
    if save || again || !at.exists() {
        let bytes = match source {
            Source::Sent(id) => api.download(id).await?,
            Source::Folder { bot, path } => api.library_file(bot, path).await?,
            Source::Named { chat, path } => api.chat_file(chat, path, u64::MAX).await?.unwrap_or_default(),
        };
        write_whole(&at, bytes).await?;
    }
    Ok(at)
}

/// Writes `bytes` beside `at` and moves them in place, so an app ended mid-write leaves no half file there: a sent
/// file's copy is used again as long as it is there.
///
/// The whole of it is one step off the caller's hands: a fetch given up midway (the person went on to another picture)
/// leaves no part behind, and one begun again meanwhile writes a part of its own.
pub(crate) async fn write_whole(at: &std::path::Path, bytes: Vec<u8>) -> std::io::Result<()> {
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let at = at.to_owned();
    let mut part = at.as_os_str().to_owned();
    part.push(format!(".{}-{}.part", std::process::id(), WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let part = PathBuf::from(part);
    tokio::task::spawn_blocking(move || {
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let written = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &at));
        if written.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        written
    })
    .await?
}

/// What comes back for the file being looked at.
pub enum Arrived {
    /// The file, fetched and read.
    File(Preview),
    /// A page of a document shown, drawn at a scale.
    Page {
        book: std::sync::Arc<crate::office_pages::Book>,
        page: usize,
        scale: f32,
        pixels: Option<rune::Pixels>,
        text: Option<(crate::office_text::PageText, bool)>,
    },
    /// The letters of a document's page that is a picture of them, recognized.
    Recognized { book: std::sync::Arc<crate::office_pages::Book>, page: usize, text: crate::office_text::PageText },
    /// A picture or a video looked at large, by its place, or why it could not be fetched.
    Looked(String, Result<crate::media_viewer::Fetched, crate::media_viewer::Lost>),
    /// The picture looked at large, made ready for the clipboard.
    PictureCopied(rune::ClipboardContent),
    /// The text of a document's selection, read in full.
    Copy { book: std::sync::Arc<crate::office_pages::Book>, words: String },
    /// A workbook with cells changed in it.
    Changed(Box<crate::office_sheet::edit::Changed>),
}

impl Host {
    pub(crate) fn file_arrived(&mut self, arrived: Arrived) {
        match arrived {
            Arrived::File(preview) => self.file_fetched(preview),
            Arrived::Page { book, page, scale, pixels, text } => self.page_drawn(&book, page, scale, pixels, text),
            Arrived::Copy { book, words } => self.copy_read(&book, words),
            Arrived::Changed(changed) => self.cells_changed(*changed),
            Arrived::Recognized { book, page, text } => self.page_recognized(&book, page, text),
            Arrived::Looked(place, came) => self.looked(&place, came),
            Arrived::PictureCopied(picture) => self.picture_copied(picture),
        }
    }

    /// A press on a file in the chat: looked at here when it can be, a picture or a video over the whole window, else
    /// opened in its own program.
    pub(crate) fn open_file(&mut self, source: Source, name: String) {
        if let Some(item) = crate::media_viewer::Item::new(source.clone(), &name) {
            self.look_at(item);
            return;
        }
        let office = crate::office_view::office(&name);
        if kind(&name).is_none() || (office.is_none() && !crate::web_pane::available()) {
            self.fetch_file(source, name, false);
            return;
        }
        let (api, chat) = (self.api.clone(), self.chat.clone());
        self.job(async move {
            let at = fetch(&api, &source, &name, false).await?;
            // One that can't be read, or that ends the thread reading it, is left to Quick Look.
            let drawn = match office {
                Some(office) => {
                    let from = at.clone();
                    tokio::task::spawn_blocking(move || crate::office_view::draw(&from, office)).await.ok().and_then(Result::ok)
                }
                None => None,
            };
            Ok(Loaded::FilePreview(Arrived::File(Preview { chat, source, name, at, drawn, code: false, hidden: false })))
        });
    }

    /// Shows a file already fetched beside the chat on screen, as the web view reads it; false where there is no chat
    /// on screen or no web view to show it in.
    pub(crate) fn show_beside(&mut self, source: Source, name: String, at: PathBuf) -> bool {
        if self.screen != Screen::Chat || !crate::web_pane::available() {
            return false;
        }
        self.file_fetched(Preview { chat: self.chat.clone(), source, name, at, drawn: None, code: false, hidden: false });
        true
    }

    /// Shows a fetched file in the web view, in the chat's place. A page open on the apps screen gives the view up.
    pub(crate) fn file_fetched(&mut self, preview: Preview) {
        if self.screen != Screen::Chat || self.chat != preview.chat {
            return;
        }
        if preview.drawn.is_some() {
            // Drawn here: the web view, which shows one thing, gives up what it showed.
            crate::web_pane::close();
            self.apps.open = None;
            self.preview = Some(preview);
            self.version += 1;
            return;
        }
        let shown = match kind(&preview.name) {
            Some(Kind::Itself) => crate::web_pane::load_file(&preview.at),
            Some(Kind::Look) => crate::web_pane::load_look(&preview.at),
            Some(Kind::Page) => show_page(&preview),
            Some(k) => {
                let words = std::fs::read(&preview.at).map(|b| String::from_utf8_lossy(b.get(..WORDS_MAX).unwrap_or(&b)).into_owned());
                match words {
                    Ok(words) => crate::web_pane::load_html(&page(&preview.name, &words, k == Kind::Table)),
                    Err(_) => false,
                }
            }
            None => false,
        };
        if !shown {
            open_outside(self, &preview.at, &preview.name);
            return;
        }
        self.apps.open = None;
        self.preview = Some(preview);
        self.version += 1;
    }

    /// Shows a web page's source, or the page again.
    fn page_code(&mut self, code: bool) {
        let Some(preview) = self.preview.as_mut().filter(|f| f.code != code) else { return };
        preview.code = code;
        if show_page(preview) {
            self.version += 1;
        }
    }

    pub(crate) fn close_preview(&mut self) {
        crate::office_sheet::edit::keep(self);
        self.preview = None;
        crate::web_pane::close();
        self.version += 1;
    }
}

/// Whether a file opened is on screen as it will stay: a document with a page drawn, anything else once read.
pub(crate) fn shown(preview: &Preview) -> bool {
    match &preview.drawn {
        Some(crate::office_view::Drawn::Pages(pages)) => pages.any_drawn(),
        _ => true,
    }
}

/// A web page read, as far as it is drawn.
fn page_words(at: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(at).ok()?;
    Some(String::from_utf8_lossy(bytes.get(..PAGE_MAX).unwrap_or(&bytes)).into_owned())
}

/// A web page in the web view: the page, drawn without what it would run, or its source as words.
fn show_page(preview: &Preview) -> bool {
    match page_words(&preview.at) {
        Some(words) if preview.code => crate::web_pane::load_html(&page(&preview.name, &words, false)),
        Some(words) => crate::web_pane::load_html(&still(&words)),
        None => false,
    }
}

/// For a web page, the bar's choice of the page or its source, and a press that copies the source.
fn page_tools(p: &Pal, preview: &Preview) -> Option<El> {
    if kind(&preview.name) != Some(Kind::Page) {
        return None;
    }
    let mode = |key: &str, what: &'static rune::Icon, label: &str, code: bool| {
        let b = crate::botpage::round(p, key, what, label).on_press(move |s: &mut Host| s.page_code(code));
        if preview.code == code { b.fill(p.layer3) } else { b }
    };
    let at = preview.at.clone();
    Some(
        row()
            .key("file-preview-page-tools")
            .gap(2.0)
            .center_y()
            .child(mode("file-preview-show-page", &EYE, t!("preview_show_page"), false))
            .child(mode("file-preview-show-code", &BRACES, t!("preview_show_code"), true))
            .child(crate::botpage::round(p, "file-preview-copy", &COPY, t!("preview_copy_code")).on_press(move |s: &mut Host, tx: &mut rune::Tx| {
                if let Some(words) = page_words(&at) {
                    tx.copy(words);
                    s.say(t!("preview_code_copied"), None);
                }
            })),
    )
}

/// Opens a fetched file in its own program; one that would run a program is shown in its folder, with a word why.
fn open_outside(s: &mut Host, at: &std::path::Path, name: &str) {
    match crate::system_open::open_file(at) {
        Ok(true) => {}
        Ok(false) => s.say(t!("main_file_shown_not_run", name = name), None),
        Err(e) => s.say(t!("main_file_open_failed", why = format!("{e:#}")), None),
    }
}

/// Whether the file the web view shows is in sight: on the chat screen, with nothing drawn over it.
pub(crate) fn in_sight(s: &Host) -> bool {
    on_screen(s).is_some_and(|f| f.drawn.is_none())
        && s.asking.is_none()
        && !s.finder_open
        && !s.account_menu
        && !s.chats_menu
        && s.model_menu.is_none()
}

/// The file open on the chat screen and not put aside.
pub(crate) fn on_screen(s: &Host) -> Option<&Preview> {
    s.preview.as_ref().filter(|f| !f.hidden && s.screen == Screen::Chat)
}

impl Host {
    /// The header's panel button: with a file open it puts the file aside or brings it back, keeping it open; else
    /// it shows or hides the bot's panel.
    pub(crate) fn toggle_side(&mut self) {
        match self.preview.as_mut() {
            Some(preview) => {
                preview.hidden = !preview.hidden;
                self.version += 1;
            }
            None => self.panel_open = !self.panel_open,
        }
    }
}

/// The width the file takes beside the chat, while one is open and the window has room for both: half of what the
/// list leaves, within bounds, the chat keeping its least.
pub(crate) fn beside(s: &Host) -> Option<f32> {
    on_screen(s)?;
    let room = s.window.get().w - s.sidebar_w();
    let chosen = s.prefs.file_w.unwrap_or_else(|| (room * 0.5).clamp(BESIDE_MIN, BESIDE_MAX));
    let width = chosen.min(room - crate::side_chat::CHAT_MIN);
    (width >= BESIDE_LEAST).then_some(width)
}

/// The width of the place the file is shown in, beside the chat or in its place.
pub(crate) fn place_w(s: &Host) -> f32 {
    beside(s).map_or_else(|| s.window.get().w - s.sidebar_w(), |w| w - 1.0)
}

/// The file beside the chat, `width` wide.
pub fn pane(p: &Pal, preview: &Preview, width: f32) -> El {
    // A rule of its own, as the list has on its edge: the native view laid over the place would cover a border.
    row()
        .key("file-preview-pane")
        .w(width)
        .h_full()
        .fill(p.layer1)
        .child(rune::el().key("file-preview-rule").w(1.0).h_full().fill(p.border_muted))
        .child(col().key("file-preview-column").grow(1.0).min_w(0.0).h_full().child(view(p, preview, true, width - 1.0)))
        .child(edge())
}

/// The file's near edge, dragged to widen or narrow it; a double click gives it back its first width.
fn edge() -> El {
    rune::el()
        .key("file-preview-edge")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(GRIP)
        .cursor(rune::Cursor::ResizeColumn)
        .help(t!("shell_sidebar_resize"))
        .on_drag(|s: &mut Host, d: &mut rune::Drag, tx: &mut rune::Tx| {
            tx.instant();
            match d.phase {
                rune::Phase::Down => d.data = beside(s).unwrap_or(BESIDE_MIN),
                rune::Phase::Move => s.prefs.file_w = Some((d.data - crate::text::along(d.dx)).clamp(BESIDE_LEAST, BESIDE_MOST).round()),
                rune::Phase::Up if d.cancelled() => s.prefs.file_w = Some(d.data),
                rune::Phase::Up => s.save_prefs(),
            }
        })
        .on_double_press(|s: &mut Host, tx: &mut rune::Tx| {
            tx.instant();
            s.prefs.file_w = None;
            s.save_prefs();
        })
}

/// The file with a bar of its name above the place the web view is laid over, or the file drawn here: beside the
/// chat, or in its place, `width` wide.
pub fn view(p: &Pal, preview: &Preview, beside: bool, width: f32) -> El {
    let (open_at, open_name) = (preview.at.clone(), preview.name.clone());
    let (save_from, save_name) = (preview.source.clone(), preview.name.clone());
    let bar = row()
        .key("file-preview-bar")
        .w_full()
        .h(crate::shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .children((!beside).then(|| crate::botpage::round(p, "file-preview-back", &CHEVRON_LEFT, t!("preview_back")).on_press(|s: &mut Host| s.close_preview())))
        .child(text(preview.name.clone()).font(TextStyle::new(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .children(preview.drawn.as_ref().and_then(|drawn| crate::office_view::tools(p, drawn)))
        .children(page_tools(p, preview))
        .child(
            crate::botpage::round(p, "file-preview-outside", &EXTERNAL_LINK, t!("preview_open_outside"))
                .on_press(move |s: &mut Host| open_outside(s, &open_at, &open_name)),
        )
        .child(
            crate::botpage::round(p, "file-preview-save", &DOWNLOAD, &t!("cards_save_file", name = preview.name))
                .on_press(move |s: &mut Host| s.fetch_file(save_from.clone(), save_name.clone(), true)),
        )
        .children(beside.then(|| crate::botpage::round(p, "file-preview-close", &X, t!("preview_close")).on_press(|s: &mut Host| s.close_preview())));
    if let Some(drawn) = &preview.drawn {
        let place = col().key("file-preview-place").w_full().grow(1.0).min_h(0.0).child(crate::office_view::view(p, drawn, width));
        return col().key("file-preview").w_full().grow(1.0).min_h(0.0).child(bar).child(place);
    }
    let place = rune::el()
        .key("file-preview-place")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(p.layer1)
        .on_layout_tx(move |s: &mut Host, rect, tx| {
            // Beside the chat the edge's strip stays the app's, for the pointer to drag it.
            let inset = if beside { GRIP - 1.0 } else { 0.0 };
            let [x, y, w, h] = rect;
            crate::web_pane::place([x + inset, y, (w - inset).max(0.0), h], s.zoom_now());
            tx.live_only();
        });
    col().key("file-preview").w_full().grow(1.0).min_h(0.0).child(bar).child(place)
}

/// A web page with a rule at its top that runs none of its scripts and fetches nothing: only what it holds itself
/// (its styles and `data:` pictures) is drawn. The rule goes after a doctype, which must stay first.
fn still(page: &str) -> String {
    const RULE: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'none'; \
                        style-src 'unsafe-inline' data:; img-src data:; font-src data:; media-src data:; form-action 'none'; \
                        base-uri 'none'\">";
    let page = page.trim_start_matches('\u{feff}');
    let lead = page.len() - page.trim_start().len();
    let rest = page.get(lead..).unwrap_or_default();
    let doctype = rest.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype")).then(|| rest.find('>')).flatten();
    match doctype {
        Some(end) => format!("{}{RULE}{}", rest.get(..=end).unwrap_or_default(), rest.get(end + 1..).unwrap_or_default()),
        None => format!("{RULE}{rest}"),
    }
}

fn escape(words: &str) -> String {
    words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A page for a file's words, or for a table's rows; it follows the computer's light or dark look.
fn page(name: &str, words: &str, table: bool) -> String {
    let body = if table { rows_table(name, words) } else { format!("<pre>{}</pre>", escape(words)) };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title><style>\
         :root{{color-scheme:light dark}}\
         body{{margin:0;padding:16px 20px;font:13px -apple-system,system-ui,sans-serif}}\
         pre{{margin:0;font:12.5px ui-monospace,Menlo,monospace;white-space:pre-wrap;overflow-wrap:anywhere}}\
         table{{border-collapse:collapse;font-variant-numeric:tabular-nums}}\
         th,td{{border:1px solid color-mix(in srgb,CanvasText 18%,transparent);padding:5px 9px;text-align:left;vertical-align:top}}\
         th{{position:sticky;top:0;background:Canvas;font-weight:600}}\
         tr:nth-child(even) td{{background:color-mix(in srgb,CanvasText 4%,transparent)}}\
         </style></head><body>{body}</body></html>",
        escape(name)
    )
}

/// A table file's rows as a table, its first row the heading. Its cells are split by tabs (a `.tsv`), else by
/// whichever of `;` and `,` its first line has more of; a quoted cell keeps its separators and lines.
fn rows_table(name: &str, words: &str) -> String {
    let first = words.lines().next().unwrap_or_default();
    let sep = if name.to_lowercase().ends_with(".tsv") {
        '\t'
    } else if first.matches(';').count() > first.matches(',').count() {
        ';'
    } else {
        ','
    };
    let rows = split_rows(words.trim_start_matches('\u{feff}'), sep);
    let mut html = String::from("<table>");
    for (i, row) in rows.iter().take(ROWS_MAX).enumerate() {
        let cell = if i == 0 { "th" } else { "td" };
        html.push_str("<tr>");
        for c in row {
            html.push_str(&format!("<{cell}>{}</{cell}>", escape(c)));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table>");
    html
}

fn split_rows(words: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = words.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_file_splits_by_its_own_separator_and_keeps_quoted_cells() {
        let rows = split_rows("Ad;Not\r\nIşık;\"a; b\"\"c\"\"\nd\"\n", ';');
        assert_eq!(rows, vec![vec!["Ad".to_owned(), "Not".to_owned()], vec!["Işık".to_owned(), "a; b\"c\"\nd".to_owned()]]);
        assert!(rows_table("x.csv", "a,b\n<i>,2").contains("<td>&lt;i&gt;</td>"));
    }

    #[test]
    fn a_sent_files_folder_is_named_by_the_plain_characters_of_its_id() {
        assert_eq!(Source::Sent("0193a1b2-7c3d".into()).place(), "0193a1b2-7c3d");
        assert_eq!(Source::Sent("../../Library".into()).place(), "Library");
    }

    #[test]
    fn only_kinds_the_view_shows_are_looked_at_here() {
        assert_eq!((kind("a.PDF"), kind("b.csv"), kind("c.txt"), kind("d.zip")), (Some(Kind::Itself), Some(Kind::Table), Some(Kind::Words), None));
        assert_eq!((kind("e.HTML"), kind("f.docx")), (Some(Kind::Page), Some(Kind::Look)));
    }

    #[test]
    fn a_web_page_gets_its_rule_after_the_doctype_and_before_anything_it_runs() {
        let page = still("\u{feff}  <!DOCTYPE html><html><script>x()</script>");
        assert!(page.starts_with("<!DOCTYPE html><meta http-equiv=\"Content-Security-Policy\""), "{page}");
        assert!(page.ends_with("script-src 'none'; style-src 'unsafe-inline' data:; img-src data:; font-src data:; media-src data:; form-action 'none'; base-uri 'none'\"><html><script>x()</script>"), "{page}");
        assert!(still("<p>hi").starts_with("<meta http-equiv"));
    }
}
