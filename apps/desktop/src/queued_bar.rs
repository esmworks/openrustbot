//! The person's messages that wait behind the running turn, listed over the composer while it runs, each to write
//! again or let go before the bot reads it. In the chat they sit below the turn and are easily scrolled past.

use crate::actions::button;
use crate::{Host, shell, t};
use protocol::{Author, ChatMessage, Part};
use rune::tok::TextStyle;
use rune::{El, Tx, col, icon, row, text};
use session_view::palette::Pal;

/// A message's own words, without the parts the app adds for itself.
pub(crate) fn words_of(m: &ChatMessage) -> String {
    m.parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if !text.starts_with(session_view::HOST_PART) => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl Host {
    /// Takes a waiting message out of the chat and puts its words back in the composer. It is deleted, not rewound,
    /// so a turn that ended meanwhile cannot turn this into taking the chat back to it.
    pub(crate) fn edit_waiting(&mut self, chat: String, message: String, words: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_message(&message).await?;
            Ok(crate::panels::Loaded::Rewound(chat, words))
        });
    }
}

/// The person's own messages of the open chat that wait their turn, oldest first.
fn waiting(s: &Host) -> Vec<&ChatMessage> {
    let Some(chat) = s.chat.as_deref() else { return vec![] };
    if s.store.live(chat).is_none() {
        return vec![];
    }
    let Some(me) = s.me.as_ref() else { return vec![] };
    let messages = s.store.messages(chat);
    messages
        .iter()
        .enumerate()
        .filter(|(at, m)| matches!(&m.author, Author::Person { id, .. } if *id == me.id) && crate::actions::waits_its_turn(messages, *at))
        .map(|(_, m)| m)
        .collect()
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.clone()?;
    let found = waiting(s);
    if found.is_empty() {
        return None;
    }
    let mut out = col().key("queued").mx(16.0).mb(8.0).gap(6.0).label(t!("queued_label").to_owned());
    for m in found {
        let words = words_of(m);
        let shown: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
        let (edit, gone) = ((chat.clone(), m.id.clone(), words.clone()), m.id.clone());
        out = out.child(
            row()
                .key(format!("queued-{}", m.id))
                .w_full()
                .pl(12.0)
                .pr(6.0)
                .py(6.0)
                .gap(8.0)
                .radius(10.0)
                .fill(p.layer1)
                .border(1.0, p.border)
                .center_y()
                .child(icon(&shell::CLOCK, 14.0).color(p.muted))
                .child(text(t!("queued_waiting", words = shown)).font(TextStyle::new(13.0, 500.0)).color(p.text).grow(1.0).min_w(0.0).truncate())
                .child(button(p, "queued-edit".into(), t!("actions_edit_waiting"), &shell::PENCIL).on_press(move |s: &mut Host, tx: &mut Tx| {
                    let (chat, message, words) = edit.clone();
                    s.edit_waiting(chat, message, words);
                    tx.instant();
                }))
                .child(button(p, "queued-delete".into(), t!("actions_delete"), &shell::TRASH).on_press(move |s: &mut Host, tx: &mut Tx| {
                    crate::actions::ask_delete(s, gone.clone());
                    tx.instant();
                })),
        );
    }
    Some(out)
}
