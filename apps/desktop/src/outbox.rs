//! Messages that did not reach the server, kept with their files: each shows over the composer of its chat with why,
//! to send again (as the same message, so the server never takes it twice), to take back into the composer, or to
//! let go. Without this, a message written offline went away with its files.

use crate::actions::button;
use crate::{Host, Incoming, shell, t};
use opencode_kit::model::Attachment;
use protocol::{Author, ChatMessage, MessageStatus, Part, Quoted};
use rune::tok::TextStyle;
use rune::{El, Tx, col, icon, row, text};
use session_view::palette::Pal;

/// A message on its way, or one that did not go.
#[derive(Clone)]
pub(crate) struct Unsent {
    pub(crate) chat: String,
    pub(crate) nonce: String,
    pub(crate) words: String,
    pub(crate) files: Vec<Attachment>,
    pub(crate) reply: Option<Quoted>,
    /// The chat on screen when this was written in the chat beside it: the bot is shown its latest messages.
    pub(crate) beside: Option<String>,
    /// Why it did not go; none while it is on its way.
    pub(crate) error: Option<String>,
    /// It was written while the app was not connected, so it goes by itself once the app is; one the server turned
    /// away waits for the person.
    pub(crate) offline: bool,
}

impl Host {
    /// Puts the message in the chat as on its way, and sends it.
    pub(crate) fn send_out(&mut self, unsent: Unsent) {
        let Some(me) = self.me.clone() else { return };
        let mut shown = Vec::new();
        if !unsent.words.is_empty() {
            shown.push(Part::Text { text: unsent.words.clone() });
        }
        shown.extend(unsent.files.iter().map(|f| Part::File { id: String::new(), name: f.name.clone(), mime: f.mime.clone(), size: f.bytes.len() as u64 }));
        self.store.add_pending(ChatMessage {
            id: format!("pending-{}", unsent.nonce),
            chat: unsent.chat.clone(),
            author: Author::Person { id: me.id, name: me.name },
            parts: shown,
            created_at: crate::now_ms(),
            turn: None,
            client_nonce: Some(unsent.nonce.clone()),
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: unsent.reply.clone(),
            event: None,
        });
        let (chat, nonce, words, files) = (unsent.chat.clone(), unsent.nonce.clone(), unsent.words.clone(), unsent.files.clone());
        let reply_to = unsent.reply.as_ref().map(|r| r.id.clone());
        let beside = unsent.beside.clone();
        let known = self.uploaded_ids(&files);
        self.outbox.retain(|u| u.nonce != unsent.nonce);
        self.outbox.push(Unsent { error: None, offline: false, ..unsent });
        let api = self.api.clone();
        self.spawn(async move {
            // Each file goes up first, unless it went when it was attached; the message then names them.
            let mut ids = Vec::new();
            for (f, known) in files.into_iter().zip(known) {
                if let Some(id) = known {
                    ids.push(id);
                    continue;
                }
                match api.upload(&f.name, &f.mime, f.bytes.to_vec()).await {
                    Ok(info) => ids.push(info.id),
                    Err(e) => return Some(Incoming::SendFailed { nonce, unreached: client::unreached(&e), error: format!("{}: {e:#}", f.name) }),
                }
            }
            match api.send_with_files(&chat, &nonce, &words, ids, reply_to, beside).await {
                Ok(sent) => Some(Incoming::Sent(nonce, Box::new(sent.message))),
                Err(e) => Some(Incoming::SendFailed { nonce, unreached: client::unreached(&e), error: format!("{e:#}") }),
            }
        });
    }

    /// The server took the message; the next one written offline in its chat goes after it.
    pub(crate) fn sent(&mut self, nonce: &str, message: protocol::ChatMessage) {
        self.outbox.retain(|u| u.nonce != nonce);
        self.store.sent(message);
        self.rebuild();
        self.send_written_offline();
    }

    /// Whether waiting messages hold off: before the app has read the server, or while its feed is cut. A message
    /// written meanwhile is still tried when the app has read the server, as the feed may be cut where requests go.
    fn offline(&self) -> bool {
        self.me.is_none() || !self.connected
    }

    /// The message did not go: its copy leaves the chat, and it waits over the composer with why.
    pub(crate) fn send_failed(&mut self, nonce: &str, error: &str, unreached: bool) {
        self.store.drop_pending(nonce);
        // With the feed cut and no answer from the server, it did not go for want of the server: it goes again once
        // the feed is back. A refusal the server gave is its own, and is shown as it said it.
        let offline = !self.connected && unreached;
        if let Some(u) = self.outbox.iter_mut().find(|u| u.nonce == nonce) {
            u.error = Some(if offline { t!("outbox_waits_for_connection").to_owned() } else { error.to_owned() });
            u.offline = offline;
            // The server may no longer have a file that went up early (or be another server): a retry sends it again.
            let gone: Vec<u64> = u.files.iter().map(crate::early_upload::key).collect();
            self.uploads.files.retain(|k, up| !(gone.contains(k) && matches!(up, crate::early_upload::Up::Done(_))));
        }
        self.rebuild();
    }

    /// Once connected: the messages written while it was not go, one at a time in each chat in the order they were
    /// written, each next one once the server took the one before; only to a chat this server has.
    pub(crate) fn send_written_offline(&mut self) {
        if self.offline() {
            return;
        }
        let mut next: Vec<Unsent> = Vec::new();
        for u in &self.outbox {
            let on_its_way = |c: &str| self.outbox.iter().any(|o| o.chat == c && !o.offline && o.error.is_none());
            if u.offline && !next.iter().any(|n| n.chat == u.chat) && !on_its_way(&u.chat) && self.store.chats().iter().any(|c| c.id == u.chat) {
                next.push(u.clone());
            }
        }
        for u in next {
            self.send_out(u);
        }
    }

    fn retry(&mut self, nonce: &str) {
        if self.me.is_none() {
            self.note_here(t!("main_send_offline").into());
        } else if let Some(u) = self.outbox.iter().find(|u| u.nonce == nonce).cloned() {
            self.send_out(u);
        }
        self.rebuild();
    }

    /// Back into the composer, when it is the chat open and its composer is empty; the files with it.
    fn take_back(&mut self, nonce: &str) {
        let Some(at) = self.outbox.iter().position(|u| u.nonce == nonce) else { return };
        if self.chat.as_deref() != self.outbox.get(at).map(|u| u.chat.as_str()) || !self.edit.text.trim().is_empty() {
            self.note_here(t!("outbox_composer_busy").into());
            return;
        }
        let u = self.outbox.remove(at);
        for f in u.files {
            session_view::composer::attachments::push_unique(&mut self.files, f);
        }
        self.rewound(&u.chat, u.words);
    }

    fn drop_unsent(&mut self, nonce: &str) {
        self.outbox.retain(|u| u.nonce != nonce);
        self.rebuild();
    }
}

/// What it says of a message: its words, or its files' names.
fn said(u: &Unsent) -> String {
    let words = u.words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() { u.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") } else { words }
}

/// Over the composer, the open chat's messages that did not go.
pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.as_deref()?;
    let failed: Vec<&Unsent> = s.outbox.iter().filter(|u| u.chat == chat && u.error.is_some()).collect();
    if failed.is_empty() {
        return None;
    }
    let mut out = col().key("outbox").mx(16.0).mb(8.0).gap(6.0);
    for u in failed {
        let (again, back, gone) = (u.nonce.clone(), u.nonce.clone(), u.nonce.clone());
        let why = u.error.clone().unwrap_or_default();
        out = out.child(
            row()
                .key(format!("unsent-{}", u.nonce))
                .w_full()
                .pl(12.0)
                .pr(6.0)
                .py(6.0)
                .gap(8.0)
                .radius(10.0)
                .fill(p.layer1)
                .border(1.0, p.border)
                .center_y()
                .child(icon(&shell::INFO, 14.0).color(p.muted))
                .child(
                    col()
                        .key("unsent-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(t!("outbox_not_sent", words = said(u))).font(TextStyle::new(13.0, 500.0)).color(p.text).truncate())
                        .child(text(why).font(TextStyle::new(12.0, 400.0)).color(p.muted).truncate()),
                )
                .child(button(p, "unsent-retry".into(), t!("outbox_retry"), &shell::ROTATE_CW).on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.retry(&again);
                    tx.instant();
                }))
                .child(button(p, "unsent-edit".into(), t!("outbox_edit"), &shell::PENCIL).on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.take_back(&back);
                    tx.instant();
                }))
                .child(button(p, "unsent-remove".into(), t!("outbox_remove"), &shell::X).on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.drop_unsent(&gone);
                    tx.instant();
                })),
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_did_not_go_is_named_by_its_words_or_else_its_files() {
        let file = Attachment { mime: "text/plain".into(), name: "a.txt".into(), bytes: Vec::new().into(), media: None };
        let u = Unsent { chat: "c".into(), nonce: "n".into(), words: "  two\n words ".into(), files: vec![file.clone()], reply: None, beside: None, error: None, offline: false };
        assert_eq!(said(&u), "two words");
        assert_eq!(said(&Unsent { words: String::new(), ..u }), "a.txt");
    }
}
