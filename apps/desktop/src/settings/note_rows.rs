//! A note as the person reads it, in their own memory and on a bot's page: who wrote it, whether it ran out, when a
//! bot learned it and the chat it was learned in.

use crate::text::{plural, t};
use crate::{Host, shell};
use rune::{El, TextStyle, icon, row as hrow, text};
use session_view::palette::Pal;

/// One note: who wrote it, whether it ran out, when a bot learned it; pin it, open the chat it was learned in, forget
/// it. `bot` is whose notes it is among, none for the person's own.
pub(crate) fn row(p: &Pal, bot: Option<&str>, note: &protocol::Note) -> El {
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
    crate::settings::item(
        p,
        &format!("note-{}", note.id),
        None,
        note.text.clone(),
        Some(by),
        vec![
            source,
            Some(pin),
            Some(
                crate::settings::icon_press(p, &format!("forget-{}", note.id), &shell::TRASH, t!("settings_delete"))
                    .on_press(move |s: &mut Host| s.forget_note(bot2.clone(), id2.clone())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
    )
}

/// What the bot remembers, as one row on its page: a bot that learned many or long notes would otherwise push its
/// other settings far down. The row opens the notes on a page of their own.
pub(crate) fn bot_section(p: &Pal, bot: &str, n: &protocol::Notes) -> El {
    let open = bot.to_owned();
    let row = crate::settings::item(
        p,
        "bot-notes-open",
        None,
        t!("botpage_notes"),
        Some(t!("botpage_notes_hint").into()),
        vec![
            crate::settings::value(p, plural!("botpage_notes_count", n.notes.len())),
            icon(&shell::CHEVRON_RIGHT, 16.0).color(p.muted),
        ],
    )
    .role("button")
    .label(t!("botpage_notes"))
    .hover(p.layer2)
    .on_press(move |s: &mut Host| s.notes_open = Some(open.clone()));
    crate::settings::card(p, "bot-notes", None, None, vec![row])
}

/// The open bot's notes on a page of their own, each whole: who wrote it and, for one the bot learned in a chat, when,
/// with the chat to see what was said. None while its page shows its settings.
pub(crate) fn bot_page(s: &Host, p: &Pal) -> Option<El> {
    let f = &s.bot_panel;
    if s.notes_open.as_deref() != Some(f.bot.as_str()) {
        return None;
    }
    let header = hrow()
        .key("bot-page-header")
        .w_full()
        .h(shell::TOP_ROW)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .window_drag()
        .child(
            crate::botpage::round(p, "bot-notes-back", &shell::CHEVRON_LEFT, t!("botpage_back"))
                .on_press(|s: &mut Host| s.notes_open = None),
        )
        .child(text(t!("botpage_notes")).font(TextStyle::new(16.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0));
    let rows: Vec<El> = match &f.notes {
        None => vec![crate::settings::empty(p, "bot-notes-wait", t!("settings_loading"))],
        Some(n) if n.notes.is_empty() => vec![crate::settings::empty(p, "bot-notes-none", t!("settings_notes_none"))],
        Some(n) => n.notes.iter().map(|note| row(p, Some(&f.bot), note)).collect(),
    };
    let notes = crate::settings::card(p, "bot-notes", None, Some(t!("botpage_notes_hint").into()), rows);
    Some(crate::botpage::page(s, p, header, vec![notes]))
}

impl Host {
    /// A bot's page opens on its settings, not on the notes it showed last, with its chat counted as seen.
    pub(crate) fn opening_bot_page(&mut self) {
        self.mark_seen();
        self.notes_open = None;
    }
}
