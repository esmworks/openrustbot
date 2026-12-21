//! Settings › Memory's history: what happened to the person's notes lately (written, changed or forgotten by them, a
//! bot, a review of a chat or the weekly tidy-up), each to take back while nothing changed the note since.

use crate::panels::Loaded;
use crate::settings::{empty, note_rows};
use crate::text::t;
use crate::{Host, shell};
use protocol::NoteChange;
use rune::{El, Tx};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The changes shown until more are asked for, and at most; the rest are older.
const FIRST: usize = 6;
const SHOWN: usize = 40;

pub(crate) fn load(s: &Host) {
    let api = s.api.clone();
    s.job(async move { Ok(Loaded::NoteHistory(api.note_history().await?)) });
}

fn line(s: &Host, c: &NoteChange) -> (String, String) {
    let what = match c.action.as_str() {
        "write" => t!("note_history_wrote"),
        "update" => t!("note_history_changed"),
        _ => t!("note_history_forgot"),
    };
    let who = match c.by.as_str() {
        "person" => t!("note_history_by_you").to_owned(),
        "review" => t!("note_history_by_review").to_owned(),
        "tidy" => t!("note_history_by_tidy").to_owned(),
        _ => c.bot.as_deref().and_then(|b| s.store.bots().iter().find(|x| x.id == b)).map_or_else(|| t!("note_history_by_bot").to_owned(), |b| b.name.clone()),
    };
    let words = match c.action.as_str() {
        "forget" => c.before.clone(),
        "update" => Some(format!("{} → {}", c.before.as_deref().unwrap_or_default(), c.after.as_deref().unwrap_or_default())),
        _ => c.after.clone(),
    }
    .unwrap_or_default();
    (words, format!("{what} · {who} · {}", shell::day_label(c.at, s.now_ms)))
}

pub(crate) fn card(s: &Host, p: &Pal) -> Option<El> {
    let page = &s.settings.memory_page;
    let history = page.history.as_ref()?;
    let count = history.changes.len().min(SHOWN);
    let mut rows: Vec<El> = history
        .changes
        .iter()
        .take(if page.history_all { count } else { FIRST })
        .map(|c| {
            let (words, hint) = line(s, c);
            let id = c.id.clone();
            let controls = if c.restorable {
                vec![button(p, &format!("note-undo-{}", c.id), t!("note_history_undo"), Variant::Neutral, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.restore_note_change(id.clone());
                    tx.instant();
                })]
            } else {
                vec![]
            };
            let key = format!("note-change-{}", c.id);
            note_rows::opening(p, &key, &words, hint, None, page.reading.opened.as_deref() == Some(key.as_str()), controls)
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "note-history-none", t!("note_history_none")));
    }
    if count > FIRST {
        let words = if page.history_all { t!("settings_notes_fewer").to_owned() } else { t!("settings_notes_all", count = count) };
        rows.push(note_rows::more(p, "note-history-more", words, |s| s.settings.memory_page.history_all = !s.settings.memory_page.history_all));
    }
    Some(crate::settings::card(p, "note-history", Some(t!("note_history_title")), Some(t!("note_history_hint").into()), rows))
}

impl Host {
    fn restore_note_change(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.restore_note_change(&id).await?;
            Ok(Loaded::NoteHistory(api.note_history().await?))
        });
    }
}
