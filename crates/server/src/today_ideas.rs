//! Two parts of the person's day that are counted, not written by a model: the words they keep sending a bot by hand,
//! which a routine could send for them, and, for a manager, who joined the server lately.

use std::collections::{BTreeSet, HashMap};

use protocol::{Arrival, RoutineIdea};
use sqlx::Row;

use crate::App;

/// How far back the words are looked for, on how many days at least the same words were sent, and how many ideas
/// the day shows.
const LOOK_BACK_DAYS: i64 = 28;
const DAYS_MIN: usize = 3;
const IDEAS_MAX: usize = 3;
/// Words shorter than this are a greeting or an answer, not a task; longer ones are a one-off brief.
const WORDS_MIN: usize = 12;
const WORDS_MAX: usize = 600;
/// How long someone counts as new to the server.
const ARRIVAL_DAYS: i64 = 7;

const DAY_MS: i64 = 86_400_000;

/// The same words, as they are compared: case and spacing aside.
fn same(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The words the person sent the same bot on `DAYS_MIN` days or more lately, the most days first, unless a routine of
/// theirs already sends them. A routine's own run puts its words in the chat as the person's, with the run as the
/// message's nonce: those are left out.
pub async fn routine_ideas(app: &App, person: &str, now: i64, timezone: Option<&str>) -> anyhow::Result<Vec<RoutineIdea>> {
    // The person's own zone as their app gives it, else the zone of the routine they made last.
    let timezone = match timezone.filter(|t| crate::schedule::time_zone(t).is_ok()) {
        Some(t) => t.to_owned(),
        None => sqlx::query_scalar("SELECT timezone FROM routines WHERE owner = ? ORDER BY created_at DESC LIMIT 1")
            .bind(person)
            .fetch_optional(&app.hub.read)
            .await?
            .unwrap_or_else(|| "UTC".to_owned()),
    };
    let tz = crate::schedule::time_zone(&timezone).ok();
    let rows = sqlx::query(
        "SELECT c.bot, m.chat, m.text, m.created_at FROM messages m JOIN chats c ON c.id = m.chat
         WHERE c.owner = ? AND m.author_kind = 'person' AND m.author_id = ? AND m.created_at >= ?
           AND length(m.text) BETWEEN ? AND ?
           AND (m.client_nonce IS NULL OR NOT EXISTS (SELECT 1 FROM routine_runs r WHERE r.id = m.client_nonce))
         ORDER BY m.created_at DESC",
    )
    .bind(person)
    .bind(person)
    .bind(now - LOOK_BACK_DAYS * DAY_MS)
    .bind(WORDS_MIN as i64)
    .bind(WORDS_MAX as i64)
    .fetch_all(&app.hub.read)
    .await?;
    let routines: Vec<(String, String)> =
        sqlx::query_as("SELECT bot, prompt FROM routines WHERE owner = ?").bind(person).fetch_all(&app.hub.read).await?;
    let mut made: BTreeSet<(String, String)> = routines.into_iter().map(|(bot, prompt)| (bot, same(&prompt))).collect();
    // Words the person said no to count as made: they are not offered again.
    let declined: Vec<(String, String)> =
        sqlx::query_as("SELECT bot, words FROM routine_ideas_declined WHERE person = ?").bind(person).fetch_all(&app.hub.read).await?;
    made.extend(declined);

    struct Seen {
        text: String,
        chat: String,
        days: BTreeSet<i64>,
        times: Vec<i64>,
        last: i64,
    }
    let mut seen: HashMap<(String, String), Seen> = HashMap::new();
    for r in &rows {
        let (bot, chat, text, at): (String, String, String, i64) = (r.get(0), r.get(1), r.get(2), r.get(3));
        let key = (bot, same(&text));
        if made.contains(&key) {
            continue;
        }
        // Rows come newest first: the first seen is how the person last wrote it, and the chat they wrote it in.
        let s = seen.entry(key).or_insert_with(|| Seen { text: text.trim().to_owned(), chat, days: BTreeSet::new(), times: vec![], last: at });
        s.days.insert(at.div_euclid(DAY_MS));
        s.times.push(at);
    }
    let mut ideas: Vec<RoutineIdea> = seen
        .into_iter()
        .filter(|(_, s)| s.days.len() >= DAYS_MIN)
        .map(|((bot, _), s)| {
            let schedule = tz.as_ref().and_then(|tz| crate::routine_rhythm::found(&s.times, tz));
            let timezone = schedule.as_ref().map(|_| timezone.clone());
            RoutineIdea { bot, chat: s.chat, text: s.text, days: s.days.len() as u32, last_at: s.last, schedule, timezone }
        })
        .collect();
    ideas.sort_by(|a, b| b.days.cmp(&a.days).then(b.last_at.cmp(&a.last_at)));
    ideas.truncate(IDEAS_MAX);
    Ok(ideas)
}

/// Keeps the person's no to a routine for these words on this bot, as they are compared.
pub async fn decline(app: &App, person: &str, bot: &str, text: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT OR REPLACE INTO routine_ideas_declined (person, bot, words, at) VALUES (?, ?, ?, ?)")
        .bind(person)
        .bind(bot)
        .bind(same(text))
        .bind(crate::now_ms())
        .execute(&mut *w)
        .await?;
    Ok(())
}

/// The people who joined the server in the last days, the newest first, and not taken off since.
pub async fn arrivals(app: &App, me: &str, now: i64) -> anyhow::Result<Vec<Arrival>> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT id, name, created_at FROM people WHERE removed_at IS NULL AND id != ? AND created_at >= ? ORDER BY created_at DESC LIMIT 20",
    )
    .bind(me)
    .bind(now - ARRIVAL_DAYS * DAY_MS)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows.into_iter().map(|(id, name, at)| Arrival { id, name, at }).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_words_are_the_same_whatever_their_case_and_spacing() {
        assert_eq!(super::same("  Summarize   the inbox\nfor me "), super::same("summarize the inbox for me"));
    }
}
