//! A workbook's cells changed by hand: the picked cell's box above the grid takes what the person types, Return keeps
//! it and moves a row down, Escape leaves the cell as it was. The server writes the change (`Api::change_cells`) into
//! a new file, so all of the workbook that is not shown here stays; the grid then shows that file, its formulas worked
//! out again, and the file waits in the composer to go with the next message. The one the bot sent is left as it was.
//!
//! Changes typed while one is on its way wait and go together after it, each made to the file the last one gave.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use opencode_kit::model::Attachment;
use protocol::FileInfo;
use rune::TextEdit;
use serde_json::Value;

use super::{Book, book_mut};
use crate::file_preview::{Arrived, Preview, Source};
use crate::office_view::Drawn;
use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, early_upload};

/// The key of the box the picked cell is typed in.
pub(super) const INPUT: &str = "office-picked-input";

/// Changes on their way, shared by the workbook shown and the job that sends them, which outlives the view.
#[derive(Debug, Default)]
pub(crate) struct Edits {
    /// Each sheet's changes still to send, by the cell's name.
    waiting: BTreeMap<String, BTreeMap<String, Value>>,
    going: bool,
    /// The file on the server the last change made.
    made: Option<FileInfo>,
    /// The one of them given to the composer last, and how the composer knows it.
    given: Option<String>,
    attached: Option<u64>,
}

pub(crate) type Shared = Arc<Mutex<Edits>>;

fn held(edits: &Shared) -> std::sync::MutexGuard<'_, Edits> {
    edits.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What came of the changes sent: the workbook to show, the file made when it is not in the composer yet, and why a
/// change was refused.
pub struct Changed {
    edits: Shared,
    preview: Option<Preview>,
    made: Option<(FileInfo, Vec<u8>)>,
    refused: Option<String>,
}

/// Whether the server writes cells into this kind of workbook.
pub(super) fn can(ext: &str) -> bool {
    matches!(ext, "xlsx" | "xlsm")
}

impl Book {
    /// Moves the picked cell, its words put in the box above the grid.
    pub(super) fn pick(&mut self, at: Option<(usize, usize)>) {
        self.picked = at;
        self.typed = TextEdit::new(self.picked_words());
    }

    /// What was typed in the picked cell, as the file has it.
    fn picked_words(&self) -> &str {
        let cell = self.picked.and_then(|(r, c)| self.sheets.get(self.at)?.rows.get(r)?.cells.get(c));
        cell.map_or("", |cell| cell.typed.as_str())
    }

    /// Takes the place of `old`, the file it was made from: the same sheet and cell, the same widths, and what is
    /// being typed.
    fn follow(&mut self, old: &Book) {
        for (sheet, was) in Arc::make_mut(&mut self.sheets).iter_mut().zip(old.sheets.iter()) {
            if sheet.cols.len() == was.cols.len() {
                sheet.cols.clone_from(&was.cols);
            }
        }
        self.at = old.at;
        self.picked = old.picked;
        self.widened = old.widened + 1;
        self.edits = old.edits.clone();
        self.typed = if old.typed.text == old.picked_words() { TextEdit::new(self.picked_words()) } else { old.typed.clone() };
    }
}

/// Starts typing in the picked cell, over what it holds or, with none given, in it.
pub(super) fn start(s: &mut Host, words: Option<&str>, tx: &mut rune::Tx) -> bool {
    let Some(book) = book_mut(s).filter(|b| b.can && b.picked.is_some()) else { return false };
    if let Some(words) = words {
        book.typed = TextEdit::new(words);
    }
    s.version += 1;
    tx.focus(INPUT, false);
    tx.instant();
    true
}

/// Leaves the picked cell as it was.
pub(super) fn leave(s: &mut Host) {
    if let Some(book) = book_mut(s) {
        book.pick(book.picked);
        s.version += 1;
    }
}

/// Keeps what was typed in the picked cell, if it is anything new.
pub(crate) fn keep(s: &mut Host) {
    let Some(book) = book_mut(s) else { return };
    let (Some((r, c)), typed) = (book.picked, book.typed.text.clone()) else { return };
    if !book.can || typed == book.picked_words() {
        return;
    }
    let (at, written) = (book.at, book.written);
    let Some(sheet) = Arc::make_mut(&mut book.sheets).get_mut(at) else { return };
    let (name, Some((letters, _))) = (sheet.name.clone(), sheet.cols.get(c)) else { return };
    let Some(row) = sheet.rows.get_mut(r) else { return };
    let place = format!("{letters}{}", row.number);
    let Some(cell) = row.cells.get_mut(c) else { return };
    let value = written.value_of(&typed, cell.kind);
    // Shown at once as typed; as its format shows it once the file is back.
    cell.words.clone_from(&typed);
    cell.typed = typed;
    book.widened += 1;
    let edits = book.edits.clone();
    let start = {
        let mut held = held(&edits);
        held.waiting.entry(name).or_default().insert(place, value);
        !std::mem::replace(&mut held.going, true)
    };
    s.version += 1;
    if start {
        s.send_cells(edits);
    }
}

impl Host {
    /// Sends the changes that wait, one sheet's at a time, until none is left.
    fn send_cells(&mut self, edits: Shared) {
        let Some(from) = self.preview.clone() else { return };
        let api = self.api.clone();
        self.uploads.cells.push((edits.clone(), from.chat.clone()));
        self.job(async move { Ok(Loaded::FilePreview(Arrived::Changed(Box::new(send(&api, from, edits).await)))) });
    }

    /// Whether a workbook changed by hand is still on its way to the composer of the chat on screen; a message waits
    /// for it, as it is most likely about the change.
    pub(crate) fn cells_on_their_way(&self) -> bool {
        self.chat.is_some() && self.uploads.cells.iter().any(|(_, chat)| *chat == self.chat)
    }

    /// The changed workbook came back, or the change was refused.
    pub(crate) fn cells_changed(&mut self, changed: Changed) {
        let Changed { edits, preview, made, refused } = changed;
        if let Some(i) = self.uploads.cells.iter().position(|(e, _)| Arc::ptr_eq(e, &edits)) {
            self.uploads.cells.remove(i);
        }
        if let Some(why) = refused {
            self.say(why, None);
        }
        // With a later change on its way, made to this file, that one's is shown and attached instead.
        if held(&edits).going {
            return;
        }
        if let (Some((info, bytes)), Some(chat)) = (made, preview.as_ref().and_then(|p| p.chat.clone())) {
            let file = Attachment { mime: info.mime, name: info.name, bytes: bytes.into(), media: None };
            let key = early_upload::key(&file);
            self.uploads.files.insert(key, early_upload::Up::Done(info.id.clone()));
            let before = {
                let mut held = held(&edits);
                held.given = Some(info.id);
                held.attached.replace(key)
            };
            let waiting = if self.chat.as_ref() == Some(&chat) { &mut self.files } else { &mut self.drafts.entry(chat).or_default().1 };
            waiting.retain(|f| Some(early_upload::key(f)) != before);
            session_view::composer::attachments::push_unique(waiting, file);
            if before.is_none() {
                self.say(t!("preview_cells_kept"), None);
            }
        }
        // Only the workbook the change was made in is drawn again, not another opened since.
        if let Some(mut preview) = preview
            && let Some(old) = book_mut(self).filter(|b| Arc::ptr_eq(&b.edits, &edits)).map(|b| b.clone())
            && let Some(Drawn::Sheets(new)) = &mut preview.drawn
        {
            new.follow(&old);
            preview.hidden = self.preview.as_ref().is_some_and(|p| p.hidden);
            self.preview = Some(preview);
        }
        self.version += 1;
        self.rebuild();
    }
}

/// Sends every change that waits, and gives the file they made, drawn; after a refusal the file as it was before it.
async fn send(api: &client::Api, from: Preview, edits: Shared) -> Changed {
    let mut refused = None;
    loop {
        let next = {
            let mut held = held(&edits);
            let next = held.waiting.pop_first();
            held.going = next.is_some();
            next.map(|(sheet, cells)| (protocol::SheetEdit { sheet, cells }, held.made.as_ref().map(|m| m.id.clone())))
        };
        let Some((edit, base)) = next else { break };
        match change(api, &from, base, &edit).await {
            Ok(info) => held(&edits).made = Some(info),
            Err(why) => {
                refused = Some(format!("{why:#}"));
                let mut held = held(&edits);
                held.waiting.clear();
                held.going = false;
                break;
            }
        }
    }
    let (made, given) = {
        let held = held(&edits);
        (held.made.clone(), held.given.clone())
    };
    let (preview, made) = match shown(api, &from, made).await {
        Ok((preview, made)) => (Some(preview), made.filter(|(info, _)| given.as_ref() != Some(&info.id))),
        Err(why) => {
            refused = refused.or_else(|| Some(format!("{why:#}")));
            (None, None)
        }
    };
    Changed { edits, preview, made, refused }
}

/// Makes one change to the last file made, or to the one shown, which goes up first when it is in a bot's folder.
async fn change(api: &client::Api, from: &Preview, base: Option<String>, edit: &protocol::SheetEdit) -> anyhow::Result<FileInfo> {
    let base = match (base, &from.source) {
        (Some(made), _) => made,
        (None, Source::Sent(id)) => id.clone(),
        (None, _) => {
            let name = from.at.file_name().map_or_else(|| from.name.clone(), |n| n.to_string_lossy().into_owned());
            api.upload(&name, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", tokio::fs::read(&from.at).await?).await?.id
        }
    };
    api.change_cells(&base, edit).await
}

/// The file made, fetched and drawn with its formulas worked out, or with none made the one it started from.
async fn shown(api: &client::Api, from: &Preview, made: Option<FileInfo>) -> anyhow::Result<(Preview, Option<(FileInfo, Vec<u8>)>)> {
    let mut preview = from.clone();
    if let Some(info) = &made {
        preview.source = Source::Sent(info.id.clone());
        preview.at = crate::file_preview::fetch(api, &preview.source, &info.name, false).await?;
    }
    let bytes = tokio::fs::read(&preview.at).await?;
    let ext = preview.at.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let again = made.is_some();
    let (book, bytes) = tokio::task::spawn_blocking(move || super::read_with(&bytes, &ext, again).map(|book| (book, bytes))).await??;
    preview.drawn = Some(Drawn::Sheets(book));
    Ok((preview, made.map(|info| (info, bytes))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_workbook_keeps_the_place_and_the_words_being_typed() {
        let sheet = |typed: &str| super::super::Sheet {
            name: "Ocak".into(),
            cols: vec![("A".into(), 80.0)],
            rows: vec![super::super::Row { number: 1, cells: vec![super::super::Cell { typed: typed.into(), words: typed.into(), ..Default::default() }], ..Default::default() }],
            ..Default::default()
        };
        let book = |typed: &str| {
            let mut book = Book { sheets: Arc::new(vec![sheet(typed)]), can: true, ..Default::default() };
            book.pick(Some((0, 0)));
            book
        };
        let (mut old, mut new) = (book("2"), book("3"));
        Arc::make_mut(&mut old.sheets)[0].cols[0].1 = 200.0;
        new.follow(&old);
        assert_eq!((new.sheets[0].cols[0].1, new.typed.text.as_str(), new.picked), (200.0, "3", Some((0, 0))));
        old.typed = TextEdit::new("45");
        new.follow(&old);
        assert_eq!(new.typed.text, "45");
    }
}
