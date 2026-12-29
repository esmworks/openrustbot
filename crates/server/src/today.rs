//! The person's day (`GET /api/today`): what bots wait on them for, what each bot did, and how their routines ran.
//! Everything is read from the person's own chats and routines, so a bot shared with them counts only for the
//! chats they had with it, and another person's work never shows.

use protocol::{BotDay, Today, Week};
use sqlx::Row;

use crate::App;

pub async fn of(app: &App, person: &str, since: i64, timezone: Option<&str>) -> anyhow::Result<Today> {
    let read = &app.hub.read;
    // A card waits only while its turn runs; one left pending by a turn that is over waits for nobody.
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT k.id FROM cards k JOIN chats c ON c.id = k.chat JOIN turns t ON t.id = k.turn AND t.status = 'running'
         WHERE c.owner = ? AND k.state = 'pending' ORDER BY k.created_at, k.rowid",
    )
    .bind(person)
    .fetch_all(read)
    .await?;
    let mut waiting = Vec::with_capacity(ids.len());
    for id in ids {
        waiting.extend(app.hub.card(&id).await?);
    }

    let (cost_usd, cost_by_bot) = crate::usage::person_costs(app, person, since).await?;
    let bots = sqlx::query(
        "SELECT t.bot, COUNT(*), SUM(t.status = 'failed') FROM turns t JOIN chats c ON c.id = t.chat
         WHERE c.owner = ? AND t.ended_at >= ? AND t.status != 'running'
         GROUP BY t.bot ORDER BY COUNT(*) DESC, t.bot",
    )
    .bind(person)
    .bind(since)
    .fetch_all(read)
    .await?
    .iter()
    .map(|r| {
        let bot: String = r.get(0);
        let cost_usd = cost_by_bot.get(&bot).copied().unwrap_or(0.0);
        BotDay { bot, turns: r.get::<i64, _>(1) as u32, failed: r.get::<i64, _>(2) as u32, cost_usd }
    })
    .collect();

    let runs = sqlx::query(
        "SELECT r.id, r.routine, r.slot, r.started_at, r.ended_at, r.status, r.reason, r.message, r.outcome, r.resume_at,
                COALESCE(r.chat, o.chat) AS chat
         FROM routine_runs r JOIN routines o ON o.id = r.routine
         WHERE o.owner = ? AND r.started_at >= ? ORDER BY r.started_at DESC, r.rowid DESC LIMIT 200",
    )
    .bind(person)
    .bind(since)
    .fetch_all(read)
    .await?
    .iter()
    .map(crate::routines::run_of)
    .collect();

    // The last run that ended one way or another; a skipped slot says nothing about whether the routine works. A
    // routine switched off waits for nothing.
    let failing = sqlx::query_scalar(
        "SELECT o.id FROM routines o WHERE o.owner = ? AND o.enabled = 1 AND (
             SELECT r.status FROM routine_runs r WHERE r.routine = o.id AND r.status IN ('done', 'failed', 'stopped')
             ORDER BY r.started_at DESC, r.rowid DESC LIMIT 1) = 'failed'
         ORDER BY o.name",
    )
    .bind(person)
    .fetch_all(read)
    .await?;

    let week = week(app, person, since - 6 * 24 * 3600 * 1000).await?;
    let promises = crate::promises::open(app, person).await?;
    let open_flags: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_flags WHERE owner = ? AND state = 'open'")
        .bind(person)
        .fetch_one(read)
        .await?;
    let proactive = crate::proactivity::day(app, person, crate::now_ms()).await?;
    // Something to have a bot do that nobody asked about is not offered to someone who wants nothing by itself.
    let routine_ideas = match proactive.level {
        protocol::Proactivity::Off => Vec::new(),
        _ => crate::today_ideas::routine_ideas(app, person, crate::now_ms(), timezone).await?,
    };
    let alerts = crate::routine_alerts::open(app, person).await?;
    let loose_ends = crate::loose_ends::open(app, person, crate::loose_ends::Which::Shown).await?;
    Ok(Today {
        waiting,
        bots,
        runs,
        failing,
        cost_usd,
        week,
        second: Vec::new(),
        promises,
        open_flags: open_flags as u32,
        routine_ideas,
        alerts,
        arrivals: Vec::new(),
        loose_ends,
        proactive: Some(proactive),
    })
}

/// The person's turns that ended, their routines' runs that ended done or failed, and what their turns cost, since
/// `since`.
async fn week(app: &App, person: &str, since: i64) -> anyhow::Result<Week> {
    let read = &app.hub.read;
    let turns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM turns t JOIN chats c ON c.id = t.chat WHERE c.owner = ? AND t.ended_at >= ? AND t.status != 'running'",
    )
    .bind(person)
    .bind(since)
    .fetch_one(read)
    .await?;
    let runs = sqlx::query(
        "SELECT SUM(r.status = 'done'), SUM(r.status = 'failed') FROM routine_runs r JOIN routines o ON o.id = r.routine
         WHERE o.owner = ? AND r.started_at >= ?",
    )
    .bind(person)
    .bind(since)
    .fetch_one(read)
    .await?;
    let (cost_usd, _) = crate::usage::person_costs(app, person, since).await?;
    let count = |sql: &'static str| async move {
        sqlx::query_scalar::<_, i64>(sql).bind(person).bind(since).fetch_one(read).await.map(|n| n as u32)
    };
    let cards_answered = count(
        "SELECT COUNT(*) FROM cards k JOIN chats c ON c.id = k.chat WHERE c.owner = ? AND k.answered_at >= ? AND k.state = 'answered'",
    )
    .await?;
    let minutes = count("SELECT COUNT(*) FROM meetings WHERE owner = ? AND updated_at >= ? AND status = 'ready'").await?;
    let mails_received =
        count("SELECT COUNT(*) FROM bot_mails m JOIN bots b ON b.id = m.bot WHERE b.owner = ? AND m.received_at >= ?").await?;
    Ok(Week {
        turns: turns as u32,
        runs_done: runs.get::<Option<i64>, _>(0).unwrap_or(0) as u32,
        runs_failed: runs.get::<Option<i64>, _>(1).unwrap_or(0) as u32,
        cost_usd,
        cards_answered,
        minutes,
        mails_received,
    })
}
