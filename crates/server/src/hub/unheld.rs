//! What a turn's task that died can leave: a turn marked running that no runner holds, and cards waiting outside any
//! running turn. A restart ends them all; the server's check of its own data (`doctor.rs`) finds and ends them
//! without one, leaving the turns that run alone.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unheld {
    Count,
    End,
}

impl Hub {
    /// Turns marked running that no runner holds, and cards waiting outside any running turn: what a turn's task that
    /// died can leave, as a restart would find them. Read under the lock that starts and ends turns, so one starting is
    /// never counted. With [`Unheld::End`], each is ended as a restart ends it (a turn as interrupted, a card as expired).
    pub async fn unheld(&self, end: Unheld) -> anyhow::Result<(usize, usize)> {
        let mut inner = self.inner.lock().await;
        let Inner { live, conn, .. } = &mut *inner;
        let held = |chat: &str, turn: &str| live.get(chat).is_some_and(|l| l.turn == turn);
        let rows = sqlx::query("SELECT t.id, t.chat, t.parts, b.id, b.name FROM turns t JOIN bots b ON b.id = t.bot WHERE t.status = 'running'").fetch_all(&mut *conn).await?;
        let turns: Vec<_> = rows.iter().filter(|r| !held(r.get(1), r.get(0))).collect();
        let cards: Vec<(String, String, String)> = sqlx::query_as("SELECT id, chat, turn FROM cards WHERE state = 'pending'").fetch_all(&mut *conn).await?;
        let cards: Vec<_> = cards.into_iter().filter(|(_, chat, turn)| !held(chat, turn)).collect();
        let counts = (turns.len(), cards.len());
        if end == Unheld::Count {
            return Ok(counts);
        }
        let turns: Vec<(String, String, String, String, String)> = turns.iter().map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4))).collect();
        for (turn, chat, parts, bot_id, bot_name) in turns {
            let parts: Vec<Part> = serde_json::from_str(&parts).unwrap_or_default();
            let bot = protocol::Bot { id: bot_id, name: bot_name, ..Default::default() };
            let message = bot_message(&chat, &turn, &bot, parts, MessageStatus::Interrupted, None);
            self.close_turn(&mut inner, &turn, &message, false).await?;
        }
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let mut events = vec![];
        for (id, _, _) in cards {
            let done = sqlx::query("UPDATE cards SET state = 'expired' WHERE id = ? AND state = 'pending'").bind(&id).execute(&mut *tx).await?;
            if done.rows_affected() == 0 {
                continue;
            }
            self.cards.forget(&id);
            if let Some(card) = load_card(&mut tx, &id).await? {
                events.push(write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?);
            }
        }
        tx.commit().await?;
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(counts)
    }
}
