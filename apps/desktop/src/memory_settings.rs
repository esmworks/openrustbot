//! The Memory page's settings that belong to the person: how often a bot goes over a chat to update its notes, and
//! whether quiet chats are looked over for what the person still has to see to. The embeddings model that lets a bot
//! find a note by what it means is set with the other AI services.

use crate::panels::Loaded;
use crate::settings::{card, choose, item, label_at};
use crate::text::t;
use crate::Host;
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
                s.save_memory(None, Some(*n), None);
            }
        })],
    );
    let on = memory.loose_ends;
    let loose_ends = item(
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
                .on_press(move |s: &mut Host| s.save_memory(None, None, Some(!on))),
        ],
    );
    vec![card(p, "memory-review-card", Some(t!("settings_memory_review_title")), None, vec![review, loose_ends])]
}

impl Host {
    /// The Memory page as the settings open: its rarely needed cards folded, and what it shows read.
    pub(crate) fn opening_memory(&mut self) {
        let page = &mut self.settings.memory_page;
        (page.advanced, page.history_all, page.reading) = (false, false, Default::default());
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Memory(api.memory_settings().await?)) });
        crate::note_history::load(self);
        crate::memory_flags::load(self);
    }

    /// Saves what changed; the server's words answer a model it cannot use.
    pub(crate) fn save_memory(&self, embeddings: Option<String>, review_every: Option<u32>, loose_ends: Option<bool>) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Memory(api.edit_memory_settings(&protocol::EditMemorySettings { embeddings, review_every, loose_ends, ..Default::default() }).await?)) });
    }
}
