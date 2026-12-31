//! Guests in the hub: the people invited to a bot rather than to the server (`crate::guests`). What a guest may use is
//! only what is shared with them by name, so whatever opens a bot to "everyone" or to a team never opens it to someone
//! from outside.

use super::{Hub, Owners};
use crate::now_ms;
use sqlx::SqlitePool;
use std::collections::HashSet;

/// Those who are guests now. An admin is none, whatever they came as: the account made them one since.
pub(super) async fn load(read: &SqlitePool) -> anyhow::Result<HashSet<String>> {
    Ok(sqlx::query_scalar("SELECT id FROM people WHERE guest = 1 AND role = 'member'").fetch_all(read).await?.into_iter().collect())
}

impl Owners {
    /// Whether a bot shared with `with` (a person's id, or `*` for everyone) is thereby shared with `person`.
    pub(super) fn meant_for(&self, person: &str, with: &str) -> bool {
        with == person || (with == "*" && !self.guests.contains(person))
    }
}

impl Hub {
    pub fn is_guest(&self, person: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).guests.contains(person)
    }

    /// Notes whether a person is a guest, as a request of theirs or an invite said.
    pub(crate) fn note_guest(&self, person: &str, guest: bool) {
        if self.is_guest(person) == guest {
            return;
        }
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guest {
            owners.guests.insert(person.to_owned());
        } else {
            owners.guests.remove(person);
        }
    }

    /// Someone invited to a bot, with no account until they accept; one taken back before is here again.
    pub(crate) async fn add_guest(&self, id: &str, name: &str, email: &str) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO people (id, name, created_at, role, email, guest) VALUES (?, ?, ?, 'member', ?, 1)
             ON CONFLICT (id) DO UPDATE SET removed_at = NULL",
        )
        .bind(id)
        .bind(name)
        .bind(now_ms())
        .bind(email)
        .execute(&mut *self.writer().await)
        .await?;
        self.note_guest(id, true);
        Ok(())
    }

    /// Takes an invited person who has no account off the server. They stay known as a guest: their invite may have gone
    /// out though the answer to it was lost, and whoever accepts it is told by them from a member.
    pub(crate) async fn drop_guest(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("UPDATE people SET removed_at = ? WHERE id = ? AND guest = 1 AND account IS NULL").bind(now_ms()).bind(id).execute(&mut *self.writer().await).await?;
        Ok(())
    }

    /// The person last invited to a bot at the address and taken back before they had an account.
    pub(crate) async fn dropped_guest(&self, email: &str) -> anyhow::Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT id FROM people WHERE email = ? AND guest = 1 AND account IS NULL AND removed_at IS NOT NULL ORDER BY removed_at DESC LIMIT 1")
            .bind(email)
            .fetch_optional(&self.read)
            .await?)
    }

    /// Takes a person out of every group chat and space.
    pub(crate) async fn leave_all(&self, person: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        for table in ["group_chat_members", "space_members", "space_requests"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE person = ?")).bind(person).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        for members in owners.members.values_mut() {
            members.retain(|m| m != person);
        }
        for space in owners.spaces.values_mut() {
            space.members.retain(|m| m != person);
            space.requests.retain(|m| m != person);
        }
        Ok(())
    }
}
