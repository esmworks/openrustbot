//! Notes as the person reads them, in their own memory and on a bot's page. Bots write long notes and many of them,
//! and whole they made a wall no one could find anything in: each note is one line that opens to all of it with what
//! can be done with it, the newest few show until all are asked for, and a search finds one by its words.

use crate::text::t;
use crate::{Host, shell};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, icon, row as hrow, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How many notes show until all are asked for; with no more than these there is nothing to search either.
const FIRST: usize = 6;

/// How the notes on screen are looked through: one list shows at a time, so they share it.
#[derive(Default)]
pub struct Reading {
    pub find: TextEdit,
    /// Every note shows, not only the first few.
    pub all: bool,
    /// The key of the line that is open.
    pub opened: Option<String>,
}

/// The notes to show for what is searched, and how many wait behind "show all".
fn shown<'a>(notes: &'a [protocol::Note], find: &str, all: bool) -> (Vec<&'a protocol::Note>, usize) {
    if !find.trim().is_empty() {
        return (notes.iter().filter(|n| crate::discover::found(find, &[&n.text])).collect(), 0);
    }
    let count = if all { notes.len() } else { FIRST.min(notes.len()) };
    (notes.iter().take(count).collect(), notes.len() - count)
}

/// A line that opens: its words cut to one line until pressed, then whole, with `actions` under them.
pub(crate) fn opening(p: &Pal, key: &str, words: &str, hint: String, mark: Option<El>, open: bool, actions: Vec<El>) -> El {
    let label = words.split_whitespace().collect::<Vec<_>>().join(" ");
    // Cut to a line, a note's own line breaks would leave only its first words.
    let said = if open { text(words.to_owned()).color(p.text).wrap() } else { text(label.clone()).color(p.text).truncate() };
    let id = key.to_owned();
    let head = hrow()
        .key("head")
        .role("button")
        .label(label)
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .center_y()
        // Open, the note and its buttons are one; a shade under the words alone would cut them apart.
        .hover(if open { rune::Color::TRANSPARENT } else { p.layer2 })
        .child(col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(said).child(text(hint).font(type_::LABEL).color(p.muted).wrap()))
        .children(mark)
        .child(icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 }))
        .on_press(move |s: &mut Host| {
            let opened = &mut s.settings.memory_page.reading.opened;
            *opened = if opened.as_ref() == Some(&id) { None } else { Some(id.clone()) };
        });
    let mut out = col().key(key.to_owned()).w_full().child(head);
    if open && !actions.is_empty() {
        out = out.child(hrow().key("actions").w_full().px(16.0).pb(12.0).gap(8.0).flex_wrap().children(actions));
    }
    out
}

/// The row that shows the rest of a list, or only its first few again.
pub(crate) fn more(p: &Pal, key: &str, words: String, press: fn(&mut Host)) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(words.clone())
        .w_full()
        .h(44.0)
        .center()
        .hover(p.layer2)
        .child(text(words).font(TextStyle::new(14.0, 500.0)).color(p.muted))
        .on_press(press)
}

fn row_key(note: &protocol::Note) -> String {
    format!("note-{}", note.id)
}

/// One note: who wrote it, whether it ran out, when a bot learned it; opened, the chat it was learned in, pin and
/// forget. `bot` is whose notes it is among, none for the person's own.
fn row(p: &Pal, bot: Option<&str>, note: &protocol::Note, open: bool) -> El {
    let (id, id2, pinned) = (note.id.clone(), note.id.clone(), note.essential);
    let (bot1, bot2) = (bot.map(str::to_owned), bot.map(str::to_owned));
    let mut by = (if note.origin == "bot" { t!("settings_note_by_bot") } else { t!("settings_note_by_you") }).to_owned();
    // The server still lists a note that has run out, which it no longer gives or finds.
    if note.expires_at.is_some_and(|t| t <= crate::now_ms()) {
        by = format!("{by} · {}", t!("settings_note_ended"));
    }
    if let Some(src) = &note.source {
        by = format!("{by} · {}", t!("settings_note_learned", day = shell::day_label(src.at, crate::now_ms())));
    }
    // The chat a bot learned it in, to see what was said.
    let source = note.source.as_ref().map(|src| {
        let chat = src.chat.clone();
        button(p, &format!("source-{}", note.id), t!("settings_note_source"), Variant::Neutral, None, true)
            .on_press(move |s: &mut Host| s.open_chat_link(&chat))
    });
    let pin = button(p, &format!("pin-{}", note.id), if pinned { t!("settings_unpin") } else { t!("settings_pin") }, Variant::Neutral, None, true)
        .on_press(move |s: &mut Host| s.note_essential(bot1.clone(), id.clone(), !pinned));
    let forget = button(p, &format!("forget-{}", note.id), t!("settings_delete"), Variant::Ghost, None, true)
        .on_press(move |s: &mut Host| s.forget_note(bot2.clone(), id2.clone()));
    let mark = pinned.then(|| icon(&shell::PIN, 14.0).color(p.text));
    opening(p, &row_key(note), &note.text, by, mark, open, source.into_iter().chain([pin, forget]).collect())
}

/// The rows of a list of notes: a search over them when there are many, the notes, and the way to the rest.
pub(crate) fn list(s: &Host, p: &Pal, bot: Option<&str>, notes: &[protocol::Note]) -> Vec<El> {
    if notes.is_empty() {
        return vec![crate::settings::empty(p, "notes-none", t!("settings_notes_none"))];
    }
    let reading = &s.settings.memory_page.reading;
    let (few, rest) = shown(notes, &reading.find.text, reading.all);
    let mut rows = Vec::new();
    if notes.len() > FIRST {
        let field = crate::settings::inline_field(p, "note-find", t!("settings_note_find"), &reading.find, |s| &mut s.settings.memory_page.reading.find, |_| {});
        rows.push(hrow().key("note-find-row").w_full().px(16.0).py(12.0).child(field));
    }
    if few.is_empty() {
        rows.push(crate::settings::empty(p, "notes-not-found", t!("settings_note_not_found")));
    }
    rows.extend(few.into_iter().map(|n| row(p, bot, n, reading.opened.as_ref() == Some(&row_key(n)))));
    if rest > 0 {
        rows.push(more(p, "notes-more", t!("settings_notes_all", count = notes.len()), |s| s.settings.memory_page.reading.all = true));
    } else if reading.all && notes.len() > FIRST && reading.find.text.trim().is_empty() {
        rows.push(more(p, "notes-more", t!("settings_notes_fewer").to_owned(), |s| s.settings.memory_page.reading.all = false));
    }
    rows
}

/// What the bot remembers, on the bot's page of its notes. None until they are read.
pub(crate) fn bot_card(s: &Host, p: &Pal, f: &crate::panels::BotPanel) -> Option<El> {
    let n = f.notes.as_ref()?;
    Some(crate::settings::card(p, "bot-notes", None, Some(t!("botpage_notes_hint").into()), list(s, p, Some(&f.bot), &n.notes)))
}

#[cfg(test)]
mod tests {
    use super::{FIRST, shown};

    fn notes(count: usize) -> Vec<protocol::Note> {
        (0..count)
            .map(|i| protocol::Note {
                id: i.to_string(),
                bot: None,
                text: format!("Işıklar {i}. rafta"),
                essential: false,
                origin: "bot".to_owned(),
                updated_at: 0,
                expires_at: None,
                source: None,
            })
            .collect()
    }

    #[test]
    fn many_notes_show_the_first_few_until_all_are_asked_for() {
        let many = notes(FIRST + 3);
        let (few, rest) = shown(&many, " ", false);
        assert_eq!((few.len(), rest), (FIRST, 3));
        let (all, rest) = shown(&many, "", true);
        assert_eq!((all.len(), rest), (FIRST + 3, 0));
        assert_eq!(shown(&notes(2), "", false).1, 0);
    }

    #[test]
    fn a_search_finds_a_note_past_the_first_few_whatever_the_dots() {
        let many = notes(FIRST + 3);
        let (hits, rest) = shown(&many, "ışıklar 8.", false);
        assert_eq!((hits.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), rest), (vec!["8"], 0));
    }
}
