//! Who a bot is shared with, and its shared chat (`Chat::together`): the owner's chat with it that those the bot is shared with read and write in.

use crate::{Api, ChatStore};
use protocol::{Card, CardSpec, Chat};

impl Api {
    pub async fn bot_shares(&self, bot: &str) -> anyhow::Result<protocol::BotShares> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/shares")))).await
    }

    /// Replaces everyone the bot is shared with.
    pub async fn set_bot_shares(&self, bot: &str, shares: &protocol::BotShares) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/shares"))).json(shares)).await
    }

    /// Shares the bot with whoever has the address, inviting them when they are not on the server.
    pub async fn invite_guest(&self, bot: &str, email: &str) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/guests"))).json(&protocol::InviteGuest { email: email.to_owned() })).await
    }

    /// Opens the person's chat with a bot of theirs to those the bot is shared with, or keeps it to the person.
    pub async fn set_together(&self, chat: &str, together: bool) -> anyhow::Result<Chat> {
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/together"))).json(&protocol::SetTogether { together })).await
    }

    /// Sets which of the person's connections the bots of a group chat they made may use while others are in it, as
    /// the whole list.
    pub async fn set_group_connections(&self, chat: &str, connections: Vec<String>) -> anyhow::Result<Chat> {
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/connections"))).json(&protocol::SetGroupConnections { connections })).await
    }

    /// Whom a group chat's messages that name no bot are offered to.
    pub async fn set_group_routing(&self, chat: &str, route: &protocol::GroupRoute) -> anyhow::Result<Chat> {
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/routing"))).json(route)).await
    }

    /// Says what a group chat the person made is about, for every bot in it; empty words take that away.
    pub async fn set_group_brief(&self, chat: &str, brief: &str) -> anyhow::Result<Chat> {
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/brief"))).json(&protocol::SetGroupBrief { brief: brief.to_owned() })).await
    }
}

/// Whether the card asks if a bot may do something, which is its owner's alone to allow.
pub fn is_approval(card: &Card) -> bool {
    matches!(&card.spec, CardSpec::Question { questions } if matches!(questions.as_slice(), [only] if only.id == "approval"))
}

impl ChatStore {
    /// Whose copy this is, which tells their own shared chats from other people's.
    pub fn set_me(&mut self, person: &str) {
        self.changes += 1;
        person.clone_into(&mut self.me);
    }

    /// The person whose shared chat `chat` is, when that is someone else.
    pub fn others_chat(&self, chat: &str) -> Option<&str> {
        self.chats().iter().find(|c| c.id == chat)?.owner.as_deref().filter(|o| *o != self.me)
    }

    /// Who alone may answer the card, when that is someone else: an approval or a card of
    /// the server's own in their shared chat, or any card in a
    /// group chat they made, as its bots ask there about the owner's accounts.
    pub fn card_owner(&self, card: &Card) -> Option<&str> {
        match self.chats().iter().find(|c| c.id == card.chat)?.group.as_ref() {
            Some(group) => Some(group.owner.id.as_str()).filter(|o| *o != self.me),
            None => self.others_chat(&card.chat).filter(|_| is_approval(card) || card.by_server),
        }
    }

    /// Whether the card waits on someone else.
    pub fn others_to_answer(&self, card: &Card) -> bool {
        self.card_owner(card).is_some()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use protocol::{CardState, ServerMsg};

    fn asked(id: &str, chat: &str, question: &str) -> ServerMsg {
        let card = serde_json::json!({
            "id": id, "chat": chat, "bot": "b", "turn": "t", "state": "pending", "createdAt": 1,
            "spec": { "kind": "question", "questions": [{ "id": question, "question": "?", "options": [] }] },
        });
        ServerMsg::Card { rev: 0, card: Box::new(serde_json::from_value(card).unwrap()) }
    }

    #[test]
    fn an_approval_in_someone_elses_shared_chat_waits_on_its_owner_alone() {
        let mut store = ChatStore::default();
        store.set_me("bo");
        let shared = Chat { id: "shared".into(), bot: "b".into(), together: Some(true), owner: Some("ada".into()), ..Default::default() };
        let own = Chat { id: "own".into(), owner: Some("bo".into()), ..shared.clone() };
        store.set_catalog(vec![], vec![], vec![shared, own]);
        store.apply(asked("a", "shared", "approval"));
        assert_eq!(store.waiting_cards().count(), 0);
        assert!(store.card("a").is_some_and(|c| c.state == CardState::Pending), "still shown in the chat");
        store.apply(asked("q", "shared", "when"));
        store.apply(asked("b", "own", "approval"));
        // What the server asks before it acts for the owner is theirs too, whatever its question's id.
        let ServerMsg::Card { rev, card } = asked("s", "shared", "confirm") else { unreachable!() };
        store.apply(ServerMsg::Card { rev, card: Box::new(Card { by_server: true, ..*card }) });
        let mut waits: Vec<&str> = store.waiting_cards().map(|c| c.id.as_str()).collect();
        waits.sort_unstable();
        assert_eq!(waits, ["b", "q"]);
        assert_eq!((store.others_chat("shared"), store.others_chat("own")), (Some("ada"), None));
    }

    #[test]
    fn a_card_in_a_group_chat_waits_on_the_one_who_made_it() {
        let group = protocol::GroupInfo { owner: protocol::Person { id: "ada".into(), name: "Ada".into() }, ..Default::default() };
        let chat = Chat { id: "g".into(), bot: "b".into(), group: Some(group), ..Default::default() };
        for (me, waits) in [("bo", 0), ("ada", 2)] {
            let mut store = ChatStore::default();
            store.set_me(me);
            store.set_catalog(vec![], vec![], vec![chat.clone()]);
            store.apply(asked("a", "g", "approval"));
            store.apply(asked("q", "g", "when"));
            assert_eq!(store.waiting_cards().count(), waits, "{me}");
        }
    }
}
