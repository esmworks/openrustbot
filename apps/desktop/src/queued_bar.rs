//! The person's messages the bot has yet to read, listed over the composer while its turn runs, each to have read now.
//! One that waits for a turn of its own can also be written again or let go; one the running turn is about to read
//! cannot. In the chat they sit below the turn and are easily scrolled past.

use crate::actions::button;
use crate::ui::{Ask, YesFor};
use crate::{Host, shell, t};
use protocol::{Author, ChatMessage, Part, WaitingMessage};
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

    pub(crate) fn send_now(&self, message: String) {
        let api = self.api.clone();
        self.act(async move {
            api.send_now(&message).await?;
            Ok(crate::panels::Loaded::Done)
        });
    }

    /// Has the bot read a waiting message now. Work the person did not just ask for is not cut unasked.
    fn ask_send_now(&mut self, chat: &str, message: String) {
        if !self.store.waits_behind_other_work(chat) {
            return self.send_now(message);
        }
        self.asking = Some(Ask::Yes {
            title: t!("queued_cut_title").into(),
            words: t!("queued_cut_words").into(),
            yes: t!("queued_now"),
            then: YesFor::SendNow(message),
        });
    }
}

/// The person's own messages of the open chat that the bot has yet to read, oldest first.
fn waiting(s: &Host) -> Vec<(&ChatMessage, &WaitingMessage)> {
    let Some(chat) = s.chat.as_deref() else { return vec![] };
    if s.store.live(chat).is_none() {
        return vec![];
    }
    let Some(me) = s.me.as_ref() else { return vec![] };
    s.store
        .messages(chat)
        .iter()
        .filter(|m| matches!(&m.author, Author::Person { id, .. } if *id == me.id))
        .filter_map(|m| Some((m, s.store.waiting(chat, &m.id)?)))
        .collect()
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.clone()?;
    let found = waiting(s);
    if found.is_empty() {
        return None;
    }
    let mut out = col().key("queued").mx(16.0).mb(8.0).gap(6.0).label(t!("queued_label").to_owned());
    for (m, waits) in found {
        out = out.child(line(p, &chat, m, waits.in_turn));
    }
    Some(out)
}

fn line(p: &Pal, chat: &str, m: &ChatMessage, in_turn: bool) -> El {
    let words = words_of(m);
    let shown = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = if in_turn { t!("queued_in_turn", words = shown) } else { t!("queued_waiting", words = shown) };
    let line = row()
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
        .child(text(shown).font(TextStyle::new(13.0, 500.0)).color(p.text).grow(1.0).min_w(0.0).truncate())
        .child(now_button(p, chat, &m.id));
    if in_turn {
        return line;
    }
    let (edit, gone) = ((chat.to_owned(), m.id.clone(), words), m.id.clone());
    line.child(button(p, "queued-edit".into(), t!("actions_edit_waiting"), &shell::PENCIL).on_press(move |s: &mut Host, tx: &mut Tx| {
        let (chat, message, words) = edit.clone();
        s.edit_waiting(chat, message, words);
        tx.instant();
    }))
    .child(button(p, "queued-delete".into(), t!("actions_delete"), &shell::TRASH).on_press(move |s: &mut Host, tx: &mut Tx| {
        crate::actions::ask_delete(s, gone.clone());
        tx.instant();
    }))
}

fn now_button(p: &Pal, chat: &str, message: &str) -> El {
    let (chat, message) = (chat.to_owned(), message.to_owned());
    row()
        .key("queued-now")
        .role("button")
        .label(t!("queued_now"))
        .h(24.0)
        .px(8.0)
        .radius(6.0)
        .center_y()
        .fill(p.layer3)
        .hover(p.layer2)
        .child(text(t!("queued_now")).font(TextStyle::new(12.0, 500.0)).color(p.text))
        .on_press(move |s: &mut Host, tx: &mut Tx| {
            s.ask_send_now(&chat, message.clone());
            tx.instant();
        })
}
