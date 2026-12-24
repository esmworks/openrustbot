//! Cards in a chat: the questions and approvals a bot asks, status cards, and settling or expiring them.

use super::*;

impl Hub {
    /// Shows a card in the chat's running turn, where the turn's parts have reached. A card that waits for an
    /// answer is refused while another waits in the chat.
    pub async fn add_card(&self, chat: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        self.add_card_in(chat, spec, crate::cards::Asker::Bot).await
    }

    /// Shows an approval card. Several may wait at once (an agent may ask about steps side by side), and each is the
    /// agent's own request, so one waiting card does not refuse the next.
    pub async fn add_approval_card(&self, chat: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        self.add_card_in(chat, spec, crate::cards::Asker::Approval).await
    }

    pub(crate) async fn add_card_in(&self, chat: &str, spec: protocol::CardSpec, by: crate::cards::Asker) -> anyhow::Result<protocol::Card> {
        use protocol::CardState;
        // Only a card that waits for the person goes where they read; one that only shows stays with its turn.
        let shown_in = if spec.shows_only() { None } else { self.card_place(chat) };
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else {
            anyhow::bail!("This chat runs no turn now, so a card cannot show. Say it in your reply instead.");
        };
        // A status and a page are only shown; nothing waits for the person.
        let state = if spec.shows_only() { CardState::Shown } else { CardState::Pending };
        if state == CardState::Pending && by != crate::cards::Asker::Approval {
            let waiting: Option<String> = sqlx::query_scalar("SELECT id FROM cards WHERE chat = ? AND turn = ? AND state = 'pending'")
                .bind(chat)
                .bind(&l.turn)
                .fetch_optional(&mut *conn)
                .await?;
            if let Some(id) = waiting {
                // A bot may not wait on the server's own card (`cards::wait`), so it is not sent to.
                if self.cards.by_server(&id) {
                    anyhow::bail!(
                        "The person has not answered a card yet that the server asked them for another of your steps. That card is \
                         not yours to wait for: its step ends when they answer. Go on with what does not need this answer and ask \
                         after that, or put the question in your reply."
                    );
                }
                anyhow::bail!("Card {id} still waits for the person. Wait for it with wait_for_card before asking again.");
            }
        }
        let card = protocol::Card {
            id: new_id(),
            chat: chat.into(),
            turn: l.turn.clone(),
            bot: l.bot.id.clone(),
            spec,
            state,
            answer: None,
            created_at: now_ms(),
            answered_at: None,
            review: None,
            shown_in,
            by_server: by != crate::cards::Asker::Bot,
        };
        let asker = Author::Bot { id: l.bot.id.clone(), name: l.bot.name.clone() };
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::query("INSERT INTO cards (id, chat, turn, bot, spec, state, created_at, shown_in, by_server) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&card.id)
            .bind(chat)
            .bind(&card.turn)
            .bind(&card.bot)
            .bind(serde_json::to_string(&card.spec)?)
            .bind(card_state_str(state))
            .bind(card.created_at)
            .bind(&card.shown_in)
            .bind(card.by_server)
            .execute(&mut *tx)
            .await?;
        let event = write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        // With the card, so a card is never saved without its place in the turn.
        let mut parts = l.parts.clone();
        parts.push(Part::Card { id: card.id.clone() });
        sqlx::query("UPDATE turns SET parts = ? WHERE id = ?").bind(serde_json::to_string(&parts)?).bind(&l.turn).execute(&mut *tx).await?;
        tx.commit().await?;
        l.parts = parts;
        l.saved_at = Instant::now();
        // Before anyone can see it, so an answer always finds the one waiting.
        if state == CardState::Pending {
            self.cards.open(&card.id, chat, by != crate::cards::Asker::Bot);
        }
        let _ = self.tx.send(Arc::new(event));
        // Where it shows, as a message of the bot that asked, after the card so a client has the card it draws.
        if let Some(place) = &card.shown_in {
            let mut message = crate::posted::done(place, asker, vec![Part::Card { id: card.id.clone() }]);
            if let Err(e) = self.commit_message(&mut inner, &mut message).await {
                tracing::error!(chat = place, card = card.id, "cannot show a card where the person reads: {e:#}");
            }
        }
        Ok(card)
    }

    /// Changes what a status card of the chat says.
    pub async fn update_status_card(&self, chat: &str, id: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let Some(mut card) = load_card(&mut tx, id).await?.filter(|c| c.chat == chat) else {
            anyhow::bail!("No card {id} in this chat.");
        };
        if !matches!(card.spec, protocol::CardSpec::Status { .. } | protocol::CardSpec::Connect { .. }) {
            anyhow::bail!("Card {id} is not a status card.");
        }
        sqlx::query("UPDATE cards SET spec = ? WHERE id = ?").bind(serde_json::to_string(&spec)?).bind(id).execute(&mut *tx).await?;
        card.spec = spec;
        let event = write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(card)
    }

    /// Writes the reviewer's line on a card that still waits, and tells the apps. `None` when it no longer waits: the
    /// person answered first, and a line then would only be noise.
    pub async fn set_card_review(&self, id: &str, note: &str) -> anyhow::Result<Option<protocol::Card>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let changed = sqlx::query("UPDATE cards SET review = ? WHERE id = ? AND state = 'pending'").bind(note).bind(id).execute(&mut *tx).await?;
        if changed.rows_affected() == 0 {
            return Ok(None);
        }
        let card = load_card(&mut tx, id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        let event = write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(Some(card))
    }

    /// Closes a waiting card as `state`, keeping `answer`. `None` when it no longer waits: answered from another
    /// device, or its turn ended.
    pub async fn settle_card(
        &self,
        id: &str,
        state: protocol::CardState,
        answer: Option<&protocol::CardAnswer>,
    ) -> anyhow::Result<Option<protocol::Card>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let now = now_ms();
        let done = sqlx::query("UPDATE cards SET state = ?, answer = ?, answered_at = ? WHERE id = ? AND state = 'pending'")
            .bind(card_state_str(state))
            .bind(answer.map(serde_json::to_string).transpose()?)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() == 0 {
            return Ok(None);
        }
        let card = load_card(&mut tx, id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        let event = write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(Some(card))
    }

    pub async fn card(&self, id: &str) -> anyhow::Result<Option<protocol::Card>> {
        let mut conn = self.read.acquire().await?;
        load_card(&mut conn, id).await
    }

    /// Every card that waits for an answer in the chat's running turn.
    pub async fn waiting_cards(&self, chat: &str) -> anyhow::Result<Vec<protocol::Card>> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT c.id FROM cards c JOIN turns t ON t.id = c.turn AND t.status = 'running' WHERE c.chat = ? AND c.state = 'pending'",
        )
        .bind(chat)
        .fetch_all(&self.read)
        .await?;
        let mut out = vec![];
        for id in ids {
            out.extend(self.card(&id).await?);
        }
        Ok(out)
    }

    /// The card that waits for an answer in the chat, if one does: one of its running turn's, or one another bot's
    /// turn shows here ([`protocol::Card::shown_in`]), the chat's own first. A card shown elsewhere still counts in its
    /// own chat, where an app that does not know `shown_in` sends the words that answer it. A card left pending by a
    /// turn that is over (its closing failed) waits for nobody.
    pub async fn waiting_card(&self, chat: &str) -> anyhow::Result<Option<protocol::Card>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT c.id FROM cards c JOIN turns t ON t.id = c.turn AND t.status = 'running'
              WHERE (c.chat = ?1 OR c.shown_in = ?1) AND c.state = 'pending' ORDER BY c.chat != ?1, c.created_at LIMIT 1",
        )
            .bind(chat)
            .fetch_optional(&self.read)
            .await?;
        match id {
            Some(id) => self.card(&id).await,
            None => Ok(None),
        }
    }
}

/// Closes the waiting cards of `chat`, or of every chat, as expired; gives their events to broadcast.
pub(super) async fn expire_cards(conn: &mut SqliteConnection, chat: Option<&str>) -> anyhow::Result<Vec<ServerMsg>> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM cards WHERE state = 'pending' AND (? IS NULL OR chat = ?)")
        .bind(chat)
        .bind(chat)
        .fetch_all(&mut *tx)
        .await?;
    let mut events = vec![];
    for id in ids {
        sqlx::query("UPDATE cards SET state = 'expired' WHERE id = ?").bind(&id).execute(&mut *tx).await?;
        let card = load_card(&mut tx, &id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        events.push(write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?);
    }
    tx.commit().await?;
    Ok(events)
}

pub(super) async fn load_card(conn: &mut SqliteConnection, id: &str) -> anyhow::Result<Option<protocol::Card>> {
    let row = sqlx::query("SELECT id, chat, turn, bot, spec, state, answer, created_at, answered_at, review, shown_in, by_server FROM cards WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?;
    let Some(r) = row else { return Ok(None) };
    Ok(Some(protocol::Card {
        id: r.get(0),
        chat: r.get(1),
        turn: r.get(2),
        bot: r.get(3),
        spec: serde_json::from_str(r.get::<&str, _>(4))?,
        state: serde_json::from_value(serde_json::Value::String(r.get(5)))?,
        answer: r.get::<Option<&str>, _>(6).map(serde_json::from_str).transpose()?,
        created_at: r.get(7),
        answered_at: r.get(8),
        review: r.get(9),
        shown_in: r.get(10),
        by_server: r.get(11),
    }))
}

fn card_state_str(s: protocol::CardState) -> &'static str {
    use protocol::CardState::*;
    match s {
        Pending => "pending",
        Answered => "answered",
        Skipped => "skipped",
        Expired => "expired",
        Shown => "shown",
        Unknown => "unknown",
    }
}
