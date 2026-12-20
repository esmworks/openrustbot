//! A note as the person reads it, in their own memory and on a bot's page: who wrote it, whether it ran out, when a
//! bot learned it and the chat it was learned in.

use crate::text::t;
use crate::{Host, shell};
use rune::El;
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

/// What the bot remembers, each note whole, on the bot's page of its notes: who wrote each and, for one the bot learned
/// in a chat, when, with the chat to see what was said. None until they are read.
pub(crate) fn bot_card(p: &Pal, f: &crate::panels::BotPanel) -> Option<El> {
    let n = f.notes.as_ref()?;
    let rows: Vec<El> = if n.notes.is_empty() {
        vec![crate::settings::empty(p, "bot-notes-none", t!("settings_notes_none"))]
    } else {
        n.notes.iter().map(|note| row(p, Some(&f.bot), note)).collect()
    };
    Some(crate::settings::card(p, "bot-notes", None, Some(t!("botpage_notes_hint").into()), rows))
}
