//! A chat that went quiet is gone over without waiting for the count of turns. Most chats with a bot are a few turns
//! about one thing, and the count (every 10, 20 or 40 of the person's turns) may never reach them, so what the person
//! said there was never learned from. Once a chat has had a few of the person's turns since its last review and nobody
//! wrote in it for a while, the matter is most likely settled, and reading it now costs no more than reading it later.

use crate::App;

/// How long a chat has had no message before it counts as quiet.
pub const QUIET_MS: i64 = 30 * 60 * 1000;
/// The person's turns since the last review that make a quiet chat worth reading; fewer is most often a greeting or a
/// single question.
pub const TURNS: i64 = 4;
/// A chat quiet for longer than this waits for its count: what came before this way of reviewing is not read all at
/// once after an update, and a matter left a day ago is read when the chat goes on.
pub const RECENT_MS: i64 = 24 * 60 * 60 * 1000;
/// The chats asked for in one round; the rest wait for the next rounds, a quarter of an hour apart.
const PER_ROUND: i64 = 10;

/// Asks for a review of every chat that went quiet with enough new turns, and counts its turns again from nought.
/// Returns how many were asked for. The worker calls it every round.
pub async fn queue_quiet(app: &App) -> anyhow::Result<usize> {
    let now = crate::now_ms();
    let chats: Vec<String> = sqlx::query_scalar(
        "SELECT chat FROM (
           SELECT r.chat, (SELECT MAX(created_at) FROM messages WHERE chat = r.chat) AS last
           FROM memory_reviews r JOIN chats c ON c.id = r.chat JOIN people p ON p.id = c.owner JOIN bots b ON b.id = c.bot
           WHERE r.turns >= ? AND p.memory_review_every > 0 AND b.memory = 1)
         WHERE last < ? AND last >= ? ORDER BY last DESC LIMIT ?",
    )
    .bind(TURNS)
    .bind(now - QUIET_MS)
    .bind(now - RECENT_MS)
    .bind(PER_ROUND)
    .fetch_all(&app.hub.read)
    .await?;
    for chat in &chats {
        // Counted again from here whether or not the review succeeds, as after a count that reached its number.
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE memory_reviews SET turns = 0 WHERE chat = ?").bind(chat).execute(&mut *w).await?;
        drop(w);
        app.memory_work.review_due(chat);
    }
    Ok(chats.len())
}
