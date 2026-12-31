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

/// How much two messages' words must share to be one task written two ways: of the words either has, the share both
/// have.
const ALIKE: f64 = 0.6;
/// Words shorter than this (and, or, the, bu, şu) say little of the task.
const WORD_MIN: usize = 3;

/// A message's words as they are compared: lower case, without punctuation, the short ones left out.
fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= WORD_MIN).map(str::to_owned).collect()
}

/// Words as one asks for a task: the same words, or most of them shared.
struct Asked {
    same: String,
    words: BTreeSet<String>,
}

impl Asked {
    fn of(text: &str) -> Asked {
        Asked { same: same(text), words: words(text) }
    }

    fn alike(&self, other: &Asked) -> bool {
        if self.same == other.same {
            return true;
        }
        let both = self.words.intersection(&other.words).count();
        let either = self.words.union(&other.words).count();
        either > 0 && both as f64 / either as f64 >= ALIKE
    }
}

/// The words the person sent the same bot on `DAYS_MIN` days or more lately, the most days first, unless a routine of
/// theirs already sends them. Words written a little differently each day count as the same task when most of them
/// are shared ([`Asked::alike`]). A routine's own run puts its words in the chat as the person's, with the run as the
/// message's nonce (`run`, or `run:step` for a later bot step): those are left out.
pub async fn routine_ideas(app: &App, person: &str, now: i64, timezone: Option<&str>) -> anyhow::Result<Vec<RoutineIdea>> {
    // A guest makes no routines.
    if app.hub.is_guest(person) {
        return Ok(vec![]);
    }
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
           AND (m.client_nonce IS NULL OR NOT EXISTS (SELECT 1 FROM routine_runs r
                WHERE r.id = substr(m.client_nonce || ':', 1, instr(m.client_nonce || ':', ':') - 1)))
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
    let mut made: Vec<(String, Asked)> = routines.iter().map(|(bot, prompt)| (bot.clone(), Asked::of(prompt))).collect();
    // Words the person said no to count as made: they are not offered again, nor the same task written otherwise.
    let declined: Vec<(String, String)> =
        sqlx::query_as("SELECT bot, words FROM routine_ideas_declined WHERE person = ?").bind(person).fetch_all(&app.hub.read).await?;
    made.extend(declined.iter().map(|(bot, words)| (bot.clone(), Asked::of(words))));

    struct Seen {
        bot: String,
        asked: Asked,
        text: String,
        chat: String,
        days: BTreeSet<i64>,
        times: Vec<i64>,
        last: i64,
    }
    let mut seen: Vec<Seen> = Vec::new();
    // By bot, the places in `seen` of its tasks, so a message is compared only with its own bot's.
    let mut by_bot: HashMap<String, Vec<usize>> = HashMap::new();
    for r in &rows {
        let (bot, chat, text, at): (String, String, String, i64) = (r.get(0), r.get(1), r.get(2), r.get(3));
        let asked = Asked::of(&text);
        if made.iter().any(|(b, m)| *b == bot && m.alike(&asked)) {
            continue;
        }
        let places = by_bot.entry(bot.clone()).or_default();
        // Rows come newest first: the first seen is how the person last wrote it, and the chat they wrote it in.
        let at_place = match places.iter().copied().find(|&i| seen.get(i).is_some_and(|s| s.asked.alike(&asked))) {
            Some(i) => i,
            None => {
                places.push(seen.len());
                seen.push(Seen { bot, asked, text: text.trim().to_owned(), chat, days: BTreeSet::new(), times: vec![], last: at });
                seen.len() - 1
            }
        };
        if let Some(s) = seen.get_mut(at_place) {
            s.days.insert(at.div_euclid(DAY_MS));
            s.times.push(at);
        }
    }
    let mut ideas: Vec<RoutineIdea> = seen
        .into_iter()
        .filter(|s| s.days.len() >= DAYS_MIN)
        .map(|s| {
            let bot = s.bot;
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

/// The people who joined the server in the last days, the newest first, and not taken off since. A guest came for a bot
/// already chosen for them, so they are not among them.
pub async fn arrivals(app: &App, me: &str, now: i64) -> anyhow::Result<Vec<Arrival>> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT id, name, created_at FROM people WHERE removed_at IS NULL AND guest = 0 AND id != ? AND created_at >= ? ORDER BY created_at DESC LIMIT 20",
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

    #[test]
    fn one_task_written_a_little_differently_is_alike_and_another_task_is_not() {
        let a = super::Asked::of("Gelen kutumdaki yeni mailleri özetle ve önemlileri söyle.");
        assert!(a.alike(&super::Asked::of("gelen kutumdaki yeni mailleri özetle, önemlileri söyle lütfen")));
        assert!(!a.alike(&super::Asked::of("Takvimimdeki yarınki toplantıları listele ve hazırlık notu yaz.")));
        // Words too short to say anything are alike only when they are the same.
        assert!(super::Asked::of("ok ok ok ok ok ok").alike(&super::Asked::of("OK ok ok  ok ok ok")));
        assert!(!super::Asked::of("ok ok ok ok ok ok").alike(&super::Asked::of("no no no no no no")));
    }
}
