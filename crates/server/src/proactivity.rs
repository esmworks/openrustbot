//! What a person's bots start by themselves, held to one setting of the person's: a reminder of what a look at a quiet
//! chat noticed (`loose_ends`) or of a promise (`promises`), a follow-up a bot set on its own idea (`followups`), the
//! one turn more an unmet goal earns (`turn_goal`), and the assistant's looks over their work (`work_finder`). Each is
//! started where it always was; before it starts it passes here.
//!
//! Three levels. `Off`: none of these start and no quiet chat is looked over. `Remind`: all but the looks over the
//! work. `Assist`: those too, which only read (`Look::Assist`) and offer the rest in words, so the person's answer is a
//! turn of their own with its approvals. The last is the work finder's routine being on, not kept twice.
//!
//! What the person asked for is never held here: their messages, the routines they made, and the reminders they told
//! a bot to give them (`followups.asked`), nor the reports of work they gave a bot.
//!
//! Within a level the turns of a day are counted, and what they cost, besides the spending limits everything has. Past
//! either, while the person paused it, and in the night, a reminder waits and comes later; it is not lost. A goal's
//! turn is the end of work the person is at, so the night does not hold it, but nothing makes it up later. A deadline's
//! reminder was given its time within the person's hours when it was made (`Hours::remind_at`), which may be the
//! evening's last minute, so the night is not asked again for it.
//!
//! Nothing here reads what a mail or a page says, and no model is asked whether to start: words from outside cannot
//! talk it into a turn. The bots' upkeep of their own notes and skills tells the person nothing and has switches of
//! its own (`memory_review`, `skill_finder`).

use crate::App;
use crate::person_hours::Hours;
use i18n::Key;
use protocol::{EditMemorySettings, PROACTIVE_TURNS, ProactiveDay, ProactiveKind, ProactiveTurn, Proactivity, Routine, Schedule};
use sqlx::Row;

/// What a turn was about is cut to this for Today.
const WHAT_CHARS: usize = 160;
/// A turn is remembered this long, and Today shows this many of a day.
const KEEP_MS: i64 = 30 * 86_400_000;
const SHOWN: i64 = 50;
/// The work finder's own times start this much before the person's hours may, so what it found is there as they begin.
const LOOK_AHEAD_MS: i64 = 3_600_000;

/// Held from the count to the turn it lets through: two at once would both be the day's last.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) async fn one_at_a_time() -> tokio::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().await
}

/// Whether something may start by itself now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    Yes,
    /// The person lets nothing start by itself.
    Off,
    /// Not before then, and why, for a run's history.
    Later(i64, &'static str),
}

const WHY_OFF: &str = "The person lets nothing start by itself.";
const WHY_PAUSED: &str = "The person paused what bots start by themselves.";
const WHY_TURNS: &str = "The day's turns that bots may start by themselves are used up.";
const WHY_COST: &str = "What bots start by themselves reached the most it may cost in a day.";
const WHY_HOURS: &str = "It is outside the hours the person hears from their bots in.";

struct Kept {
    off: bool,
    turns: u32,
    usd: Option<f64>,
    paused_until: Option<i64>,
}

async fn kept(app: &App, person: &str) -> anyhow::Result<Kept> {
    let row: Option<(bool, i64, Option<f64>, Option<i64>)> =
        sqlx::query_as("SELECT proactive_off, proactive_turns, proactive_usd, proactive_paused_until FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    let (off, turns, usd, paused_until) = row.unwrap_or((false, 20, None, None));
    Ok(Kept { off, turns: u32::try_from(turns).unwrap_or(20), usd, paused_until: paused_until.filter(|until| *until > crate::now_ms()) })
}

pub(crate) async fn is_off(app: &App, person: &str) -> anyhow::Result<bool> {
    Ok(kept(app, person).await?.off)
}

/// Whether there is room for one more turn at `now`.
pub(crate) async fn room(app: &App, person: &str, now: i64) -> anyhow::Result<Room> {
    let kept = kept(app, person).await?;
    let hours = crate::person_hours::of(app, person).await?;
    if let Some(held) = held(app, person, &kept, &hours, now).await? {
        return Ok(held);
    }
    Ok(if turns(app, person, hours.day_start(now)).await? >= kept.turns { Room::Later(hours.morning_after(now), WHY_TURNS) } else { Room::Yes })
}

/// Whether a small look at a quiet chat waits, and till when; it is no turn, so only the pause and the cost hold it.
pub(crate) async fn small_look_waits(app: &App, person: &str, now: i64) -> anyhow::Result<Option<i64>> {
    let (kept, hours) = (kept(app, person).await?, crate::person_hours::of(app, person).await?);
    Ok(match held(app, person, &kept, &hours, now).await? {
        Some(Room::Later(at, _)) => Some(at),
        Some(Room::Off) => Some(hours.next_day(now)),
        _ => None,
    })
}

/// What holds everything alike: the level, the pause and the cost.
async fn held(app: &App, person: &str, kept: &Kept, hours: &Hours, now: i64) -> anyhow::Result<Option<Room>> {
    if kept.off {
        return Ok(Some(Room::Off));
    }
    if let Some(until) = kept.paused_until {
        return Ok(Some(Room::Later(until, WHY_PAUSED)));
    }
    if let Some(limit) = kept.usd
        && cost(app, person, hours.day_start(now)).await? >= limit
    {
        return Ok(Some(Room::Later(hours.morning_after(now), WHY_COST)));
    }
    Ok(None)
}

/// The turns started by themselves since `since`; a look the person asked for by hand is not one.
async fn turns(app: &App, person: &str, since: i64) -> anyhow::Result<u32> {
    let n: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM proactive_turns WHERE person = ?1 AND at >= ?2)
              + (SELECT COUNT(*) FROM people p JOIN routine_runs r ON r.routine = p.work_finder
                  WHERE p.id = ?1 AND r.started_at >= ?2 AND r.slot IS NOT NULL AND r.status != 'skipped')",
    )
    .bind(person)
    .bind(since)
    .fetch_one(&app.hub.read)
    .await?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// What these turns, the looks over the work and the small looks at quiet chats cost since `since`.
async fn cost(app: &App, person: &str, since: i64) -> anyhow::Result<f64> {
    let usd: Option<f64> = sqlx::query_scalar(
        "SELECT SUM(cost_usd) FROM turn_usage WHERE person = ?1 AND at >= ?2 AND (turn LIKE 'loose-ends-%'
              OR turn IN (SELECT turn FROM proactive_turns WHERE person = ?1 AND turn IS NOT NULL)
              OR routine = (SELECT work_finder FROM people WHERE id = ?1))",
    )
    .bind(person)
    .bind(since)
    .fetch_one(&app.hub.read)
    .await?;
    // Nothing summed is -0.0, which the apps would write as "-$0.00".
    Ok(usd.unwrap_or(0.0) + 0.0)
}

/// Counts the turn about to start in `chat` with `prompt`.
pub(crate) async fn starts(app: &App, chat: &crate::hub::ChatRow, kind: ProactiveKind, what: &str, prompt: &str) -> anyhow::Result<()> {
    let now = crate::now_ms();
    let what: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(WHAT_CHARS).collect();
    let mut w = app.hub.writer().await;
    sqlx::query("DELETE FROM proactive_turns WHERE person = ? AND at < ?").bind(&chat.owner).bind(now - KEEP_MS).execute(&mut *w).await?;
    sqlx::query("INSERT INTO proactive_turns (id, person, bot, chat, kind, what, at, prompt) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(crate::new_id())
        .bind(&chat.owner)
        .bind(&chat.bot.id)
        .bind(&chat.id)
        .bind(kind_word(kind))
        .bind(what)
        .bind(now)
        .bind(prompt)
        .execute(&mut *w)
        .await?;
    Ok(())
}

/// The turn of `chat` that runs now began with `prompt`: when it is one that started by itself, what it costs is known
/// by the turn.
pub(crate) async fn runs(app: &App, chat: &str, prompt: &str) {
    let done = async {
        // Asked first without the writer: nearly every turn is none of these.
        let one: Option<String> = sqlx::query_scalar("SELECT id FROM proactive_turns WHERE chat = ? AND prompt = ? ORDER BY at LIMIT 1").bind(chat).bind(prompt).fetch_optional(&app.hub.read).await?;
        let (Some(id), Some(turn)) = (one, app.hub.running_turn(chat).await) else { return anyhow::Ok(()) };
        sqlx::query("UPDATE proactive_turns SET turn = ?, prompt = NULL WHERE id = ?").bind(turn).bind(id).execute(&mut *app.hub.writer().await).await?;
        Ok(())
    };
    if let Err(e) = done.await {
        tracing::warn!(chat, "cannot tell which turn started by itself: {e:#}");
    }
}

/// Lets the turn an unmet goal earns start in `chat`, and counts it; whether it may.
pub(crate) async fn goal_goes_on(app: &App, chat: &str, goal: &str, prompt: &str) -> bool {
    let asked = async {
        let Some(row) = app.hub.chat(chat).await? else { return anyhow::Ok(false) };
        let _one = one_at_a_time().await;
        if room(app, &row.owner, crate::now_ms()).await? != Room::Yes {
            return Ok(false);
        }
        starts(app, &row, ProactiveKind::Goal, goal, prompt).await?;
        Ok(true)
    };
    asked.await.unwrap_or_else(|e| {
        tracing::warn!(chat, "cannot tell whether a bot may go on with its goal, so it does not: {e:#}");
        false
    })
}

/// Why the look over `person`'s work due at `now` does not go, when what starts by itself holds it. Its times are the
/// work finder's until the person chose others, and only those are kept to the person's hours.
pub(crate) async fn holds_look(app: &App, person: &str, routine: &Routine, now: i64) -> Option<&'static str> {
    let asked = async {
        let hours = crate::person_hours::of(app, person).await?;
        let made = matches!(&routine.schedule, Schedule::Cron { expr } if expr == crate::work_finder::TIMES);
        if made && !hours.awake(now) && !hours.awake(now + LOOK_AHEAD_MS) {
            return anyhow::Ok(Some(WHY_HOURS));
        }
        Ok(match room(app, person, now).await? {
            Room::Yes => None,
            Room::Off => Some(WHY_OFF),
            Room::Later(_, why) => Some(why),
        })
    };
    asked.await.unwrap_or_else(|e| {
        tracing::warn!(routine = routine.id, "cannot tell whether a look over a person's work may go, so it does: {e:#}");
        None
    })
}

fn kind_word(kind: ProactiveKind) -> &'static str {
    match kind {
        ProactiveKind::Reminder => "reminder",
        ProactiveKind::Goal => "goal",
        ProactiveKind::Look => "look",
        ProactiveKind::FollowUp | ProactiveKind::Unknown => "followUp",
    }
}

fn kind_of(word: &str) -> ProactiveKind {
    match word {
        "reminder" => ProactiveKind::Reminder,
        "goal" => ProactiveKind::Goal,
        "look" => ProactiveKind::Look,
        _ => ProactiveKind::FollowUp,
    }
}

pub(crate) async fn level(app: &App, person: &str) -> anyhow::Result<Proactivity> {
    Ok(if is_off(app, person).await? {
        Proactivity::Off
    } else if crate::work_finder::on(app, person).await? {
        Proactivity::Assist
    } else {
        Proactivity::Remind
    })
}

/// The person's day of it, for Today.
pub async fn day(app: &App, person: &str, now: i64) -> anyhow::Result<ProactiveDay> {
    let kept = kept(app, person).await?;
    let hours = crate::person_hours::of(app, person).await?;
    let since = hours.day_start(now);
    let rows = sqlx::query(
        "SELECT kind, what, bot, chat, at FROM proactive_turns WHERE person = ?1 AND at >= ?2
         UNION ALL SELECT 'look', '', o.bot, COALESCE(r.chat, o.chat), r.started_at FROM people p JOIN routines o ON o.id = p.work_finder JOIN routine_runs r ON r.routine = o.id
              WHERE p.id = ?1 AND r.started_at >= ?2 AND r.slot IS NOT NULL AND r.status != 'skipped'
         ORDER BY 5 DESC LIMIT ?3",
    )
    .bind(person)
    .bind(since)
    .bind(SHOWN)
    .fetch_all(&app.hub.read)
    .await?;
    let did = rows.iter().map(|r| ProactiveTurn { kind: kind_of(r.get(0)), what: r.get(1), bot: r.get(2), chat: r.get(3), at: r.get(4) }).collect();
    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM followups WHERE owner = ? AND status = 'open' AND held IS NOT NULL").bind(person).fetch_one(&app.hub.read).await?;
    let looks: Option<i64> = sqlx::query_scalar("SELECT looks FROM loose_end_looks WHERE person = ? AND day = ?").bind(person).bind(hours.day(now)).fetch_optional(&app.hub.read).await?;
    Ok(ProactiveDay {
        level: level(app, person).await?,
        turns: turns(app, person, since).await?,
        turns_max: kept.turns,
        cost_usd: cost(app, person, since).await?,
        cost_max_usd: kept.usd,
        paused_until: kept.paused_until,
        held: u32::try_from(waiting).unwrap_or(0),
        looks: looks.and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        did,
    })
}

/// Puts the person's choices beside the rest of their settings.
pub(crate) async fn read_into(app: &App, person: &str, settings: &mut protocol::MemorySettings) -> anyhow::Result<()> {
    let kept = kept(app, person).await?;
    settings.proactivity = Some(level(app, person).await?);
    settings.proactive_turns = Some(kept.turns);
    settings.proactive_usd = kept.usd;
    settings.proactive_paused_until = kept.paused_until;
    // Its routine may have been switched on by hand; its looks do not go while nothing may start by itself.
    settings.work_finder &= !kept.off;
    Ok(())
}

/// Whether what an edit asks of this can be kept; asked before anything of the edit is.
pub(crate) fn check(edit: &EditMemorySettings) -> Result<(), crate::api::Failure> {
    if edit.proactive_turns.is_some_and(|n| !PROACTIVE_TURNS.contains(&n)) || edit.proactivity == Some(Proactivity::Unknown) {
        return Err(crate::api::bad(Key::ProactiveTurns));
    }
    crate::usage::check_limit(edit.proactive_usd).map_err(crate::api::bad)?;
    Ok(())
}

/// Keeps the person's choices. The level comes last: an assistant that cannot follow the work leaves it as it was.
pub(crate) async fn edit(app: &App, me: &protocol::Person, edit: &EditMemorySettings) -> Result<(), crate::notes::Error> {
    if let Some(n) = edit.proactive_turns {
        sqlx::query("UPDATE people SET proactive_turns = ? WHERE id = ?").bind(n).bind(&me.id).execute(&mut *app.hub.writer().await).await?;
    }
    if let Some(usd) = edit.proactive_usd {
        let usd = crate::usage::check_limit(Some(usd)).map_err(crate::notes::Error::Refused)?;
        sqlx::query("UPDATE people SET proactive_usd = ? WHERE id = ?").bind(usd).bind(&me.id).execute(&mut *app.hub.writer().await).await?;
    }
    if let Some(paused) = edit.proactive_paused {
        let now = crate::now_ms();
        let until = if paused { Some(crate::person_hours::of(app, &me.id).await?.morning_after(now)) } else { None };
        sqlx::query("UPDATE people SET proactive_paused_until = ? WHERE id = ?").bind(until).bind(&me.id).execute(&mut *app.hub.writer().await).await?;
    }
    // An app from before the levels has only the switch for the looks over the work.
    let (looks, off) = match edit.proactivity {
        Some(Proactivity::Off) => (Some(false), Some(true)),
        Some(Proactivity::Remind) => (Some(false), Some(false)),
        Some(Proactivity::Assist) => (Some(true), Some(false)),
        Some(Proactivity::Unknown) | None => (edit.work_finder, edit.work_finder.filter(|on| *on).map(|_| false)),
    };
    if let Some(on) = looks {
        crate::work_finder::switch(app, me, on, edit.timezone.as_deref()).await?;
    }
    if let Some(off) = off {
        if !off && is_off(app, &me.id).await? {
            // What came due meanwhile is on Today; telling all of it at once now would help nobody.
            crate::followups::drop_missed_reminders(app, &me.id).await?;
        }
        sqlx::query("UPDATE people SET proactive_off = ? WHERE id = ?").bind(off).bind(&me.id).execute(&mut *app.hub.writer().await).await?;
    }
    if edit.proactive_turns.is_some() || edit.proactive_usd.is_some() || edit.proactive_paused == Some(false) || off.is_some() {
        // What waits may have room now, and passes here again as it comes.
        crate::followups::let_go(app, &me.id).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_read_back_as_it_was_kept() {
        for kind in [ProactiveKind::Reminder, ProactiveKind::FollowUp, ProactiveKind::Goal, ProactiveKind::Look] {
            assert_eq!(kind_of(kind_word(kind)), kind);
        }
    }

    #[test]
    fn a_limit_the_apps_do_not_offer_is_refused() {
        let edit = |proactive_turns, proactive_usd| EditMemorySettings { proactive_turns, proactive_usd, ..Default::default() };
        assert!(check(&edit(Some(5), Some(2.5))).is_ok() && check(&edit(None, Some(0.0))).is_ok(), "none is no limit");
        assert!(check(&edit(Some(7), None)).is_err() && check(&edit(None, Some(-1.0))).is_err());
    }
}
