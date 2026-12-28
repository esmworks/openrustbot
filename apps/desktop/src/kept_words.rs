//! What the person wrote and did not send yet: the drafts of their chats and the messages waiting to go. Kept on this
//! computer, so a restart (an update, a crash, the computer going off) does not take them. They are written a second
//! after the last change and once more as the app quits.
//!
//! Only words are kept. A file put with a message can be large, and a voice note's promise is that nothing of it stays
//! on the disk (`voice`), so a message that had files does not go by itself after a restart: it waits and says that they
//! are gone. A password a card asks for is never written here. The file is the person's alone (0600), and holds what
//! each account wrote apart, by its id, as one app may be opened on several servers.

use crate::outbox::Unsent;
use crate::{Host, t};
use protocol::Quoted;
use rune::{TextEdit, Tx};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// How long after a change the words are written, so a sentence being typed is not written at each letter.
const SETTLE: f64 = 1.0;
/// How long the words of an account not opened any more are kept.
const FORGET_AFTER: i64 = 90 * 86_400_000;

/// What is to be written and where, until it is.
static PENDING: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

/// What the disk holds, and when the next change goes there.
#[derive(Default)]
pub(crate) struct Kept {
    /// What was last handed over to be written.
    last: Value,
    due: Option<f64>,
}

/// Where the words are kept: beside this computer's choices. None for a scripted run that names no file of its own, so
/// it neither shows nor changes what the person using the app wrote.
fn file() -> Option<PathBuf> {
    let own = std::env::args().any(|a| a == "--prefs");
    (own || !(cfg!(test) || rune::is_headless())).then(|| crate::prefs::file().with_file_name(if own { "scripted-unsent.json" } else { "desktop-unsent.json" }))
}

/// Writes what waits to be written, now.
pub(crate) fn flush() {
    let Some((file, text)) = PENDING.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    if let Err(e) = crate::servers::write_private(&file, &text) {
        crate::tracing_note(&format!("what is written and not sent could not be kept: {e}"));
    }
}

fn read(file: &Path) -> Map<String, Value> {
    std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// The text of the file `all` with `words` as those of `person`, without the accounts last written long before `now`.
fn with(mut all: Map<String, Value>, person: &str, words: &Value, now: i64) -> String {
    all.retain(|_, kept| kept["at"].as_i64().is_some_and(|at| now - at < FORGET_AFTER));
    all.remove(person);
    if let Value::Object(words) = words {
        let mut words = words.clone();
        words.insert("at".into(), now.into());
        all.insert(person.to_owned(), words.into());
    }
    Value::Object(all).to_string()
}

/// What is kept of these drafts and unsent messages; null when there is nothing.
fn words<'a>(drafts: impl Iterator<Item = (&'a str, &'a str)>, unsent: &[Unsent]) -> Value {
    let mut chats: Vec<(&str, &str)> = drafts.filter(|(_, words)| !words.trim().is_empty()).collect();
    chats.sort_unstable();
    let drafts: Map<String, Value> = chats.into_iter().map(|(chat, words)| (chat.to_owned(), words.into())).collect();
    let unsent: Vec<Value> = unsent
        .iter()
        .filter(|u| !u.words.is_empty())
        .map(|u| {
            json!({
                "chat": u.chat, "nonce": u.nonce, "words": u.words, "beside": u.beside, "files": !u.files.is_empty(),
                "reply": u.reply.as_ref().map(|r| json!({ "id": r.id, "text": r.text })),
                // One on its way as the app quits goes again: it is the same message to the server, which takes it once.
                "error": if u.offline { None } else { u.error.as_deref() },
            })
        })
        .collect();
    if drafts.is_empty() && unsent.is_empty() { Value::Null } else { json!({ "drafts": drafts, "unsent": unsent }) }
}

/// The drafts and the unsent messages in `kept`, of the chats that are still there.
fn read_back(kept: &Value, known: impl Fn(&str) -> bool) -> (Vec<(String, String)>, Vec<Unsent>) {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let drafts = kept["drafts"].as_object().into_iter().flatten().filter(|(chat, _)| known(chat)).filter_map(|(chat, words)| Some((chat.clone(), text(words)?))).collect();
    let unsent = kept["unsent"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let error = if u["files"] == true { Some(t!("outbox_files_gone").to_owned()) } else { text(&u["error"]) };
            Some(Unsent {
                chat: text(&u["chat"]).filter(|c| known(c))?,
                nonce: text(&u["nonce"])?,
                words: text(&u["words"])?,
                files: Vec::new(),
                reply: u.pointer("/reply/id").and_then(text).map(|id| Quoted { id, text: u.pointer("/reply/text").and_then(text).unwrap_or_default() }),
                beside: text(&u["beside"]),
                offline: error.is_none(),
                error: error.or_else(|| Some(t!("outbox_waits_for_connection").to_owned())),
            })
        })
        .collect();
    (drafts, unsent)
}

impl Host {
    /// The server said who the person is: what they wrote before the app closed is back, in its chats.
    pub(crate) fn bring_words_back(&mut self) {
        let (Some(file), Some(me)) = (file(), &self.me) else { return };
        // A server left a moment ago may be opened again before its words were written.
        flush();
        let kept = read(&file).remove(&me.id).unwrap_or_default();
        let (drafts, unsent) = read_back(&kept, |chat| self.store.chats().iter().any(|c| c.id == chat));
        for (chat, words) in drafts {
            if self.chat.as_deref() != Some(chat.as_str()) {
                self.drafts.entry(chat).or_insert_with(|| (words, Vec::new()));
            } else if self.edit.text.is_empty() && !self.edit.is_secure() {
                self.edit = TextEdit::new(&words);
            }
        }
        for u in unsent {
            if !self.outbox.iter().any(|o| o.nonce == u.nonce) {
                self.outbox.push(u);
            }
        }
        self.kept.last = self.words_now();
    }

    /// The server the window leaves is forgotten, and what was written there with it.
    pub(crate) fn let_words_go(&self) {
        let (Some(file), Some(me)) = (file(), &self.me) else { return };
        let text = with(read(&file), &me.id, &Value::Null, self.now_ms);
        *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some((file, text));
        flush();
    }

    fn words_now(&self) -> Value {
        // What is being written, in the chat on screen and in the one beside it, is not among the drafts.
        let here = self.chat.as_deref().filter(|_| !self.edit.is_secure()).map(|chat| (chat, self.edit.text.as_str()));
        let beside = self.side.as_ref().filter(|x| !x.edit.is_secure()).map(|x| (x.chat.as_str(), x.edit.text.as_str()));
        let left = self.drafts.iter().map(|(chat, (words, _))| (chat.as_str(), words.as_str()));
        words(left.chain(beside).chain(here), &self.outbox)
    }

    /// Hands what changed over to be written, and has it written once the person pauses.
    pub(crate) fn keep_words(&mut self, now: f64, tx: &mut Tx) {
        let (Some(file), Some(me)) = (file(), &self.me) else { return };
        let words = self.words_now();
        if words != self.kept.last {
            let text = with(read(&file), &me.id, &words, self.now_ms);
            *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some((file, text));
            self.kept.last = words;
            self.kept.due = Some(now + SETTLE);
        }
        match self.kept.due {
            Some(due) if now >= due => {
                self.kept.due = None;
                flush();
            }
            Some(due) => tx.wake_at(due),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencode_kit::model::Attachment;

    fn unsent(nonce: &str, words: &str) -> Unsent {
        Unsent { chat: "a".into(), nonce: nonce.into(), words: words.into(), files: vec![], reply: None, beside: None, error: None, offline: false }
    }

    #[test]
    fn what_was_written_comes_back_after_a_restart() {
        let voice = Attachment { mime: "audio/mp4".into(), name: "voice-1.m4a".into(), bytes: b"the voice".to_vec().into(), media: None };
        let reply = Some(Quoted { id: "m1".into(), text: "Which day?".into() });
        let out = [
            Unsent { reply, ..unsent("n1", "Monday") },
            Unsent { error: Some("too long".into()), ..unsent("n2", "a book") },
            Unsent { files: vec![voice], ..unsent("n3", "listen") },
        ];
        let kept = words([("a", "half a thought"), ("b", "  "), ("gone", "in a chat deleted since")].into_iter(), &out);
        let dir = std::env::temp_dir().join(format!("openrustbot-kept-words-{}", std::process::id()));
        let file = dir.join("unsent.json");
        let now = 100 * 86_400_000;
        crate::servers::write_private(&file, &with(Map::new(), "me", &kept, now)).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("voice"), "nothing of a voice note is written");

        let (drafts, back) = read_back(&read(&file)["me"], |chat| chat != "gone");
        assert_eq!(drafts, [("a".to_owned(), "half a thought".to_owned())]);
        let seen: Vec<_> = back.iter().map(|u| (u.nonce.as_str(), u.words.as_str(), u.offline)).collect();
        // One on its way goes again by itself; one refused, and one whose files are gone, wait for the person.
        assert_eq!(seen, [("n1", "Monday", true), ("n2", "a book", false), ("n3", "listen", false)]);
        assert_eq!(back[0].reply.as_ref().map(|r| r.id.as_str()), Some("m1"));
        assert_eq!(back[1].error.as_deref(), Some("too long"));
        assert_eq!(back[2].error.as_deref(), Some(t!("outbox_files_gone")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_account_has_its_own_words_and_an_old_one_is_let_go() {
        let day = 86_400_000;
        let one = words([("a", "mine")].into_iter(), &[]);
        let all = |text: &str| serde_json::from_str::<Map<String, Value>>(text).unwrap();
        let file = with(Map::new(), "me", &one, day);
        let file = with(all(&file), "other", &one, 50 * day);
        assert_eq!(all(&file).len(), 2);
        let file = with(all(&file), "other", &one, 100 * day);
        assert_eq!(all(&file).keys().collect::<Vec<_>>(), ["other"]);
        // Sent or cleared, nothing of it stays.
        assert_eq!(with(all(&file), "other", &words([("a", "")].into_iter(), &[]), 101 * day), "{}");
    }
}
