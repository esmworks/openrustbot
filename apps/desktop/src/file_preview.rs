//! A file a bot sent, looked at inside the window instead of in another program: a picture, a PDF, a sound or a film
//! as the system's web view shows it, words and tables as a page made here. It takes the chat's place under the
//! header, with a bar to go back, to open the file in its own program or to save it. A file of another kind, or a run
//! without the web view, opens in the program the computer opens such files with, as before.

use std::path::PathBuf;

use client::Api;
use rune::{El, TextStyle, col, row, text};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::{Loaded, Screen};
use crate::shell::{CHEVRON_LEFT, DOWNLOAD, EXTERNAL_LINK};
use crate::text::t;

/// The most of a file of words or a table read into its page.
const WORDS_MAX: usize = 2 * 1024 * 1024;
const ROWS_MAX: usize = 5000;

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
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// The web view shows it as it is.
    Itself,
    Words,
    Table,
}

fn kind(name: &str) -> Option<Kind> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "tif" | "tiff" | "mp3" | "m4a" | "wav"
        | "aac" | "mp4" | "mov" | "m4v" => Kind::Itself,
        "csv" | "tsv" => Kind::Table,
        "txt" | "md" | "log" | "json" | "yaml" | "yml" | "toml" | "xml" | "ini" | "conf" | "sql" | "rs" | "py"
        | "js" | "ts" | "sh" | "swift" | "go" | "css" | "svg" | "html" | "htm" => Kind::Words,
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
        write_whole(&at, &bytes).await?;
    }
    Ok(at)
}

/// Writes `bytes` beside `at` and moves them in place, so an app ended mid-write leaves no half file there: a sent
/// file's copy is used again as long as it is there.
pub(crate) async fn write_whole(at: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = at.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let mut part = at.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    tokio::fs::write(&part, bytes).await?;
    tokio::fs::rename(&part, at).await
}

impl Host {
    /// A press on a file in the chat: looked at here when it can be, else opened in its own program.
    pub(crate) fn open_file(&mut self, source: Source, name: String) {
        if kind(&name).is_none() || !crate::web_pane::available() {
            self.fetch_file(source, name, false);
            return;
        }
        let (api, chat) = (self.api.clone(), self.chat.clone());
        self.job(async move {
            let at = fetch(&api, &source, &name, false).await?;
            Ok(Loaded::FilePreview(Preview { chat, source, name, at }))
        });
    }

    /// Shows a fetched file in the web view, in the chat's place. A page open on the apps screen gives the view up.
    pub(crate) fn file_fetched(&mut self, preview: Preview) {
        if self.screen != Screen::Chat || self.chat != preview.chat {
            return;
        }
        let shown = match kind(&preview.name) {
            Some(Kind::Itself) => crate::web_pane::load_file(&preview.at),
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

    pub(crate) fn close_preview(&mut self) {
        self.preview = None;
        crate::web_pane::close();
        self.version += 1;
    }
}

/// Opens a fetched file in its own program; one that would run a program is shown in its folder, with a word why.
fn open_outside(s: &mut Host, at: &std::path::Path, name: &str) {
    match crate::system_open::open_file(at) {
        Ok(true) => {}
        Ok(false) => s.say(t!("main_file_shown_not_run", name = name), None),
        Err(e) => s.say(t!("main_file_open_failed", why = format!("{e:#}")), None),
    }
}

/// Whether the file is in sight: on the chat screen, with nothing drawn over it.
pub(crate) fn in_sight(s: &Host) -> bool {
    s.preview.is_some()
        && s.screen == Screen::Chat
        && s.asking.is_none()
        && !s.finder_open
        && !s.account_menu
        && !s.chats_menu
        && s.model_menu.is_none()
}

/// The file in the chat's place: a bar with its name, and below it the place the web view is laid over.
pub fn view(p: &Pal, preview: &Preview) -> El {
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
        .child(crate::botpage::round(p, "file-preview-back", &CHEVRON_LEFT, t!("preview_back")).on_press(|s: &mut Host| s.close_preview()))
        .child(text(preview.name.clone()).font(TextStyle::new(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
        .child(
            crate::botpage::round(p, "file-preview-outside", &EXTERNAL_LINK, t!("preview_open_outside"))
                .on_press(move |s: &mut Host| open_outside(s, &open_at, &open_name)),
        )
        .child(
            crate::botpage::round(p, "file-preview-save", &DOWNLOAD, &t!("cards_save_file", name = preview.name))
                .on_press(move |s: &mut Host| s.fetch_file(save_from.clone(), save_name.clone(), true)),
        );
    let place = rune::el()
        .key("file-preview-place")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(p.layer1)
        .on_layout_tx(|s: &mut Host, rect, tx| {
            crate::web_pane::place(rect, s.prefs.zoom);
            tx.live_only();
        });
    col().key("file-preview").w_full().grow(1.0).min_h(0.0).child(bar).child(place)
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
        assert_eq!((kind("a.PDF"), kind("b.csv"), kind("c.txt"), kind("d.docx")), (Some(Kind::Itself), Some(Kind::Table), Some(Kind::Words), None));
    }
}
