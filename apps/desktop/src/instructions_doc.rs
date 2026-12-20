//! A bot's instructions taken from a document at an address, on its page: the address, when it was read and a
//! button to read it now, and the document's changed text, line by line against the instructions, to take or turn
//! down. The bot follows only what was taken.

use protocol::Bot;
use rune::tok::type_;
use rune::{El, TextStyle, col, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::panels::{BotPanel, Loaded};
use crate::text::t;
use crate::{Host, Incoming, shell};

/// The most changed lines shown; a document rewritten whole is read at its address.
const LINES_SHOWN: usize = 200;

/// The address field, how the last reading went, and the text waiting for a yes.
pub(crate) fn field(p: &Pal, f: &BotPanel, bot: Option<&Bot>, now: i64) -> El {
    let doc = bot.and_then(|b| b.instructions_doc.as_ref());
    let address = el().key("instructions-doc-field").grow(1.0).min_w(0.0).child(input(
        p,
        "instructions-doc",
        t!("bot_form_instructions_doc"),
        "https://github.com/…/BOT.md",
        &f.instructions_url,
        false,
        |s| &mut s.bot_panel.instructions_url,
    ));
    let mut line = row().key("instructions-doc-row").w_full().gap(8.0).center_y().child(address);
    // Read now only what is saved: an address still being written is read when the page is saved.
    if doc.is_some_and(|d| d.url == f.instructions_url.text.trim()) {
        line = line.child(
            button(p, "instructions-doc-check", t!("bot_form_instructions_doc_check"), Variant::Neutral, None, !f.busy)
                .on_press(|s: &mut Host| s.check_instructions()),
        );
    }
    let mut out = labelled(p, "instructions-doc", t!("bot_form_instructions_doc"), Some(t!("bot_form_instructions_doc_hint"))).child(line);
    let Some(doc) = doc else { return out };
    let (said, color) = match (&doc.error, doc.checked_at) {
        (Some(why), _) => (t!("bot_form_instructions_doc_failed", error = why), p.danger),
        (None, Some(at)) => (t!("bot_form_instructions_doc_read", when = shell::short_time(at, now)), p.muted),
        (None, None) => (t!("bot_form_instructions_doc_unread").to_owned(), p.muted),
    };
    out = out.child(text(said).key("instructions-doc-status").font(type_::LABEL).color(color).wrap());
    if let Some(pending) = &doc.pending {
        out = out.child(waiting(p, f, bot.and_then(|b| b.instructions.as_deref()).unwrap_or(""), pending));
    }
    out
}

/// The document's text that waits, as lines taken out of the instructions and put in, with a yes and a no.
fn waiting(p: &Pal, f: &BotPanel, now: &str, pending: &str) -> El {
    let changes = line_changes(now, pending);
    let mut lines = col().key("instructions-doc-diff").w_full().gap(2.0);
    for (i, (change, line)) in changes.iter().filter(|(c, _)| *c != Change::Same).take(LINES_SHOWN).enumerate() {
        let (mark, color) = if *change == Change::Added { ("+ ", p.success) } else { ("− ", p.danger) };
        lines = lines.child(text(format!("{mark}{line}")).key(format!("diff-{i}")).font(type_::LABEL).color(color).wrap());
    }
    let (expected, declined) = (pending.to_owned(), pending.to_owned());
    col()
        .key("instructions-doc-waiting")
        .w_full()
        .gap(10.0)
        .px(16.0)
        .py(12.0)
        .radius(16.0)
        .fill(shell::soft(p))
        .child(text(t!("bot_form_instructions_doc_changed")).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(t!("bot_form_instructions_doc_changed_hint")).font(type_::LABEL).color(p.muted).wrap())
        .child(lines)
        .child(
            row()
                .key("instructions-doc-answer")
                .gap(8.0)
                .child(
                    button(p, "instructions-doc-accept", t!("bot_form_instructions_doc_accept"), Variant::Neutral, None, !f.busy)
                        .on_press(move |s: &mut Host| s.accept_instructions(expected.clone())),
                )
                .child(
                    button(p, "instructions-doc-decline", t!("bot_form_instructions_doc_decline"), Variant::GhostMuted, None, !f.busy)
                        .on_press(move |s: &mut Host| s.decline_instructions(declined.clone())),
                ),
        )
}

/// The instructions, shown and not written, while a document gives them.
pub(crate) fn from_doc(p: &Pal, instructions: &str) -> El {
    let words = if instructions.trim().is_empty() { t!("bot_form_instructions_doc_none").to_owned() } else { instructions.to_owned() };
    labelled(p, "instructions", t!("botpage_instructions"), Some(t!("bot_form_instructions_from_doc"))).child(
        el().key("instructions-read")
            .w_full()
            .px(12.0)
            .py(9.0)
            .radius(12.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .child(text(words).font(type_::BODY).color(p.muted).wrap()),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Change {
    Same,
    Removed,
    Added,
}

/// `new` against `old`, line by line: the longest run of lines both keep stays, the rest is taken out or put in.
pub(crate) fn line_changes<'a>(old: &'a str, new: &'a str) -> Vec<(Change, &'a str)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    // How many lines from each point on both keep, row by row in one flat table.
    let width = b.len() + 1;
    let mut kept = vec![0u32; (a.len() + 1) * width];
    let cell = |kept: &[u32], i: usize, j: usize| kept.get(i * width + j).copied().unwrap_or(0);
    for (i, x) in a.iter().enumerate().rev() {
        for (j, y) in b.iter().enumerate().rev() {
            let n = if x == y { cell(&kept, i + 1, j + 1) + 1 } else { cell(&kept, i + 1, j).max(cell(&kept, i, j + 1)) };
            if let Some(slot) = kept.get_mut(i * width + j) {
                *slot = n;
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while let (Some(&x), Some(&y)) = (a.get(i), b.get(j)) {
        if x == y {
            out.push((Change::Same, x));
            (i, j) = (i + 1, j + 1);
        } else if cell(&kept, i + 1, j) >= cell(&kept, i, j + 1) {
            out.push((Change::Removed, x));
            i += 1;
        } else {
            out.push((Change::Added, y));
            j += 1;
        }
    }
    out.extend(a.iter().skip(i).map(|l| (Change::Removed, *l)));
    out.extend(b.iter().skip(j).map(|l| (Change::Added, *l)));
    out
}

impl Host {
    /// Reads the bot's document now.
    pub(crate) fn check_instructions(&mut self) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.bot_panel.busy = true;
        self.spawn(async move {
            Some(Incoming::Panel(match api.check_instructions(&bot).await {
                Ok(bot) => Loaded::Saved(bot),
                Err(e) => Loaded::Refused(t!("botpage_not_saved", error = format!("{e:#}")), None),
            }))
        });
    }

    /// Takes the document's text the person saw as the bot's instructions.
    pub(crate) fn accept_instructions(&mut self, expected: String) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.bot_panel.busy = true;
        self.spawn(async move {
            Some(Incoming::Panel(match api.accept_instructions(&bot, &expected).await {
                Ok(bot) => Loaded::Saved(bot),
                Err(e) => Loaded::Refused(t!("botpage_not_saved", error = format!("{e:#}")), None),
            }))
        });
    }

    /// Turns down the document's text the person saw.
    pub(crate) fn decline_instructions(&mut self, expected: String) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.bot_panel.busy = true;
        self.spawn(async move {
            Some(Incoming::Panel(match api.decline_instructions(&bot, &expected).await {
                Ok(bot) => Loaded::Saved(bot),
                Err(e) => Loaded::Refused(t!("botpage_not_saved", error = format!("{e:#}")), None),
            }))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_document_shows_the_lines_taken_out_and_put_in() {
        let changes = line_changes("Kısa yaz.\nTürkçe yaz.\nKibar ol.", "Kısa yaz.\nİngilizce yaz.\nKibar ol.\nKaynak ver.");
        let changed: Vec<_> = changes.iter().filter(|(c, _)| *c != Change::Same).copied().collect();
        assert_eq!(changed, [(Change::Removed, "Türkçe yaz."), (Change::Added, "İngilizce yaz."), (Change::Added, "Kaynak ver.")]);
        assert_eq!(line_changes("", "Yeni.").as_slice(), [(Change::Added, "Yeni.")]);
    }
}
