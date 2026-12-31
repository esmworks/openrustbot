//! Team spaces in the hub: who is in each space, which bots are in one, who manages the server, and the changes that
//! open bots to people or close them again. A space is a group with a kind; a group without one is its owner's folder.
//!
//! Every change here is written with the events that tell each person what it means to them: the space itself to
//! those who see it and its removal to those who no longer do, and each of its bots to those who may use it and its
//! removal to those who no longer may. `Hub::shows` picks who gets which, by the cache as it is after the change.

use super::{BOT_COLUMNS, Hub, Owners, Use, bot_from, write_event};
use crate::now_ms;
use protocol::{Group, JoinState, ServerMsg, SpaceKind, account::Role};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::sync::Arc;

/// What the cache keeps of a space.
#[derive(Debug, Clone)]
pub(super) struct Space {
    pub kind: SpaceKind,
    pub members_edit: bool,
    /// In the order they came in.
    pub members: Vec<String>,
    /// Those who asked to join, oldest first.
    pub requests: Vec<String>,
}

impl Space {
    fn has(&self, person: &str) -> bool {
        self.members.iter().any(|m| m == person)
    }
}

impl Owners {
    /// What being in a space gives `person` on `bot`: edit to those who manage the server, and to the members talk,
    /// or edit when the space lets its members change its bots.
    pub(super) fn space_use(&self, person: &str, bot: &str) -> Option<Use> {
        let space = self.spaces.get(self.space_bots.get(bot)?)?;
        if self.managers.contains(person) {
            return Some(Use::Edit);
        }
        space.has(person).then_some(if space.members_edit { Use::Edit } else { Use::Talk })
    }

    /// Whether `person` sees the group: a folder its owner only; an open or closed space everyone; a secret one its
    /// members and those who manage the server.
    pub(super) fn sees_group(&self, person: &str, group: &str) -> bool {
        match self.spaces.get(group) {
            // A team's spaces are not for someone who came for one bot.
            Some(_) if self.guests.contains(person) => false,
            Some(s) => s.kind != SpaceKind::Secret || self.managers.contains(person) || s.has(person),
            None => self.groups.get(group).is_some_and(|o| o == person),
        }
    }

    /// The group as `person` is told it: a space with its members, and the requests of all only to those who manage
    /// the server (anyone else learns only of their own).
    fn group_for(&self, person: &str, group: &Group) -> Group {
        let Some(space) = self.spaces.get(&group.id) else {
            return Group { kind: None, members_edit: None, members: vec![], requests: vec![], ..group.clone() };
        };
        let requests = if self.managers.contains(person) {
            space.requests.clone()
        } else {
            space.requests.iter().filter(|p| *p == person).cloned().collect()
        };
        Group {
            kind: Some(space.kind),
            members_edit: Some(space.members_edit),
            members: space.members.clone(),
            requests,
            ..group.clone()
        }
    }

    /// A bot as `person` is told it. Someone else's folder and where the bot works on its owner's computer are the
    /// owner's; a space stays on the bot for those who see the space. A guest is not told how the bot is set up either,
    /// nor who else has it.
    fn bot_for(&self, person: &str, bot: &protocol::Bot) -> protocol::Bot {
        if bot.owner.as_deref().is_none_or(|o| o == person) {
            return bot.clone();
        }
        let group = bot.group.clone().filter(|g| self.spaces.contains_key(g) && self.sees_group(person, g));
        let seen = protocol::Bot { group, project_dir: None, locked_dirs: vec![], ..bot.clone() };
        if !self.guests.contains(person) {
            return seen;
        }
        protocol::Bot {
            shares: seen.shares.into_iter().filter(|s| s.person.as_deref() == Some(person)).collect(),
            instructions: None,
            instructions_doc: None,
            allow_rules: vec![],
            ask_rules: vec![],
            block_rules: vec![],
            account: None,
            backup_accounts: vec![],
            ..seen
        }
    }
}

/// Reads the spaces, the bots in them and who manages the server into the cache.
pub(super) async fn load(read: &SqlitePool, owners: &mut Owners) -> anyhow::Result<()> {
    for r in sqlx::query("SELECT id, kind, members_edit FROM groups WHERE kind IS NOT NULL").fetch_all(read).await? {
        let space = Space { kind: SpaceKind::parse(r.get(1)), members_edit: r.get::<i64, _>(2) != 0, members: vec![], requests: vec![] };
        owners.spaces.insert(r.get(0), space);
    }
    for r in sqlx::query("SELECT space, person FROM space_members ORDER BY added_at, rowid").fetch_all(read).await? {
        if let Some(s) = owners.spaces.get_mut(r.get::<&str, _>(0)) {
            s.members.push(r.get(1));
        }
    }
    for r in sqlx::query("SELECT space, person FROM space_requests ORDER BY created_at, rowid").fetch_all(read).await? {
        if let Some(s) = owners.spaces.get_mut(r.get::<&str, _>(0)) {
            s.requests.push(r.get(1));
        }
    }
    for r in sqlx::query("SELECT b.id, b.group_id FROM bots b JOIN groups g ON g.id = b.group_id WHERE g.kind IS NOT NULL").fetch_all(read).await? {
        owners.space_bots.insert(r.get(0), r.get(1));
    }
    owners.managers = sqlx::query_scalar("SELECT id FROM people WHERE role IN ('owner', 'admin') AND removed_at IS NULL").fetch_all(read).await?.into_iter().collect();
    owners.guests = super::guests::load(read).await?;
    Ok(())
}

/// A space's group row, as everyone who sees it is told it (the cache narrows the requests per person).
pub(super) async fn group_row(tx: &mut SqliteConnection, id: &str) -> anyhow::Result<Group> {
    let r = sqlx::query("SELECT id, name, position, kind, members_edit FROM groups WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
    let members: Vec<String> = sqlx::query_scalar("SELECT person FROM space_members WHERE space = ? ORDER BY added_at, rowid").bind(id).fetch_all(&mut *tx).await?;
    let requests: Vec<String> =
        sqlx::query_scalar("SELECT person FROM space_requests WHERE space = ? ORDER BY created_at, rowid").bind(id).fetch_all(&mut *tx).await?;
    let kind = r.get::<Option<&str>, _>(3).map(SpaceKind::parse);
    Ok(Group {
        id: r.get(0),
        name: r.get(1),
        position: r.get(2),
        members_edit: kind.map(|_| r.get::<i64, _>(4) != 0),
        kind,
        members: if kind.is_some() { members } else { vec![] },
        requests: if kind.is_some() { requests } else { vec![] },
    })
}

impl Hub {
    /// Notes the role a request came with, so what an owner or admin sees follows their role as it is now.
    pub fn note_role(&self, person: &str, role: Role) {
        let manages = matches!(role, Role::Owner | Role::Admin);
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        if manages != owners.managers.contains(person) {
            if manages {
                owners.managers.insert(person.to_owned());
            } else {
                owners.managers.remove(person);
            }
        }
    }

    /// Reads who runs or administers the server, and who is a guest, again, after roles changed without a request of the
    /// people's own, as when the account's member list moves someone: an open live feed goes by this, not by the next
    /// request.
    pub async fn reload_managers(&self) -> anyhow::Result<()> {
        let managers = sqlx::query_scalar("SELECT id FROM people WHERE role IN ('owner', 'admin') AND removed_at IS NULL").fetch_all(&self.read).await?;
        let guests = super::guests::load(&self.read).await?;
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.managers = managers.into_iter().collect();
        owners.guests = guests;
        Ok(())
    }

    /// Whether the person runs or administers the server, by their role as last read or noted.
    pub fn manages_server(&self, person: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).managers.contains(person)
    }

    /// Whether the group is a team space.
    pub fn is_space(&self, group: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).spaces.contains_key(group)
    }

    /// The space a bot is in.
    pub fn space_of(&self, bot: &str) -> Option<String> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).space_bots.get(bot).cloned()
    }

    /// Whether `person` sees the group (see [`Owners::sees_group`]).
    pub fn sees_group(&self, person: &str, group: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).sees_group(person, group)
    }

    /// Whether `person` is a member of the space.
    pub fn in_space(&self, person: &str, space: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).spaces.get(space).is_some_and(|s| s.has(person))
    }

    /// The kind of a space; none for a folder or a group that is not there.
    pub fn space_kind(&self, space: &str) -> Option<SpaceKind> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).spaces.get(space).map(|s| s.kind)
    }

    /// `msg` as `person` is told it, once `shows` has let it through: a bot or a group with what is not theirs to know
    /// left out.
    pub fn seen_by(&self, person: &str, msg: &ServerMsg) -> Option<ServerMsg> {
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        match msg {
            ServerMsg::Bot { rev, bot } => {
                let seen = owners.bot_for(person, bot);
                (seen != *bot).then_some(ServerMsg::Bot { rev: *rev, bot: seen })
            }
            ServerMsg::Group { rev, group } => {
                let seen = owners.group_for(person, group);
                (seen != *group).then_some(ServerMsg::Group { rev: *rev, group: seen })
            }
            ServerMsg::Chat { rev, chat } if chat.owner.as_deref().is_some_and(|o| o != person) => {
                let seen = super::together::for_reader(chat);
                (seen != *chat).then_some(ServerMsg::Chat { rev: *rev, chat: seen })
            }
            _ => None,
        }
    }

    /// The groups `person` sees, spaces first then their own folders, each in its order.
    pub async fn groups(&self, person: &str) -> anyhow::Result<Vec<Group>> {
        let rows = sqlx::query("SELECT id, name, position FROM groups ORDER BY kind IS NULL, position, created_at").fetch_all(&self.read).await?;
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(rows
            .iter()
            .map(|r| Group { id: r.get(0), name: r.get(1), position: r.get(2), ..Default::default() })
            .filter(|g| owners.sees_group(person, &g.id))
            .map(|g| owners.group_for(person, &g))
            .collect())
    }

    /// The bots a person may use: their own, those shared with them and those of the spaces they are in, archived
    /// ones included (clients hide them).
    pub async fn bots(&self, person: &str) -> anyhow::Result<Vec<protocol::Bot>> {
        let rows = sqlx::query(&format!("SELECT {BOT_COLUMNS} FROM bots b ORDER BY b.created_at")).fetch_all(&self.read).await?;
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(rows.iter().map(|r| bot_from(r, 0, self.every_computer())).filter(|b| owners.use_of(person, &b.id).is_some()).map(|b| owners.bot_for(person, &b)).collect())
    }

    /// Makes a team space.
    pub async fn create_space(&self, creator: &str, name: &str, kind: SpaceKind, members_edit: bool) -> anyhow::Result<Group> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let position: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) + 1 FROM groups WHERE kind IS NOT NULL").fetch_one(&mut *tx).await?;
        let id = crate::new_id();
        sqlx::query("INSERT INTO groups (id, owner, name, position, created_at, kind, members_edit) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(creator)
            .bind(name)
            .bind(position)
            .bind(now_ms())
            .bind(kind.as_str())
            .bind(members_edit)
            .execute(&mut *tx)
            .await?;
        let group = group_row(&mut tx, &id).await?;
        let event = write_event(&mut tx, None, Some(creator), |rev| ServerMsg::Group { rev, group: group.clone() }).await?;
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.groups.insert(id.clone(), creator.into());
            owners.spaces.insert(id, Space { kind, members_edit, members: vec![], requests: vec![] });
        }
        let _ = self.tx.send(Arc::new(event));
        Ok(group)
    }

    /// Turns `owner`'s folder into a space with them as its first member. Its bots go with it, chats and all, so a
    /// team can start from bots that already know their work instead of new ones.
    pub async fn folder_to_space(&self, folder: &str, owner: &str, kind: SpaceKind, members_edit: bool) -> anyhow::Result<Group> {
        let owner = owner.to_owned();
        self.change_space(folder, move |tx, space| {
            Box::pin(async move {
                let position: i64 =
                    sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) + 1 FROM groups WHERE kind IS NOT NULL").fetch_one(&mut *tx).await?;
                sqlx::query("UPDATE groups SET kind = ?, members_edit = ?, position = ? WHERE id = ? AND kind IS NULL")
                    .bind(kind.as_str())
                    .bind(members_edit)
                    .bind(position)
                    .bind(space)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("INSERT OR IGNORE INTO space_members (space, person, added_at) VALUES (?, ?, ?)").bind(space).bind(&owner).bind(now_ms()).execute(&mut *tx).await?;
                Ok(())
            })
        })
        .await
    }

    /// Changes who sees a space or what its members may do.
    pub async fn set_space_rules(&self, space: &str, kind: Option<SpaceKind>, members_edit: Option<bool>) -> anyhow::Result<Group> {
        self.change_space(space, |tx, space| {
            Box::pin(async move {
                if let Some(kind) = kind {
                    sqlx::query("UPDATE groups SET kind = ? WHERE id = ?").bind(kind.as_str()).bind(space).execute(&mut *tx).await?;
                }
                if let Some(edit) = members_edit {
                    sqlx::query("UPDATE groups SET members_edit = ? WHERE id = ?").bind(edit).bind(space).execute(&mut *tx).await?;
                }
                Ok(())
            })
        })
        .await
    }

    /// Makes `people` the space's members; requests of those let in are gone.
    pub async fn set_space_members(&self, space: &str, people: &[String]) -> anyhow::Result<Group> {
        let people = people.to_vec();
        self.change_space(space, move |tx, space| {
            Box::pin(async move {
                let now = now_ms();
                let kept = serde_json::to_string(&people)?;
                sqlx::query("DELETE FROM space_members WHERE space = ? AND person NOT IN (SELECT value FROM json_each(?))")
                    .bind(space)
                    .bind(&kept)
                    .execute(&mut *tx)
                    .await?;
                for person in &people {
                    sqlx::query("INSERT OR IGNORE INTO space_members (space, person, added_at) VALUES (?, ?, ?)").bind(space).bind(person).bind(now).execute(&mut *tx).await?;
                    sqlx::query("DELETE FROM space_requests WHERE space = ? AND person = ?").bind(space).bind(person).execute(&mut *tx).await?;
                }
                Ok(())
            })
        })
        .await
    }

    /// `person` joins the space, or asks to when it is closed and they do not manage the server.
    pub async fn join_space(&self, space: &str, person: &str, manages: bool) -> anyhow::Result<JoinState> {
        if self.in_space(person, space) {
            return Ok(JoinState::Joined);
        }
        let ask = self.space_kind(space) != Some(SpaceKind::Open) && !manages;
        let who = person.to_owned();
        self.change_space(space, move |tx, space| {
            Box::pin(async move {
                if ask {
                    sqlx::query("INSERT OR IGNORE INTO space_requests (space, person, created_at) VALUES (?, ?, ?)").bind(space).bind(&who).bind(now_ms()).execute(&mut *tx).await?;
                } else {
                    sqlx::query("INSERT OR IGNORE INTO space_members (space, person, added_at) VALUES (?, ?, ?)").bind(space).bind(&who).bind(now_ms()).execute(&mut *tx).await?;
                    sqlx::query("DELETE FROM space_requests WHERE space = ? AND person = ?").bind(space).bind(&who).execute(&mut *tx).await?;
                }
                Ok(())
            })
        })
        .await?;
        Ok(if ask { JoinState::Requested } else { JoinState::Joined })
    }

    /// `person` leaves the space, or takes back their request to join it.
    pub async fn leave_space(&self, space: &str, person: &str) -> anyhow::Result<Group> {
        let who = person.to_owned();
        self.change_space(space, move |tx, space| {
            Box::pin(async move {
                sqlx::query("DELETE FROM space_members WHERE space = ? AND person = ?").bind(space).bind(&who).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM space_requests WHERE space = ? AND person = ?").bind(space).bind(&who).execute(&mut *tx).await?;
                Ok(())
            })
        })
        .await
    }

    /// Answers a request to join; whether there was one.
    pub async fn answer_space_request(&self, space: &str, person: &str, allow: bool) -> anyhow::Result<bool> {
        let asked = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).spaces.get(space).is_some_and(|s| s.requests.iter().any(|p| p == person));
        if !asked {
            return Ok(false);
        }
        let who = person.to_owned();
        self.change_space(space, move |tx, space| {
            Box::pin(async move {
                sqlx::query("DELETE FROM space_requests WHERE space = ? AND person = ?").bind(space).bind(&who).execute(&mut *tx).await?;
                if allow {
                    sqlx::query("INSERT OR IGNORE INTO space_members (space, person, added_at) VALUES (?, ?, ?)").bind(space).bind(&who).bind(now_ms()).execute(&mut *tx).await?;
                }
                Ok(())
            })
        })
        .await?;
        Ok(true)
    }

    /// Runs `change` on the space's rows, then tells everyone what it means to them: the space to those who see it,
    /// its removal to those who no longer do, and each of its bots likewise to those who may and may no longer use it.
    async fn change_space<F>(&self, space: &str, change: F) -> anyhow::Result<Group>
    where
        F: for<'a> FnOnce(&'a mut SqliteConnection, &'a str) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send + 'a>>,
    {
        let mut inner = self.inner.lock().await;
        let theirs: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE group_id = ?").bind(space).fetch_all(&mut inner.conn).await?;
        let readers = self.readers(&mut inner.conn, &theirs).await?;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        change(&mut tx, space).await?;
        let group = group_row(&mut tx, space).await?;
        let owner: String = sqlx::query_scalar("SELECT owner FROM groups WHERE id = ?").bind(space).fetch_one(&mut *tx).await?;
        let mut events = vec![
            write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Group { rev, group: group.clone() }).await?,
            write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::GroupDeleted { rev, id: space.to_owned() }).await?,
        ];
        let bots = sqlx::query(&format!("SELECT {BOT_COLUMNS} FROM bots b WHERE b.group_id = ?")).bind(space).fetch_all(&mut *tx).await?;
        for r in &bots {
            let bot = bot_from(r, 0, self.every_computer());
            let owner = bot.owner.clone().unwrap_or_default();
            events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot: bot.clone() }).await?);
            events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::BotUnshared { rev, id: bot.id.clone() }).await?);
        }
        tx.commit().await?;
        if let Some(kind) = group.kind {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.spaces.insert(
                space.to_owned(),
                Space { kind, members_edit: group.members_edit == Some(true), members: group.members.clone(), requests: group.requests.clone() },
            );
            // A folder that just became a space brings its bots; for a space that already was one this changes nothing.
            for r in &bots {
                owners.space_bots.insert(r.get(0), space.to_owned());
            }
        }
        for e in events {
            let _ = self.tx.send(Arc::new(e));
        }
        self.tell_readers(&mut inner, &theirs, readers).await?;
        Ok(group)
    }

    /// After a bot's group changed: keeps where it is in the cache. Called with the hub's writer lock held, before
    /// the change's events go out.
    pub(super) fn placed(&self, bot: &str, group: Option<&str>) {
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        match group.filter(|g| owners.spaces.contains_key(*g)) {
            Some(g) => owners.space_bots.insert(bot.to_owned(), g.to_owned()),
            None => owners.space_bots.remove(bot),
        };
    }

    /// After a space is deleted: forgets it and that its bots were in it.
    pub(super) fn space_gone(&self, space: &str) {
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.spaces.remove(space);
        owners.space_bots.retain(|_, g| g != space);
    }
}
