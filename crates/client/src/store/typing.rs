//! Who is writing in a chat now, and telling the others that the person is.

use super::ChatStore;
use protocol::{Author, ChatMessage, Person};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long someone shows as writing after they were last said to be: two of the reports sent while they write, so one
/// that comes late does not make the line blink.
const SHOWN: Duration = Duration::from_secs(6);
/// How often the server is told that the person still writes.
const SAY_EVERY: Duration = Duration::from_secs(3);

/// Those writing in each chat, the one who began first ahead, with when each was last said to write.
#[derive(Debug, Default)]
pub(super) struct Typing(HashMap<String, Vec<(Person, Instant)>>);

impl Typing {
    pub(super) fn set(&mut self, chat: String, person: Person, on: bool, now: Instant) {
        if !on {
            return self.stop(&chat, &person.id);
        }
        let writers = self.0.entry(chat).or_default();
        match writers.iter_mut().find(|(p, _)| p.id == person.id) {
            Some(known) => *known = (person, now),
            None => writers.push((person, now)),
        }
    }

    fn stop(&mut self, chat: &str, person: &str) {
        if let Some(writers) = self.0.get_mut(chat) {
            writers.retain(|(p, _)| p.id != person);
            if writers.is_empty() {
                self.0.remove(chat);
            }
        }
    }

    /// What they wrote came: they no longer write it.
    pub(super) fn wrote(&mut self, message: &ChatMessage) {
        if let Author::Person { id, .. } = &message.author {
            self.stop(&message.chat, id);
        }
    }

    pub(super) fn forget(&mut self, chat: &str) {
        self.0.remove(chat);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    fn drop_old(&mut self, now: Instant) -> bool {
        let count = |t: &Self| t.0.values().map(Vec::len).sum::<usize>();
        let before = count(self);
        self.0.retain(|_, writers| {
            writers.retain(|(_, said)| now.saturating_duration_since(*said) < SHOWN);
            !writers.is_empty()
        });
        count(self) != before
    }

    fn next_end(&self, now: Instant) -> Option<Duration> {
        self.0.values().flatten().map(|(_, said)| (*said + SHOWN).saturating_duration_since(now)).min()
    }
}

impl ChatStore {
    /// Those writing in `chat` now, the one who began first ahead; never the person.
    pub fn typing(&self, chat: &str) -> impl Iterator<Item = &Person> {
        self.typing.0.get(chat).into_iter().flatten().map(|(person, _)| person)
    }

    /// Lets go of those not said to write for a while; whether there were any.
    pub fn drop_old_typing(&mut self) -> bool {
        self.typing.drop_old(Instant::now())
    }

    /// How long until the next of those writing is let go of unless said to write again; none while no one writes.
    pub fn typing_ends_in(&self) -> Option<Duration> {
        self.typing.next_end(Instant::now())
    }

    /// Whether people besides the person read `chat`, who are told when the person writes in it.
    pub fn read_by_others(&self, chat: &str) -> bool {
        let Some(chat) = self.chats().iter().find(|c| c.id == chat) else { return false };
        match &chat.group {
            Some(group) => !group.people.is_empty(),
            None => chat.together == Some(true),
        }
    }
}

/// When the server is to be told that the person writes, so that it hears of it now and then and not of every key.
#[derive(Debug, Default)]
pub struct TypingTold {
    /// The chat last told of, and when; none once told that the person stopped, or sent it.
    last: Option<(String, Instant)>,
}

impl TypingTold {
    /// The person changed what they write in `chat`: what to tell the server now, if anything.
    pub fn changed(&mut self, chat: &str, empty: bool) -> Option<bool> {
        self.changed_at(chat, empty, Instant::now())
    }

    fn changed_at(&mut self, chat: &str, empty: bool, now: Instant) -> Option<bool> {
        let said = self.last.as_ref().filter(|(c, _)| c == chat).map(|(_, at)| *at);
        if empty {
            self.last = self.last.take().filter(|(c, _)| c != chat);
            return said.map(|_| false);
        }
        if said.is_some_and(|at| now.saturating_duration_since(at) < SAY_EVERY) {
            return None;
        }
        self.last = Some((chat.to_owned(), now));
        Some(true)
    }

    /// The message was sent, which itself ends the writing for the others.
    pub fn sent(&mut self) {
        self.last = None;
    }
}

impl crate::Api {
    /// Tells the others who read `chat` that the person writes in it, or stopped without sending.
    pub async fn set_typing(&self, chat: &str, on: bool) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/chats/{chat}/typing"))).json(&protocol::SetTyping { on })).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    fn person(id: &str) -> Person {
        Person { id: id.into(), name: id.to_uppercase() }
    }

    fn writes(id: &str, on: bool) -> ServerMsg {
        ServerMsg::Typing { chat: "c".into(), person: person(id), on }
    }

    fn names(s: &ChatStore) -> Vec<&str> {
        s.typing("c").map(|p| p.name.as_str()).collect()
    }

    fn message(id: &str, by: Author) -> ServerMsg {
        let message = serde_json::json!({ "id": id, "chat": "c", "author": by, "parts": [], "createdAt": 1, "status": "done" });
        ServerMsg::Message { rev: 1, message: serde_json::from_value(message).unwrap(), about: None, hushed: false }
    }

    #[test]
    fn someone_shows_as_writing_until_they_stop_or_their_message_comes() {
        let mut s = ChatStore::default();
        let before = s.changes();
        s.apply(writes("ada", true));
        s.apply(writes("bo", true));
        s.apply(writes("ada", true));
        assert_eq!(names(&s), ["ADA", "BO"]);
        assert_eq!(s.changes(), before, "nothing the lists are worked out from moved");
        s.apply(writes("bo", false));
        assert_eq!(names(&s), ["ADA"]);
        // A bot's words end no one's writing; their own do.
        s.apply(message("m1", Author::Bot { id: "ada".into(), name: "Bot".into() }));
        assert_eq!(names(&s), ["ADA"]);
        s.apply(message("m2", Author::Person { id: "ada".into(), name: "Ada".into() }));
        assert!(names(&s).is_empty() && s.typing_ends_in().is_none());
        // A change to a message sent before, such as a reaction to it, says nothing of what they write now.
        s.apply(writes("ada", true));
        s.apply(message("m2", Author::Person { id: "ada".into(), name: "Ada".into() }));
        assert_eq!(names(&s), ["ADA"]);
        s.apply(ServerMsg::Hello { rev: 1, min_app: String::new(), server_version: String::new() });
        assert!(names(&s).is_empty());
    }

    #[test]
    fn someone_no_longer_heard_of_is_let_go() {
        let (mut t, start) = (Typing::default(), Instant::now());
        t.set("c".into(), person("ada"), true, start);
        t.set("c".into(), person("bo"), true, start + SAY_EVERY);
        assert_eq!(t.next_end(start), Some(SHOWN));
        assert!(!t.drop_old(start + SAY_EVERY));
        assert!(t.drop_old(start + SHOWN));
        assert_eq!(t.next_end(start + SHOWN), Some(SAY_EVERY));
        assert!(t.drop_old(start + SHOWN + SAY_EVERY));
        assert!(t.0.is_empty());
    }

    #[test]
    fn the_server_hears_of_writing_now_and_then_and_of_an_emptied_box_once() {
        let (mut told, start) = (TypingTold::default(), Instant::now());
        assert_eq!(told.changed_at("c", true, start), None, "nothing was written yet");
        assert_eq!(told.changed_at("c", false, start), Some(true));
        assert_eq!(told.changed_at("c", false, start + Duration::from_secs(1)), None);
        assert_eq!(told.changed_at("c", false, start + SAY_EVERY), Some(true));
        assert_eq!(told.changed_at("d", false, start + SAY_EVERY), Some(true), "another chat is told at once");
        assert_eq!(told.changed_at("d", true, start + SAY_EVERY), Some(false));
        assert_eq!(told.changed_at("d", true, start + SAY_EVERY), None);
        told.changed_at("d", false, start + SAY_EVERY);
        told.sent();
        assert_eq!(told.changed_at("d", false, start + SAY_EVERY), Some(true), "the next message is told of at once");
    }

    #[test]
    fn a_chat_is_told_of_only_where_others_read_it() {
        let mut s = ChatStore::default();
        let group = |people: Vec<Person>| Some(protocol::GroupInfo { people, ..Default::default() });
        let chat = |id: &str| protocol::Chat { id: id.into(), ..Default::default() };
        s.set_catalog(vec![], vec![], vec![
            chat("own"),
            protocol::Chat { group: group(vec![]), ..chat("bots") },
            protocol::Chat { group: group(vec![person("bo")]), ..chat("team") },
            protocol::Chat { together: Some(true), ..chat("shared") },
        ]);
        let told: Vec<bool> = ["own", "bots", "team", "shared", "gone"].iter().map(|c| s.read_by_others(c)).collect();
        assert_eq!(told, [false, false, true, true, false]);
    }
}
