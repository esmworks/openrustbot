//! What the person reads here is read on their phone too, and the other way round. A chat counts as read for the others
//! only when the person can have seen it: its window is in front, or the dock showed it, and they are at the computer.
//! An answer that comes in a window left open must stay new on the phone they took along.

use protocol::ChatRead;
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc;

/// How soon after they come back what a person has in front of them is told.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How long until a server that was not reached is told again.
const AGAIN: Duration = Duration::from_secs(10);
const ANSWER_WITHIN: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(crate) struct Reads {
    /// When each chat was last looked at, here or on another device, so a bot's newer words show as unread.
    pub(crate) seen: HashMap<String, i64>,
    /// How far each chat is read as far as the server knows, by what it said or was told from here.
    known: HashMap<String, i64>,
    tell: Option<mpsc::UnboundedSender<ChatRead>>,
}

impl Reads {
    /// Takes that `chat` is read up to `at`; false when that much was known.
    fn moves(&mut self, chat: &str, at: i64) -> bool {
        match self.known.get_mut(chat) {
            Some(known) if *known >= at => false,
            Some(known) => {
                *known = at;
                true
            }
            None => {
                self.known.insert(chat.to_owned(), at);
                true
            }
        }
    }

    /// Takes what the server said was read; true when that was news here, and past what this window had shown.
    fn hears(&mut self, read: &ChatRead) -> bool {
        let news = self.moves(&read.chat, read.at);
        let seen = self.seen.entry(read.chat.clone()).or_insert(0);
        let past = read.at > *seen;
        *seen = read.at.max(*seen);
        news && past
    }

    pub(crate) fn forget(&mut self, chat: &str) {
        self.seen.remove(chat);
        self.known.remove(chat);
    }
}

impl crate::Host {
    /// The person has what `chat` holds in front of them: the server is told, once they are at the computer.
    pub(crate) fn tell_read(&mut self, chat: &str) {
        // Under the opening screen nothing is seen, and the chat it opens on may still change. A headless look at the
        // window is no person's.
        if rune::is_headless() || !self.chat_chosen || crate::arriving::shown(self) {
            return;
        }
        let Some(at) = self.store.messages(chat).last().map(|m| m.created_at) else { return };
        let Some(rt) = &self.runtime else { return };
        if !self.reads.moves(chat, at) {
            return;
        }
        let tell = self.reads.tell.get_or_insert_with(|| {
            let (tell, owed) = mpsc::unbounded_channel();
            let api = self.api.clone();
            let send = move |chat: String, at| {
                let api = api.clone();
                async move {
                    match tokio::time::timeout(ANSWER_WITHIN, api.read_chat(&chat, at)).await {
                        Err(_) => false,
                        // Refused, it would be again: the chat is gone, or the server is from before this.
                        Ok(told) => !told.is_err_and(|e| client::unreached(&e)),
                    }
                }
            };
            rt.spawn(report(owed, crate::at_computer::here, send, (LOOK_EVERY, AGAIN)));
            tell
        });
        let _ = tell.send(ChatRead { chat: chat.to_owned(), at });
    }

    /// The server said how far the person has read, on whichever device. A chat marked as unread here stays so until
    /// something newer than what was read before the mark is read elsewhere.
    pub(crate) fn heard_reads(&mut self, reads: &[ChatRead]) {
        for read in reads {
            if self.reads.hears(read) {
                self.marked_unread.remove(&read.chat);
            }
        }
    }
}

/// Tells the server what was read, for as long as the window is on it: `send` is false when it was not reached. What
/// waits for the person to be `here`, looked at every `look`, or for the server, asked `again` after that long, is told
/// once, at its last.
async fn report<F: Future<Output = bool>>(
    mut owed: mpsc::UnboundedReceiver<ChatRead>,
    here: impl Fn() -> bool,
    send: impl Fn(String, i64) -> F,
    (look, again): (Duration, Duration),
) {
    let mut waits: HashMap<String, i64> = HashMap::new();
    loop {
        let next = match waits.iter().next().map(|(chat, at)| (chat.clone(), *at)) {
            None => owed.recv().await,
            Some((chat, at)) => {
                let pause = if !here() {
                    look
                } else if send(chat.clone(), at).await {
                    waits.remove(&chat);
                    Duration::ZERO
                } else {
                    again
                };
                match tokio::time::timeout(pause, owed.recv()).await {
                    Ok(next) => next,
                    Err(_) => continue,
                }
            }
        };
        // The window left the server.
        let Some(read) = next else { return };
        let at = waits.entry(read.chat).or_insert(read.at);
        *at = (*at).max(read.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_told_of_only_when_more_of_it_was_read() {
        let mut reads = Reads::default();
        assert!(reads.moves("c", 5));
        assert!(!reads.moves("c", 5), "told already, or heard from the server");
        assert!(!reads.moves("c", 3));
        assert!(reads.moves("c", 6) && reads.moves("d", 1));
        reads.forget("c");
        assert!(reads.moves("c", 1));
    }

    #[test]
    fn what_another_device_read_moves_the_line_on_and_is_not_told_back() {
        let mut reads = Reads::default();
        reads.seen.insert("c".into(), 10);
        let read = |at| ChatRead { chat: "c".into(), at };
        assert!(!reads.hears(&read(8)) && reads.seen["c"] == 10, "seen further here: a mark set since stays");
        assert!(reads.hears(&read(12)) && reads.seen["c"] == 12);
        assert!(!reads.hears(&read(12)), "said again on connecting anew");
        assert!(!reads.moves("c", 12), "the server knows");
    }

    #[tokio::test]
    async fn what_comes_while_the_person_is_away_is_told_once_they_are_back_and_again_until_it_is_taken() {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        use std::sync::{Arc, Mutex};
        let (here, reached) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let told: Arc<Mutex<Vec<(String, i64)>>> = Arc::default();
        let (tell, owed) = mpsc::unbounded_channel();
        let (at, up, log) = (here.clone(), reached.clone(), told.clone());
        let send = move |chat, at| {
            let taken = up.load(Relaxed);
            log.lock().unwrap().push((chat, at));
            async move { taken }
        };
        let (look, again) = (Duration::from_millis(10), Duration::from_millis(400));
        let task = tokio::spawn(report(owed, move || at.load(Relaxed), send, (look, again)));
        let said = || std::mem::take(&mut *told.lock().unwrap());
        for at in [5, 9, 7] {
            tell.send(ChatRead { chat: "c".into(), at }).unwrap();
        }
        tokio::time::sleep(look * 10).await;
        assert_eq!(said(), [], "an answer in a window no one is at stays new on the phone");
        here.store(true, Relaxed);
        tokio::time::sleep(look * 10).await;
        assert_eq!(said(), [("c".to_owned(), 9)], "once, at its last");
        reached.store(true, Relaxed);
        tokio::time::sleep(again * 3).await;
        assert_eq!(said(), [("c".to_owned(), 9)], "again, as the server was not reached, and then no more");
        drop(tell);
        task.await.unwrap();
    }
}
