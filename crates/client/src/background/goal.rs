//! The goal the person set for a chat, which its bot goes on toward by itself.

use crate::{Api, ChatStore};
use protocol::{ChatGoal, SetChatGoal};

impl Api {
    /// Sets the chat's goal, in place of the one it had; its bot starts on it.
    pub async fn set_goal(&self, chat: &str, goal: &SetChatGoal) -> anyhow::Result<ChatGoal> {
        self.call(self.http.post(self.url(&format!("/api/chats/{chat}/goal"))).json(goal)).await
    }

    /// Ends the chat's goal, and the turn that runs for it.
    pub async fn end_goal(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/chats/{chat}/goal")))).await
    }
}

impl ChatStore {
    pub fn goal(&self, chat: &str) -> Option<&ChatGoal> {
        self.goals.get(chat)
    }

    pub(crate) fn set_goal(&mut self, chat: String, goal: Option<ChatGoal>) {
        match goal {
            Some(goal) => self.goals.insert(chat, goal),
            None => self.goals.remove(&chat),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    #[test]
    fn a_goal_goes_when_it_ends_when_the_feed_connects_again_and_with_its_chat() {
        let mut s = ChatStore::default();
        let told = |chat: &str, goal: Option<ChatGoal>| ServerMsg::Goal { chat: chat.into(), goal };
        let goal = || Some(ChatGoal { text: "The tests pass".into(), ..ChatGoal::default() });
        s.apply(told("c", goal()));
        assert_eq!(s.goal("c").map(|g| g.text.as_str()), Some("The tests pass"));
        s.apply(told("c", None));
        assert!(s.goal("c").is_none());
        s.apply(told("c", goal()));
        s.apply(ServerMsg::ChatsDeleted { rev: 1, person: "p".into(), chats: vec!["c".into()] });
        assert!(s.goal("c").is_none());
        // One that ended while the app was away is not told of.
        s.apply(told("d", goal()));
        s.apply(ServerMsg::Hello { rev: 1, min_app: String::new(), server_version: String::new() });
        assert!(s.goal("d").is_none());
    }
}
