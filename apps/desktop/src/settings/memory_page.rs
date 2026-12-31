//! Settings › Memory: the notes every bot reads about the person, and what the bots found missing in them. The bots'
//! own notes, how notes are kept and what happened to them lately are looked at rarely, so they wait under one row
//! that opens them; all on one page, they buried the notes the person comes for.

use super::{card, empty, inline_field, item, note_rows};
use crate::panels::Tab;
use crate::text::t;
use crate::{Host, shell};
use rune::{El, el, icon, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// What the page holds beside the notes themselves.
#[derive(Default)]
pub struct State {
    /// What the bots learned and its latest changes; None until read.
    pub learned: Option<protocol::Learned>,
    /// Every change shows, not only the latest few.
    pub history_all: bool,
    /// The rarely needed cards are open.
    pub advanced: bool,
    pub reading: note_rows::Reading,
}

pub(super) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let mut out = vec![about_you(s, p)];
    // A gap waits on the person's answer, and Today sends them here for it, so it is never folded away.
    out.extend(crate::memory_flags::card(s, p));
    out.extend(crate::learned::proposals(s, p));
    out.extend(crate::run_lessons::everywhere(s, p));
    out.extend(crate::instruction_suggestions::everywhere(s, p));
    let open = s.settings.memory_page.advanced;
    out.push(advanced_toggle(p, open));
    if open {
        out.extend(bots(s, p));
        out.extend(crate::memory_settings::cards(s, p));
        out.extend(crate::learned::card(s, p));
    }
    out
}

/// The notes every bot reads about the person, and the field that adds one.
fn about_you(s: &Host, p: &Pal) -> El {
    let f = &s.settings;
    let mut rows = Vec::new();
    let mut hint = t!("settings_memory_hint").to_owned();
    match &f.notes {
        None => rows.push(empty(p, "notes-wait", t!("settings_loading"))),
        Some(n) => {
            // How full the pinned notes are matters once there are some.
            if n.essential_bytes > 0 {
                hint = t!("settings_memory_budget", used = n.essential_bytes, budget = n.essential_budget);
            }
            rows.extend(note_rows::list(s, p, None, &n.notes));
        }
    }
    rows.push(
        row()
            .key("note-new")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .child(inline_field(
                p,
                "note-field",
                t!("settings_note_placeholder"),
                &f.note,
                |s| &mut s.settings.note,
                |s| s.add_note(None),
            ))
            .child(
                button(p, "note-add", t!("settings_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.add_note(None)),
            ),
    );
    card(p, "notes-you", Some(t!("settings_notes_you")), Some(hint), rows)
}

/// The row that opens and folds the rest of the page.
fn advanced_toggle(p: &Pal, open: bool) -> El {
    let glyph = icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 });
    let toggle = item(p, "memory-advanced-toggle", None, t!("botpage_advanced"), Some(t!("settings_memory_advanced_hint").into()), vec![glyph])
        .role("button")
        .label(t!("botpage_advanced"))
        .hover(p.layer2)
        .on_press(|s: &mut Host| s.settings.memory_page.advanced = !s.settings.memory_page.advanced);
    card(p, "memory-advanced", None, None, vec![toggle])
}

/// The person's bots, each row opening the notes that bot keeps itself.
fn bots(s: &Host, p: &Pal) -> Option<El> {
    let rows: Vec<El> = s
        .store
        .bots()
        .iter()
        .filter(|b| b.archived != Some(true))
        .map(|b| {
            let id = b.id.clone();
            item(
                p,
                &format!("bot-notes-{}", b.id),
                Some(el().key("face").w(28.0).h(28.0).child(shell::avatar(b, 28.0))),
                b.name.clone(),
                crate::learned::counts(s, &b.id),
                vec![icon(&shell::CHEVRON_RIGHT, 16.0).mirror_in_rtl().color(p.muted)],
            )
            .role("button")
            .label(t!("settings_bot_notes_label", name = b.name))
            .hover(p.layer2)
            .on_press(move |s: &mut Host| s.open_bot_notes(&id))
        })
        .collect();
    (!rows.is_empty()).then(|| card(p, "notes-bots", Some(t!("settings_notes_bots")), Some(t!("settings_notes_bots_hint").into()), rows))
}

impl Host {
    /// The Memory page with its rarely needed cards open, where a bot's own notes are reached from.
    pub(crate) fn open_memory_advanced(&mut self) {
        self.open_settings();
        self.open_tab(Tab::Memory);
        self.settings.memory_page.advanced = true;
    }
}
