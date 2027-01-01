//! A Word document, a PDF or a workbook a bot sent, drawn here as the file itself: a document's pages as paper
//! (`office_pages`), a workbook's sheets as a grid (`office_sheet`). A Markdown file is drawn as the page it describes
//! (`document_view`). Each is read on a thread of its own; a file that can't be read is left to Quick Look or the
//! system's viewer, as before.

use std::path::Path;

use rune::{El, TextStyle, text};
use session_view::palette::Pal;

use crate::text::t;

/// The most of a file read: an office file a bot made is far smaller.
const FILE_MAX: u64 = 50 * 1024 * 1024;

/// The kinds drawn here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Office {
    Document,
    Pdf,
    Workbook,
    Markdown,
}

/// Which kind a file's name says it is, if one drawn here.
pub fn office(name: &str) -> Option<Office> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "docx" => Some(Office::Document),
        "pdf" => Some(Office::Pdf),
        "xlsx" | "xlsm" | "xls" | "ods" => Some(Office::Workbook),
        "md" | "markdown" => Some(Office::Markdown),
        _ => None,
    }
}

/// A file read and drawn, ready to show.
#[derive(Clone)]
pub enum Drawn {
    Pages(crate::office_pages::Pages),
    Sheets(crate::office_sheet::Book),
    Document(std::sync::Arc<str>),
}

impl std::fmt::Debug for Drawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Drawn::Pages(_) => f.write_str("Pages"),
            Drawn::Sheets(book) => write!(f, "Sheets({})", book.count()),
            Drawn::Document(words) => write!(f, "Document({} bytes)", words.len()),
        }
    }
}

/// Reads a file to draw it; slow, so off the window's thread.
pub fn draw(at: &Path, kind: Office) -> anyhow::Result<Drawn> {
    let size = std::fs::metadata(at)?.len();
    anyhow::ensure!(size <= FILE_MAX, "the file is too large to draw here");
    let bytes = std::fs::read(at)?;
    Ok(match kind {
        Office::Document => Drawn::Pages(crate::office_pages::Pages::new(crate::office_pages::word(&bytes)?)),
        Office::Pdf => Drawn::Pages(crate::office_pages::Pages::new(crate::office_pages::pdf(bytes)?)),
        Office::Workbook => {
            let ext = at.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            Drawn::Sheets(crate::office_sheet::read(&bytes, &ext)?)
        }
        Office::Markdown => Drawn::Document(crate::document_view::words(bytes)?),
    })
}

/// The file drawn, filling the place under the file's bar that is `width` wide.
pub fn view(p: &Pal, drawn: &Drawn, width: f32) -> El {
    match drawn {
        Drawn::Pages(pages) => crate::office_pages::view(p, pages, width),
        Drawn::Sheets(book) => crate::office_sheet::view(p, book, width),
        Drawn::Document(words) => crate::document_view::view(p, words, width),
    }
}

/// What the file's bar holds for the file drawn: the size a document's pages are shown at.
pub fn tools(p: &Pal, drawn: &Drawn) -> Option<El> {
    match drawn {
        Drawn::Pages(pages) => Some(crate::office_pages::zoom_tool(p, pages)),
        Drawn::Sheets(_) | Drawn::Document(_) => None,
    }
}

/// A line under what is drawn when the file has more than is shown.
pub(crate) fn cut_note(p: &Pal) -> El {
    text(t!("preview_cut")).font(TextStyle::new(12.0, 400.0)).color(p.muted).wrap().w_full().align(rune::Align::Center)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_word_documents_pdfs_workbooks_and_markdown_are_drawn_here() {
        assert_eq!(
            (office("a.DOCX"), office("b.xlsx"), office("c.ods"), office("d.doc"), office("e.pptx"), office("f.PDF")),
            (Some(Office::Document), Some(Office::Workbook), Some(Office::Workbook), None, None, Some(Office::Pdf))
        );
        assert_eq!((office("g.MD"), office("h.markdown"), office("i.txt")), (Some(Office::Markdown), Some(Office::Markdown), None));
    }
}
