//! The Memory page's settings that belong to the person: how often a bot goes over a chat to update its notes, whether
//! quiet chats are looked over for what the person still has to see to, and the hours they are reminded in. The
//! embeddings model that lets a bot find a note by what it means is set with the other AI services.

use crate::panels::Loaded;
use crate::settings::{card, choose, item, label_at};
use crate::text::t;
use crate::Host;
use protocol::{EditMemorySettings, MemorySettings};
use rune::{El, row};
use session_view::palette::Pal;

/// How a bot's review of a chat may be spaced, in the person's turns; 0 is never. The server holds the same list.
const REVIEW_CHOICES: [u32; 4] = [0, 10, 20, 40];

fn review_label(every: u32) -> String {
    if every == 0 { t!("settings_memory_review_off").to_owned() } else { t!("settings_memory_review_every", n = every) }
}

pub(crate) fn cards(s: &Host, p: &Pal) -> Vec<El> {
    let Some(memory) = &s.settings.memory else { return vec![] };
    let labels: Vec<String> = REVIEW_CHOICES.iter().map(|n| review_label(*n)).collect();
    let current = label_at(&labels.iter().map(String::as_str).collect::<Vec<_>>(), REVIEW_CHOICES.iter().position(|n| *n == memory.review_every).unwrap_or(2)).to_owned();
    let picked = labels.clone();
    let review = item(
        p,
        "memory-review",
        None,
        t!("settings_memory_review"),
        Some(t!("settings_memory_review_hint").into()),
        vec![choose(s, p, "memory-review-every", t!("settings_memory_review"), &labels, &current, move |s, chosen| {
            if let Some(at) = picked.iter().position(|l| l == chosen)
                && let Some(n) = REVIEW_CHOICES.get(at)
            {
                s.save_memory(EditMemorySettings { review_every: Some(*n), ..Default::default() });
            }
        })],
    );
    // A server with levels has these beside them, in General.
    let rest = if memory.proactivity.is_some() { vec![] } else { [vec![loose_ends_line(p, memory)], reminder_hours(s, p, memory)].concat() };
    vec![card(p, "memory-review-card", Some(t!("settings_memory_review_title")), None, [vec![review], rest].concat())]
}

/// Whether quiet chats are looked over for what the person still has to see to.
pub(crate) fn loose_ends_line(p: &Pal, memory: &MemorySettings) -> El {
    let on = memory.loose_ends;
    item(
        p,
        "memory-loose-ends",
        None,
        t!("settings_memory_loose_ends"),
        Some(t!("settings_memory_loose_ends_hint").into()),
        vec![
            row()
                .key("memory-loose-ends-toggle")
                .role("switch")
                .label(t!("settings_memory_loose_ends").to_owned())
                .child(crate::shell::switch(p, "memory-loose-ends-switch", on))
                .on_press(move |s: &mut Host| s.save_memory(EditMemorySettings { loose_ends: Some(!on), ..Default::default() })),
        ],
    )
}

/// The first and the last hour the person is reminded in, each offered only on its side of the other. None from a
/// server that keeps none.
pub(crate) fn reminder_hours(s: &Host, p: &Pal, memory: &MemorySettings) -> Vec<El> {
    let (Some(from), Some(until)) = (memory.remind_from, memory.remind_until) else { return vec![] };
    let row = |key: &'static str, select: &'static str, title: &'static str, hint: Option<&'static str>, hours: std::ops::Range<u8>, now: u8, change: fn(u8) -> EditMemorySettings| {
        let labels: Vec<String> = hours.clone().map(hour_label).collect();
        let picked = labels.clone();
        let control = choose(s, p, select, title, &labels, &hour_label(now), move |s, chosen| {
            if let Some(hour) = picked.iter().position(|l| l == chosen).and_then(|at| hours.clone().nth(at)) {
                s.save_memory(EditMemorySettings { timezone: client::today::local_zone(), ..change(hour) });
            }
        });
        item(p, key, None, title, hint.map(Into::into), vec![control])
    };
    vec![
        row("memory-remind-from", "memory-remind-from-hour", t!("settings_memory_remind_from"), Some(t!("settings_memory_remind_hint")), 0..until, from, |h| EditMemorySettings { remind_from: Some(h), ..Default::default() }),
        row("memory-remind-until", "memory-remind-until-hour", t!("settings_memory_remind_until"), None, from + 1..24, until, |h| EditMemorySettings { remind_until: Some(h), ..Default::default() }),
    ]
}

fn hour_label(hour: u8) -> String {
    format!("{hour:02}:00")
}

impl Host {
    /// The Memory page as the settings open: its rarely needed cards folded, and what it shows read.
    pub(crate) fn opening_memory(&mut self) {
        let page = &mut self.settings.memory_page;
        (page.advanced, page.history_all, page.reading) = (false, false, Default::default());
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Memory(api.memory_settings().await?)) });
        crate::learned::load(self);
        crate::memory_flags::load(self);
    }

    /// Saves what changed; the server's words answer a model it cannot use.
    pub(crate) fn save_memory(&self, change: EditMemorySettings) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Memory(api.edit_memory_settings(&change).await?)) });
    }
}
