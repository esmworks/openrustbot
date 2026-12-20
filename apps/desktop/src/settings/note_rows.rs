//! A note as the person reads it, in their own memory and on a bot's page: who wrote it, whether it ran out, when a
//! bot learned it and the chat it was learned in.

use crate::text::t;
use crate::{Host, shell};
use rune::{El, TextStyle, col, el, row as hrow, text};
use session_view::palette::Pal;

/// Notes a bot's page shows before "show all": the page holds the bot's other settings too, which many or long notes
/// would push far down.
const FIRST: usize = 3;
/// Lines of a note's text shown while the list is short; "show all" gives each note whole.
const LINES: usize = 2;
/// About as many characters as two lines hold on the page; a longer note is cut while the list is short.
const LONG: usize = 160;

/// One note: who wrote it, whether it ran out, when a bot learned it; pin it, open the chat it was learned in, forget
/// it. `bot` is whose notes it is among, none for the person's own.
pub(crate) fn row(p: &Pal, bot: Option<&str>, note: &protocol::Note) -> El {
    row_lines(p, bot, note, 0)
}

/// One note with its text cut after `lines` lines, 0 for all of it.
fn row_lines(p: &Pal, bot: Option<&str>, note: &protocol::Note, lines: usize) -> El {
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
    let pin_label = if pinned { t!("settings_unpin") } else { t!("settings_pin") };
    let mut pin = crate::settings::icon_press(p, &format!("pin-{}", note.id), &shell::PIN, pin_label)
        .on_press(move |s: &mut Host| s.note_essential(bot1.clone(), id.clone(), !pinned));
    if pinned {
        pin = pin.fill(p.layer3);
    }
    // The chat a bot learned it in, to see what was said.
    let source = note.source.as_ref().map(|src| {
        let chat = src.chat.clone();
        crate::settings::icon_press(p, &format!("source-{}", note.id), &shell::MESSAGE_CIRCLE, t!("settings_note_source"))
            .on_press(move |s: &mut Host| s.open_chat_link(&chat))
    });
    // As a settings row, with the text cut to `lines` while the list is short.
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(note.text.clone()).color(p.text).wrap().max_lines(lines))
        .child(text(by).font(rune::tok::type_::LABEL).color(p.muted).wrap());
    let controls: Vec<El> = vec![
            source,
            Some(pin),
            Some(
                crate::settings::icon_press(p, &format!("forget-{}", note.id), &shell::TRASH, t!("settings_delete"))
                    .on_press(move |s: &mut Host| s.forget_note(bot2.clone(), id2.clone())),
            ),
    ]
    .into_iter()
    .flatten()
    .collect();
    hrow().key(format!("note-{}", note.id)).w_full().min_h(56.0).px(16.0).py(12.0).gap(12.0).center_y().child(words).children(controls)
}

/// How a bot's notes show: how many, how many lines of each (0 for all), and whether a press shows all or fewer.
fn cut(notes: &[protocol::Note], all: bool) -> (usize, usize, bool) {
    let long = notes.iter().any(|n| n.text.chars().count() > LONG || n.text.contains('\n'));
    let more = notes.len() > FIRST || long;
    if all || !more { (notes.len(), 0, more) } else { (FIRST.min(notes.len()), LINES, more) }
}

/// What the bot remembers, as a person reads it: who wrote each note and, for one the bot learned in a chat, when,
/// with the chat to see what was said.
/// The first few notes, each cut to a couple of lines, until "show all" is pressed.
pub(crate) fn bot_section(s: &Host, p: &Pal, bot: &str, n: &protocol::Notes) -> El {
    let all = s.notes_all.as_deref() == Some(bot);
    let (count, lines, more) = cut(&n.notes, all);
    let mut rows: Vec<El> = if n.notes.is_empty() {
        vec![crate::settings::empty(p, "bot-notes-none", t!("settings_notes_none"))]
    } else {
        n.notes.iter().take(count).map(|note| row_lines(p, Some(bot), note, lines)).collect()
    };
    if more {
        let words = if all { t!("botpage_notes_fewer").to_owned() } else { t!("botpage_notes_all", count = n.notes.len()) };
        let open = (!all).then(|| bot.to_owned());
        rows.push(
            el().key("bot-notes-more")
                .role("button")
                .label(words.clone())
                .w_full()
                .h(40.0)
                .center()
                .child(text(words).font(TextStyle::new(14.0, 500.0)).color(p.muted))
                .on_press(move |s: &mut Host| s.notes_all = open.clone()),
        );
    }
    crate::settings::card(p, "bot-notes", Some(t!("botpage_notes")), Some(t!("botpage_notes_hint").into()), rows)
}

#[cfg(test)]
mod tests {
    use super::{FIRST, LINES, cut};

    fn note(text: &str) -> protocol::Note {
        protocol::Note {
            id: "n".to_owned(),
            bot: None,
            text: text.to_owned(),
            essential: false,
            origin: "bot".to_owned(),
            updated_at: 0,
            expires_at: None,
            source: None,
        }
    }

    #[test]
    fn many_notes_show_the_first_few_cut_until_all_is_asked() {
        let notes: Vec<_> = (0..FIRST + 2).map(|i| note(&format!("note {i}"))).collect();
        assert_eq!(cut(&notes, false), (FIRST, LINES, true));
        assert_eq!(cut(&notes, true), (FIRST + 2, 0, true));
    }

    #[test]
    fn a_few_short_notes_show_whole_with_nothing_to_press() {
        let notes = vec![note("short"), note("also short")];
        assert_eq!(cut(&notes, false), (2, 0, false));
    }

    #[test]
    fn one_long_note_is_cut_and_can_be_read_whole() {
        let notes = vec![note(&"word ".repeat(80)), note("first line\nsecond line")];
        assert_eq!(cut(&notes, false), (2, LINES, true));
        assert_eq!(cut(&notes, true), (2, 0, true));
    }
}
