//! A bot's shared chat: its owner's chat with it that those the bot is shared with read and write in too, so a bot
//! handed to a colleague comes with the work done in it. Every other chat stays the person's who opened it.
//!
//! Who reads a shared chat follows from who the bot is shared with, so whatever changes that (its shares, its space,
//! the space's members) is told here: someone who comes gets the chat with its latest messages, as the feed only
//! brings them what is written later, and someone who goes hears that it is gone.

use super::*;
use std::collections::HashSet;

/// The messages someone new to a shared chat is sent, the newest ones.
const HISTORY: i64 = 300;

/// The people besides the owner who read a shared chat.
pub(super) struct Readers {
    chat: String,
    people: HashSet<String>,
}

impl Owners {
    /// Whether `bot` is shared with `person`: by name, with everyone, or through a space they are a member of. Someone
    /// who only manages the server may use a space's bot, but its shared chat is its members'.
    pub(super) fn reaches(&self, person: &str, bot: &str) -> bool {
        self.shares.get(bot).into_iter().flatten().any(|(p, level)| self.meant_for(person, p) && *level != ShareLevel::Unknown)
            || !self.guests.contains(person) && self.space_bots.get(bot).and_then(|s| self.spaces.get(s)).is_some_and(|s| s.members.iter().any(|m| m == person))
    }

    /// Whether `person` reads `chat` because it is its bot's shared one.
    pub(super) fn reads_together(&self, person: &str, chat: &str) -> bool {
        self.together.get(chat).is_some_and(|bot| self.reaches(person, bot))
    }
}

/// `chat` as someone it is shared with has it: where its owner keeps it in their own list is not theirs.
pub(super) fn for_reader(chat: &protocol::Chat) -> protocol::Chat {
    protocol::Chat { on_top: false, snoozed_until: None, archived: false, ..chat.clone() }
}

impl Hub {
    /// Whether the people the chat's bot is shared with read and write in the chat too.
    pub fn is_together(&self, chat: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).together.contains_key(chat)
    }

    /// Whether someone besides its owner reads the chat now, as its bot's shared one. An open chat stays open when the
    /// last of those the bot was shared with goes, and "everyone" may be the owner alone; then nobody does. Who is on
    /// the server is read each time, so someone who comes counts from their first moment. Not knowing counts as
    /// someone reading.
    pub async fn read_together(&self, chat: &str) -> bool {
        if !self.is_together(chat) {
            return false;
        }
        let people: Vec<String> = match sqlx::query_scalar("SELECT id FROM people WHERE removed_at IS NULL").fetch_all(&self.read).await {
            Ok(people) => people,
            Err(e) => {
                tracing::warn!(chat, "cannot read who reads a shared chat: {e:#}");
                return true;
            }
        };
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        people.iter().any(|p| owners.chats.get(chat) != Some(p) && owners.reads_together(p, chat))
    }

    /// Whether the last words a person wrote in the chat are its owner's: what they ask for is then theirs, though
    /// others write there too, also into a turn the owner started.
    pub async fn owner_wrote_last(&self, chat: &str) -> anyhow::Result<bool> {
        let last: Option<String> =
            sqlx::query_scalar("SELECT author_id FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at DESC, rowid DESC LIMIT 1").bind(chat).fetch_optional(&self.read).await?;
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(last.is_some() && owners.chats.get(chat) == last.as_ref())
    }

    /// The people besides its owner who wrote in the shared chat and still read it: those its news concerns. None for
    /// a chat that is not shared.
    pub async fn wrote_together(&self, chat: &str) -> anyhow::Result<Vec<String>> {
        if !self.is_together(chat) {
            return Ok(vec![]);
        }
        let wrote: Vec<String> = sqlx::query_scalar("SELECT DISTINCT author_id FROM messages WHERE chat = ? AND author_kind = 'person'").bind(chat).fetch_all(&self.read).await?;
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(wrote.into_iter().filter(|p| owners.chats.get(chat) != Some(p) && owners.reads_together(p, chat)).collect())
    }

    /// The shared chats `person` reads that are not their own.
    pub fn together_with(&self, person: &str) -> Vec<String> {
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.together.keys().filter(|c| owners.chats.get(*c).is_some_and(|o| o != person) && owners.reads_together(person, c)).cloned().collect()
    }

    /// The shared chats `person` reads, their own among them: what others sent there is theirs to open too.
    pub fn shared_chats_of(&self, person: &str) -> Vec<String> {
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.together.keys().filter(|c| owners.sees(person, c)).cloned().collect()
    }

    /// Opens the owner's main chat with `bot` to those it is about to be shared with, unless they have said before
    /// which way they want it. The chat that was opened.
    pub async fn open_main_together(&self, owner: &str, bot: &str) -> anyhow::Result<Option<String>> {
        let said: Option<i64> = sqlx::query_scalar("SELECT 1 FROM chats WHERE bot = ? AND owner = ? AND together IS NOT NULL LIMIT 1").bind(bot).bind(owner).fetch_optional(&self.read).await?;
        if said.is_none()
            && let Some(main) = self.main_chat(owner, bot).await?
        {
            self.set_together(&main, true).await?;
            return Ok(Some(main));
        }
        Ok(None)
    }

    /// Opens a chat to those its bot is shared with, or keeps it to its owner.
    pub async fn set_together(&self, chat: &str, on: bool) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let bot: String = sqlx::query_scalar("SELECT bot FROM chats WHERE id = ?").bind(chat).fetch_one(&mut inner.conn).await?;
        let before = self.readers(&mut inner.conn, std::slice::from_ref(&bot)).await?;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("UPDATE chats SET together = ? WHERE id = ?").bind(on).bind(chat).execute(&mut *tx).await?;
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            if on {
                owners.together.insert(chat.to_owned(), bot.clone());
            } else {
                owners.together.remove(chat);
            }
        }
        let _ = self.tx.send(Arc::new(event));
        self.tell_readers(&mut inner, &[bot], before).await?;
        Ok(made)
    }

    /// Who reads the shared chats of `bots` now; asked before a change of who the bots are shared with, for
    /// [`Self::tell_readers`] after it.
    pub(super) async fn readers(&self, conn: &mut SqliteConnection, bots: &[String]) -> anyhow::Result<Vec<Readers>> {
        let chats: Vec<String> = {
            let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.together.iter().filter(|(_, b)| bots.contains(b)).map(|(c, _)| c.clone()).collect()
        };
        if chats.is_empty() {
            return Ok(vec![]);
        }
        let all: Vec<String> = sqlx::query_scalar("SELECT id FROM people WHERE removed_at IS NULL").fetch_all(conn).await?;
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(chats
            .into_iter()
            .map(|chat| {
                let people = all.iter().filter(|p| owners.chats.get(&chat) != Some(p) && owners.reads_together(p, &chat)).cloned().collect();
                Readers { chat, people }
            })
            .collect())
    }

    /// Who besides their owner reads the shared chats among `chats`, each with the chat.
    pub(super) async fn readers_of(&self, conn: &mut SqliteConnection, chats: &[String]) -> anyhow::Result<Vec<(String, String)>> {
        let bots: Vec<String> = {
            let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            chats.iter().filter_map(|c| owners.together.get(c).cloned()).collect()
        };
        let all = self.readers(conn, &bots).await?;
        Ok(all.into_iter().filter(|r| chats.contains(&r.chat)).flat_map(|r| r.people.into_iter().map(move |p| (p, r.chat.clone()))).collect())
    }

    /// Tells those who came to a shared chat of `bots`, or went from it, since `before`. Called with the change saved
    /// and in the cache, and the writer's lock still held.
    pub(super) async fn tell_readers(&self, inner: &mut Inner, bots: &[String], before: Vec<Readers>) -> anyhow::Result<()> {
        let now = self.readers(&mut inner.conn, bots).await?;
        let nobody = HashSet::new();
        let of = |list: &[Readers], chat: &str| list.iter().find(|r| r.chat == chat).map(|r| r.people.clone()).unwrap_or_default();
        let mut events = vec![];
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        for r in &before {
            for person in r.people.difference(now.iter().find(|n| n.chat == r.chat).map_or(&nobody, |n| &n.people)) {
                let chats = vec![r.chat.clone()];
                events.push(write_event(&mut tx, None, Some(person), |rev| ServerMsg::ChatsDeleted { rev, person: person.clone(), chats }).await?);
            }
        }
        // An owner who has not said whether the chat opens is asked about these people.
        for bot in bots {
            let main: Option<String> = sqlx::query_scalar(&format!("SELECT c.id FROM chats c JOIN bots b ON b.id = c.bot AND b.owner = c.owner WHERE c.bot = ? AND c.together IS NULL AND {} LIMIT 1", chats::MAIN))
                .bind(bot)
                .fetch_optional(&mut *tx)
                .await?;
            if let Some(chat) = main {
                let turn = inner_live_turn(&inner.live, &chat);
                events.push(chat_changed(&mut tx, &chat, turn).await?.1);
            }
        }
        for r in &now {
            let live = inner.live.get(&r.chat);
            // Those already there read who else does.
            events.push(chat_changed(&mut tx, &r.chat, live.map(|l| l.turn.clone())).await?.1);
            if r.people.is_subset(&of(&before, &r.chat)) {
                continue;
            }
            let messages: Vec<(String, i64)> = sqlx::query_as("SELECT id, created_at FROM (SELECT id, created_at, rowid FROM messages WHERE chat = ? ORDER BY created_at DESC, rowid DESC LIMIT ?) ORDER BY created_at, rowid")
                .bind(&r.chat)
                .bind(HISTORY)
                .fetch_all(&mut *tx)
                .await?;
            // The questions among them show only with their cards, which are told apart from the messages.
            let first = messages.first().map_or(i64::MAX, |m| m.1);
            let cards: Vec<String> = sqlx::query_scalar("SELECT id FROM cards WHERE chat = ?1 AND (state = 'pending' OR id IN (SELECT json_extract(p.value, '$.id') FROM messages m, json_each(m.parts) p WHERE m.chat = ?1 AND m.created_at >= ?2 AND json_extract(p.value, '$.kind') = 'card')) ORDER BY created_at")
                .bind(&r.chat)
                .bind(first)
                .fetch_all(&mut *tx)
                .await?;
            for id in cards {
                if let Some(card) = load_card(&mut tx, &id).await? {
                    events.push(write_event(&mut tx, Some(&r.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card) }).await?);
                }
            }
            for (id, _) in messages {
                let message = load_message(&mut tx, &id).await?;
                events.push(write_event(&mut tx, Some(&r.chat), None, |rev| ServerMsg::Message { rev, message, about: None, hushed: false }).await?);
            }
            // The turn running now, which the feed would otherwise bring from its middle.
            if let Some(live) = live {
                events.extend(passing::whole(&r.chat, live));
            }
        }
        tx.commit().await?;
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(())
    }
}
