//! Team spaces: making them, saying who is in them, and joining or leaving one.

use crate::Api;

impl Api {
    /// The people on the server.
    pub async fn people(&self) -> anyhow::Result<Vec<protocol::PersonInfo>> {
        self.call(self.http.get(self.url("/api/people"))).await
    }

    /// A new team space (the owner or an admin only).
    pub async fn new_space(&self, name: &str, kind: protocol::SpaceKind) -> anyhow::Result<protocol::Group> {
        let edit = protocol::EditGroup { name: Some(name.to_owned()), kind: Some(kind), ..Default::default() };
        self.call(self.http.post(self.url("/api/groups")).json(&edit)).await
    }

    /// Makes `people` the space's members.
    pub async fn set_space_members(&self, space: &str, people: Vec<String>) -> anyhow::Result<protocol::Group> {
        self.call(self.http.put(self.url(&format!("/api/groups/{space}/members"))).json(&protocol::SetSpaceMembers { people })).await
    }

    /// Joins a space, or asks to.
    pub async fn join_space(&self, space: &str) -> anyhow::Result<protocol::Joined> {
        self.call(self.http.post(self.url(&format!("/api/groups/{space}/join")))).await
    }

    /// Leaves a space, or takes back the request to join it.
    pub async fn leave_space(&self, space: &str) -> anyhow::Result<protocol::Group> {
        self.call(self.http.post(self.url(&format!("/api/groups/{space}/leave")))).await
    }

    /// Lets a person who asked into the space, or turns them down.
    pub async fn answer_space_request(&self, space: &str, person: &str, allow: bool) -> anyhow::Result<()> {
        let answer = protocol::AnswerSpaceRequest { allow };
        self.call_empty(self.http.post(self.url(&format!("/api/groups/{space}/requests/{person}"))).json(&answer)).await
    }
}
