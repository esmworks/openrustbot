//! Follow-ups: things a bot keeps for itself to come back to. A bot sets one from its chat with `followup_add`; at its
//! time the bot is woken once in that same chat with its note. A follow-up is not a routine: it runs once, has no
//! schedule and does not show among the routines. The person sees a bot's open follow-ups on its page and may drop
//! them.
//!
//! A follow-up may instead wait for something, a page or a file (`followup_watch.rs`): it is looked at every so often
//! with no AI, and its time is when it gives up.
//!
//! One the person did not ask for, a bot's own idea or a reminder nobody ordered, starts only as far as the person lets
//! bots start things by themselves (`proactivity`): it may wait for the next morning, and several that come to one chat
//! at once wake its bot once for all of them.

use crate::notes::Error;
use crate::proactivity::Room;
use crate::{App, new_id, now_ms};
use i18n::Key;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use protocol::{FollowUp, FollowUpWatch, ProactiveKind};
use sqlx::Row;

/// The longest note, in characters.
pub const NOTE_MAX: usize = 1_000;
/// Open follow-ups one person may have, so a bot that keeps adding them cannot fill the schedule.
pub const OPEN_MAX: i64 = 200;
/// How far ahead a follow-up may be set.
const HORIZON_MS: i64 = 2 * 366 * 86_400_000;
/// Woken at one look at most; the rest come at the next.
const PER_TICK: i64 = 10;
/// A follow-up that came up or was dropped is kept this long.
const KEEP_MS: i64 = 30 * 86_400_000;
/// A follow-up that could not come up for this long (the server was off) is dropped rather than brought up stale.
const STALE_MS: i64 = 7 * 86_400_000;
/// The hour a day without a time means.
const MORNING: i8 = 9;

const MINUTE: i64 = 60_000;
/// How long after it was woken for a mail a bot that waits for the same one goes on with that wait.
const GOES_ON_MS: i64 = 60 * MINUTE;

const COLUMNS: &str = "id, bot, note, due_at, created_at, watch, checked_at, trouble";

fn follow_up(r: &sqlx::sqlite::SqliteRow) -> FollowUp {
    let watch = watch_of(r.get(5)).map(|w| FollowUpWatch { checked_at: r.get(6), trouble: r.get(7), ..w });
    FollowUp { id: r.get(0), bot: r.get(1), note: r.get(2), due_at: r.get(3), created_at: r.get(4), watch }
}

/// The watch kept as JSON; one that cannot be read is none, so the follow-up still comes up at its time.
fn watch_of(json: Option<String>) -> Option<FollowUpWatch> {
    serde_json::from_str(&json?).ok()
}

/// A bot's open follow-ups of `owner`, the soonest first.
pub async fn list(app: &App, owner: &str, bot: &str) -> anyhow::Result<Vec<FollowUp>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM followups WHERE owner = ? AND bot = ? AND status = 'open' ORDER BY due_at, created_at"))
    .bind(owner)
    .bind(bot)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows.iter().map(follow_up).collect())
}

/// Whose follow-up it is, and the bot and chat it comes up by and in.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub owner: &'a str,
    pub bot: &'a str,
    pub chat: &'a str,
}

/// The next `most` follow-ups of all the person's bots.
pub(crate) async fn coming(app: &App, owner: &str, most: i64) -> anyhow::Result<Vec<FollowUp>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM followups WHERE owner = ? AND status = 'open' ORDER BY due_at, created_at LIMIT ?")).bind(owner).bind(most).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(follow_up).collect())
}

/// Keeps a follow-up for the bot, woken in the chat at `due_at`; with `watch`, woken when it is seen, or at `due_at` to
/// say it was not. `asked` when the person asked for it.
pub async fn add(app: &App, place: Place<'_>, note: &str, due_at: i64, watch: Option<FollowUpWatch>, asked: bool) -> Result<FollowUp, Error> {
    let Place { owner, bot, chat } = place;
    let note = note.trim();
    if note.is_empty() {
        return Err(Error::Refused(Key::FollowUpNote.into()));
    }
    if note.chars().count() > NOTE_MAX {
        return Err(Error::Refused(i18n::Text::with(Key::FollowUpNoteLong, [("max", NOTE_MAX.to_string())])));
    }
    let now = now_ms();
    if due_at <= now {
        return Err(Error::Refused(Key::FollowUpPast.into()));
    }
    if due_at > now + HORIZON_MS {
        return Err(Error::Refused(Key::FollowUpFar.into()));
    }
    let json = watch.as_ref().map(serde_json::to_string).transpose().map_err(anyhow::Error::from)?;
    let made = FollowUp { id: new_id(), bot: bot.into(), note: note.into(), due_at, created_at: now, watch };
    // One statement on the writer, so two adds at once cannot pass the limits together. A watch is looked at first
    // at once, which for a page watched for change keeps what later looks are compared with.
    let inserted = sqlx::query(
        "INSERT INTO followups (id, owner, bot, chat, note, due_at, created_at, asked, watch, next_check_at)
         SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, CASE WHEN ? IS NULL THEN NULL ELSE ? END
          WHERE (SELECT COUNT(*) FROM followups WHERE owner = ? AND status = 'open') < ?
            AND (? IS NULL OR (SELECT COUNT(*) FROM followups WHERE owner = ? AND status = 'open' AND watch IS NOT NULL) < ?)",
    )
    .bind(&made.id)
    .bind(owner)
    .bind(bot)
    .bind(chat)
    .bind(note)
    .bind(due_at)
    .bind(now)
    .bind(asked)
    .bind(&json)
    .bind(&json)
    .bind(now)
    .bind(owner)
    .bind(OPEN_MAX)
    .bind(&json)
    .bind(owner)
    .bind(crate::followup_watch::OPEN_MAX)
    .execute(&mut *app.hub.writer().await)
    .await
    .map_err(anyhow::Error::from)?;
    if inserted.rows_affected() == 0 {
        // Which limit refused it: a watch may be refused by either.
        let watches: i64 = if json.is_some() {
            sqlx::query_scalar("SELECT COUNT(*) FROM followups WHERE owner = ? AND status = 'open' AND watch IS NOT NULL")
                .bind(owner)
                .fetch_one(&app.hub.read)
                .await
                .map_err(anyhow::Error::from)?
        } else {
            0
        };
        let max = if json.is_some() && watches >= crate::followup_watch::OPEN_MAX { crate::followup_watch::OPEN_MAX } else { OPEN_MAX };
        return Err(Error::Refused(i18n::Text::with(Key::FollowUpsFull, [("max", max.to_string())])));
    }
    app.routines_changed.notify_one();
    Ok(made)
}

/// Drops an open follow-up of `owner`'s; whether there was one. With `bot`, only that bot's.
pub async fn drop_one(app: &App, owner: &str, bot: Option<&str>, id: &str) -> anyhow::Result<bool> {
    let done = sqlx::query(
        "UPDATE followups SET status = 'dropped', closed_at = ? WHERE id = ? AND owner = ? AND status = 'open' AND (? IS NULL OR bot = ?)",
    )
    .bind(now_ms())
    .bind(id)
    .bind(owner)
    .bind(bot)
    .bind(bot)
    .execute(&mut *app.hub.writer().await)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Moves an open follow-up still to come to `at`.
pub(crate) async fn put_at(app: &App, id: &str, at: i64) -> anyhow::Result<()> {
    sqlx::query("UPDATE followups SET due_at = ?, held = NULL WHERE id = ? AND status = 'open' AND due_at > ?").bind(at).bind(id).bind(now_ms()).execute(&mut *app.hub.writer().await).await?;
    app.routines_changed.notify_one();
    Ok(())
}

/// Holds an open follow-up till `at`: it neither comes nor is looked at before. What it waits for and comes meanwhile
/// is seen by the look then.
pub(crate) async fn put_after(app: &App, id: &str, at: i64) -> anyhow::Result<()> {
    // The largest of a value and none is none, so one that waits for nothing gets no look.
    sqlx::query("UPDATE followups SET due_at = MAX(due_at, ?), next_check_at = MAX(next_check_at, ?), held = NULL WHERE id = ? AND status = 'open'")
        .bind(at)
        .bind(at)
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

/// Has an open follow-up that waits for something looked at by `at`, when its next look is later.
pub(crate) async fn look_by(app: &App, id: &str, at: i64) -> anyhow::Result<()> {
    sqlx::query("UPDATE followups SET next_check_at = MIN(next_check_at, ?) WHERE id = ? AND status = 'open'").bind(at).bind(id).execute(&mut *app.hub.writer().await).await?;
    app.routines_changed.notify_one();
    Ok(())
}

/// The follow-up that woke `bot` in `chat` within the last [`GOES_ON_MS`] for a mail of `who`, and when the look that
/// saw it began: a bot that goes on waiting would miss a mail that came between that look and now.
pub(crate) async fn woken_by_mail(app: &App, owner: &str, bot: &str, chat: &str, who: &str) -> anyhow::Result<Option<(String, i64)>> {
    let rows = sqlx::query(
        "SELECT id, watch, closed_at, next_check_at FROM followups WHERE owner = ? AND bot = ? AND chat = ? AND status = 'fired' AND watch IS NOT NULL AND closed_at > ?
          ORDER BY closed_at DESC",
    )
    .bind(owner)
    .bind(bot)
    .bind(chat)
    .bind(now_ms() - GOES_ON_MS)
    .fetch_all(&app.hub.read)
    .await?;
    let who = crate::search::fold(who);
    Ok(rows.iter().find_map(|r| {
        let watch = watch_of(r.get(1)).filter(|w| w.kind == protocol::WatchKind::Mail && crate::search::fold(&w.target) == who)?;
        // The next look was set as this one began.
        let began = r.get::<Option<i64>, _>(3).map_or(i64::MAX, |next| next - i64::from(watch.every_minutes) * MINUTE);
        Some((r.get(0), began.min(r.get(2))))
    }))
}

/// Who owns an open follow-up and which bot keeps it.
pub async fn owner_of(app: &App, id: &str) -> anyhow::Result<Option<(String, String)>> {
    Ok(sqlx::query_as("SELECT owner, bot FROM followups WHERE id = ? AND status = 'open'").bind(id).fetch_optional(&app.hub.read).await?)
}

/// Whether what woke `bot` in `chat` last, within [`GOES_ON_MS`], was something the person asked for; true when nothing
/// did, as in a routine of theirs.
pub(crate) async fn woken_for_person(app: &App, bot: &str, chat: &str) -> anyhow::Result<bool> {
    let last: Option<bool> = sqlx::query_scalar("SELECT asked FROM followups WHERE bot = ? AND chat = ? AND status = 'fired' AND closed_at > ? ORDER BY closed_at DESC LIMIT 1")
        .bind(bot)
        .bind(chat)
        .bind(now_ms() - GOES_ON_MS)
        .fetch_optional(&app.hub.read)
        .await?;
    Ok(last.unwrap_or(true))
}

/// The follow-ups that can be woken now: a paused bot's wait, open, for it to be resumed, those a person did not ask for
/// wait while they let nothing start by itself, and a removed person's are never woken. All are left out of what is due and of when the next one is, or the beat would find them due on
/// every turn and never sleep.
const WAKEABLE: &str = "owner NOT IN (SELECT id FROM people WHERE removed_at IS NOT NULL)
     AND bot NOT IN (SELECT id FROM bots WHERE paused_at IS NOT NULL)
     AND (asked = 1 OR owner NOT IN (SELECT id FROM people WHERE proactive_off = 1))";
/// The reminders nobody ordered that were given their time within the person's hours: of a loose end or a promise.
const REMINDERS: &str = "SELECT reminder FROM loose_ends WHERE reminder IS NOT NULL UNION SELECT reminder FROM promises WHERE reminder IS NOT NULL";
/// How soon the beat looks again at a follow-up that is due but was not woken.
const RETRY_MS: i64 = 5_000;

/// A follow-up about to wake its bot.
struct Due {
    id: String,
    owner: String,
    bot: String,
    chat: String,
    note: String,
    due_at: i64,
    created_at: i64,
    asked: bool,
    watch: Option<FollowUpWatch>,
    /// What a look saw of what it waits for, when it could not come up then.
    seen: Option<String>,
}

/// Whether two come up in one turn: both only a time, in one chat, and neither asked for by the person, who hears of
/// what they did ask for by itself.
fn together(a: &Due, b: &Due) -> bool {
    !a.asked && !b.asked && a.watch.is_none() && b.watch.is_none() && a.chat == b.chat && a.bot == b.bot && a.owner == b.owner
}

/// Wakes the bots whose follow-ups are due at `now`, once each, and gives the time of the next one.
pub async fn tick(app: &std::sync::Arc<App>, now: i64) -> anyhow::Result<Option<i64>> {
    let rows = sqlx::query(&format!(
        "SELECT id, owner, bot, chat, note, due_at, created_at, watch, checked_at, trouble, asked, seen FROM followups
         WHERE status = 'open' AND due_at <= ? AND {WAKEABLE} ORDER BY due_at LIMIT ?"
    ))
    .bind(now)
    .bind(PER_TICK)
    .fetch_all(&app.hub.read)
    .await?;
    let mut due: Vec<Vec<Due>> = Vec::new();
    for r in &rows {
        let watch = watch_of(r.get(7)).map(|w| FollowUpWatch { checked_at: r.get(8), trouble: r.get(9), ..w });
        let one = Due { id: r.get(0), owner: r.get(1), bot: r.get(2), chat: r.get(3), note: r.get(4), due_at: r.get(5), created_at: r.get(6), asked: r.get(10), watch, seen: r.get(11) };
        match due.iter_mut().find(|with| with.first().is_some_and(|first| together(first, &one))) {
            Some(with) => with.push(one),
            None => due.push(vec![one]),
        }
    }
    for those in &due {
        let prompt = match those.as_slice() {
            [Due { watch: Some(w), seen: Some(found), note, created_at, .. }] => crate::followup_watch::seen_prompt(note, w, &local(*created_at), found),
            [Due { watch: Some(w), note, created_at, .. }] => crate::followup_watch::gave_up_prompt(note, w, &local(*created_at)),
            those => due_prompt(those),
        };
        if let Err(e) = wake(app, now, those, prompt).await {
            tracing::error!(followup = those.first().map(|d| d.id.as_str()), "cannot wake a bot for its follow-up: {e:#}");
        }
    }
    look_at_watches(app, now).await?;
    sqlx::query("DELETE FROM followups WHERE status != 'open' AND closed_at < ?")
        .bind(now - KEEP_MS)
        .execute(&mut *app.hub.writer().await)
        .await?;
    let next: Option<i64> = sqlx::query_scalar(&format!(
        "SELECT MIN(MIN(due_at), COALESCE(MIN(next_check_at), MIN(due_at))) FROM followups WHERE status = 'open' AND {WAKEABLE}"
    ))
    .fetch_one(&app.hub.read)
    .await?;
    // A follow-up whose waking failed is still open and already due; the beat waits a moment instead of asking again
    // at once.
    Ok(next.map(|n| n.max(now + RETRY_MS)))
}

/// Claims the watches due a look now and looks at each in a task of its own, so a slow page holds up neither the
/// beat nor the other watches. The next look is set before it starts: a look that hangs is not started again at once.
async fn look_at_watches(app: &std::sync::Arc<App>, now: i64) -> anyhow::Result<()> {
    let due = sqlx::query(&format!(
        "SELECT id, owner, bot, chat, note, created_at, watch, watch_hash, asked, due_at FROM followups
         WHERE status = 'open' AND watch IS NOT NULL AND next_check_at <= ? AND due_at > ? AND {WAKEABLE}
         ORDER BY next_check_at LIMIT ?"
    ))
    .bind(now)
    .bind(now)
    .bind(PER_TICK)
    .fetch_all(&app.hub.read)
    .await?;
    for row in due {
        let id: String = row.get(0);
        let Some(watch) = watch_of(row.get(6)) else {
            // Unreadable: no more looks, it comes up at its time.
            sqlx::query("UPDATE followups SET next_check_at = NULL WHERE id = ?").bind(&id).execute(&mut *app.hub.writer().await).await?;
            continue;
        };
        let next = now + i64::from(watch.every_minutes) * MINUTE;
        let claimed = sqlx::query("UPDATE followups SET next_check_at = ? WHERE id = ? AND status = 'open' AND next_check_at <= ?")
            .bind(next)
            .bind(&id)
            .bind(now)
            .execute(&mut *app.hub.writer().await)
            .await?;
        if claimed.rows_affected() == 0 {
            continue;
        }
        let due = Due { id, owner: row.get(1), bot: row.get(2), chat: row.get(3), note: row.get(4), due_at: row.get(9), created_at: row.get(5), asked: row.get(8), watch: None, seen: None };
        let before: Option<String> = row.get(7);
        let app = app.clone();
        tokio::spawn(async move {
            let look = crate::followup_watch::look(&app, &due.owner, &due.bot, &due.chat, &watch, before).await;
            let id = due.id.clone();
            if let Err(e) = looked(&app, due, &watch, look).await {
                tracing::error!(followup = id, "cannot keep what a follow-up's look found: {e:#}");
            }
        });
    }
    Ok(())
}

/// Keeps what a look found, and wakes the bot once when it saw what it waited for.
async fn looked(app: &App, due: Due, watch: &FollowUpWatch, look: crate::followup_watch::Look) -> anyhow::Result<()> {
    use crate::followup_watch::Look;
    let now = now_ms();
    let id = due.id.clone();
    match look {
        Look::Seen(found) => {
            let prompt = crate::followup_watch::seen_prompt(&due.note, watch, &local(due.created_at), &found);
            sqlx::query("UPDATE followups SET checked_at = ?, trouble = NULL, seen = ? WHERE id = ?").bind(now).bind(&found).bind(&id).execute(&mut *app.hub.writer().await).await?;
            // It was seen now, whenever it would have given up.
            wake(app, now, &[Due { due_at: now, watch: Some(watch.clone()), ..due }], prompt).await?;
            // Woken in a chat: the beat need not look for it again.
            app.routines_changed.notify_one();
        }
        Look::NotYet(keep) => {
            let mut w = app.hub.writer().await;
            sqlx::query("UPDATE followups SET checked_at = ?, trouble = NULL WHERE id = ?").bind(now).bind(&id).execute(&mut *w).await?;
            if let Some(hash) = keep {
                sqlx::query("UPDATE followups SET watch_hash = ? WHERE id = ?").bind(hash).bind(&id).execute(&mut *w).await?;
            }
        }
        Look::Unread(why) => {
            let why: String = why.chars().take(500).collect();
            sqlx::query("UPDATE followups SET checked_at = ?, trouble = ? WHERE id = ?").bind(now).bind(why).bind(&id).execute(&mut *app.hub.writer().await).await?;
        }
    }
    Ok(())
}

/// What a bot is told when the time of `due` came.
fn due_prompt(due: &[Due]) -> String {
    let line = |d: &Due| d.note.replace('\n', " ");
    let (head, what) = match due {
        [one] => (
            format!("A follow-up you set for yourself has come due. You wrote it on {} and meant to come back to it now.", local(one.created_at)),
            format!("Follow-up: {}", line(one)),
        ),
        many => (
            "Follow-ups you set for yourself have come due, all in this chat.".to_owned(),
            many.iter().map(|d| format!("Follow-up, written on {}: {}", local(d.created_at), line(d))).collect::<Vec<_>>().join("\n"),
        ),
    };
    format!(
        "{head}\n\n{what}\n\n\
         Check where it stands, then tell the person briefly what it is and what they need to know or do. If it is \
         moot (done, called off), say that in a line. Change or send nothing without asking the person. Nobody is \
         waiting in this chat, so ask no questions with a card; put any question in your reply."
    )
}

/// Wakes the bot of `due` once for all of them, all of one chat; one the person did not ask for only when there is room
/// for what starts by itself, and else it waits.
async fn wake(app: &App, now: i64, due: &[Due], prompt: String) -> anyhow::Result<()> {
    let Some(first) = due.first() else { return Ok(()) };
    let drop_all = async || {
        for d in due {
            close(app, &d.id, "dropped").await?;
        }
        anyhow::Ok(())
    };
    let Some((_, bot)) = app.hub.bot(&first.bot).await? else { return drop_all().await };
    // A bot put away or no longer the person's will not be woken; a paused one keeps the follow-up for when it
    // is resumed (a week late it is dropped as stale).
    if bot.archived == Some(true) || app.hub.use_of(&first.owner, &first.bot).is_none() || due.iter().all(|d| now - d.due_at > STALE_MS) {
        return drop_all().await;
    }
    if bot.paused == Some(true) {
        return Ok(());
    }
    let Some(chat) = app.hub.chat(&first.chat).await? else { return drop_all().await };
    let _one = if first.asked {
        None
    } else {
        let one = crate::proactivity::one_at_a_time().await;
        match room(app, now, first).await? {
            Room::Yes => Some(one),
            // Asked for by nobody and switched off a moment ago: the next beat leaves it out.
            Room::Off => return Ok(()),
            Room::Later(at, _) => return hold(app, now, due, at).await,
        }
    };
    let mut claimed = Vec::new();
    for d in due {
        // Claimed in one write: two looks at once wake the bot once.
        let one = sqlx::query("UPDATE followups SET status = 'fired', closed_at = ?, held = NULL WHERE id = ? AND status = 'open'")
            .bind(now)
            .bind(&d.id)
            .execute(&mut *app.hub.writer().await)
            .await?;
        if one.rows_affected() > 0 {
            claimed.push(d);
        }
    }
    let Some(first) = claimed.first() else { return Ok(()) };
    if !first.asked {
        let (kind, what) = about(app, &claimed).await?;
        crate::proactivity::starts(app, &chat, kind, &what, &prompt).await?;
    }
    app.runners.send(&chat, crate::runner::Command::Wake { prompt, marks: Default::default() }).await;
    Ok(())
}

/// Whether one the person did not ask for may come now: a mail or a page seen in the night waits for the morning, as
/// does a bot's own idea; a reminder has its time already.
async fn room(app: &App, now: i64, due: &Due) -> anyhow::Result<Room> {
    let timed: bool = due.watch.is_none() && sqlx::query_scalar(&format!("SELECT ? IN ({REMINDERS})")).bind(&due.id).fetch_one(&app.hub.read).await?;
    let hours = crate::person_hours::of(app, &due.owner).await?;
    if !timed && !hours.awake(now) {
        return Ok(Room::Later(hours.next_morning(now), ""));
    }
    crate::proactivity::room(app, &due.owner, now).await
}

/// What the person sees of the follow-ups that wake a bot: the loose end or the promise they remind of, else the note.
async fn about(app: &App, due: &[&Due]) -> anyhow::Result<(ProactiveKind, String)> {
    let (mut kind, mut said) = (ProactiveKind::FollowUp, Vec::new());
    for d in due {
        let what: Option<String> = sqlx::query_scalar(
            "SELECT title FROM loose_ends WHERE reminder = ?1 OR watch = ?1 UNION ALL SELECT what FROM promises WHERE reminder = ?1 LIMIT 1",
        )
        .bind(&d.id)
        .fetch_optional(&app.hub.read)
        .await?;
        if what.is_some() {
            kind = ProactiveKind::Reminder;
        }
        said.push(what.unwrap_or_else(|| d.note.clone()));
    }
    Ok((kind, said.join(" · ")))
}

/// Has `due` wait till `at`: its time moves there, and one seen before its time is looked at no more, as it is to tell
/// what was seen. Two beats may hold the same one, and the second finds its time moved already.
async fn hold(app: &App, now: i64, due: &[Due], at: i64) -> anyhow::Result<()> {
    for d in due {
        sqlx::query(
            "UPDATE followups SET held = COALESCE(held, CASE WHEN seen IS NULL THEN 'due' ELSE 'check' END),
                    due_at = CASE WHEN due_at <= ?1 OR seen IS NOT NULL THEN ?2 ELSE due_at END,
                    next_check_at = CASE WHEN seen IS NULL THEN MAX(next_check_at, ?2) END
              WHERE id = ?3 AND status = 'open'",
        )
        .bind(now)
        .bind(at)
        .bind(&d.id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    }
    Ok(())
}

/// Brings the person's held follow-ups back to now: what held them may be gone. One still held waits again.
pub(crate) async fn let_go(app: &App, owner: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE followups SET due_at = ?1, next_check_at = MIN(next_check_at, ?1), held = NULL
          WHERE owner = ?2 AND status = 'open' AND held IS NOT NULL",
    )
    .bind(now_ms())
    .bind(owner)
    .execute(&mut *app.hub.writer().await)
    .await?;
    app.routines_changed.notify_one();
    Ok(())
}

/// Drops the reminders nobody ordered whose time passed while the person let nothing start by itself.
pub(crate) async fn drop_missed_reminders(app: &App, owner: &str) -> anyhow::Result<()> {
    let now = now_ms();
    sqlx::query(&format!("UPDATE followups SET status = 'dropped', closed_at = ?1 WHERE owner = ?2 AND status = 'open' AND asked = 0 AND due_at < ?1 AND id IN ({REMINDERS})"))
        .bind(now)
        .bind(owner)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

async fn close(app: &App, id: &str, status: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE followups SET status = ?, closed_at = ? WHERE id = ? AND status = 'open'")
        .bind(status)
        .bind(now_ms())
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

fn local(ms: i64) -> String {
    Timestamp::from_millisecond(ms).map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}

/// The time a bot gave for a follow-up, as Unix ms. An ISO time with an offset (`2026-12-10T09:00:00+03:00`, `…Z`)
/// is taken as it is; one without (`2026-12-10T09:00`, `2026-12-10 09:00`, or a day alone for 09:00) is read in `tz`.
/// Relative times are `in 3 days`, `in 2 hours`, `in 30 minutes`, `in 1 week`, and `tomorrow` (09:00) with an
/// optional `at 14:30`. The reason it cannot be read is for the bot to act on.
pub fn parse_when(text: &str, now: i64, tz: &TimeZone) -> Result<i64, String> {
    let t = text.trim();
    let lower = t.to_lowercase();
    if lower.is_empty() {
        return Err("when is empty".into());
    }
    if let Some(at) = relative(&lower, now, tz) {
        return at;
    }
    if let Ok(at) = t.parse::<Timestamp>() {
        return Ok(at.as_millisecond());
    }
    // A day alone is a morning, which a date-time parse would make midnight. A date parse also takes a date and time,
    // dropping the time, so only text with no clock in it is read as a day alone.
    let day = (!t.contains(':')).then(|| t.parse::<Date>().ok()).flatten();
    let civil: Option<DateTime> = day.map(|d| d.at(MORNING, 0, 0, 0)).or_else(|| t.parse::<DateTime>().ok());
    match civil {
        Some(dt) => at_local(dt, tz).map_err(|e| format!("{t} does not exist in that time zone: {e}")),
        None => Err(format!(
            "I cannot read the time \"{t}\". Use an ISO time like 2026-12-10T09:00:00+03:00 or 2026-12-10 09:00, or a relative one like \"in 3 days\", \"in 2 hours\", \"tomorrow at 09:00\"."
        )),
    }
}

/// A local date and time as Unix ms; a time inside a gap of the clock is moved on.
fn at_local(dt: DateTime, tz: &TimeZone) -> Result<i64, String> {
    tz.to_ambiguous_timestamp(dt).compatible().map(|t| t.as_millisecond()).map_err(|e| e.to_string())
}

fn relative(lower: &str, now: i64, tz: &TimeZone) -> Option<Result<i64, String>> {
    if let Some(rest) = lower.strip_prefix("tomorrow") {
        let time = match rest.trim().strip_prefix("at").map(str::trim) {
            Some(clock) => match clock.parse::<Time>() {
                Ok(t) => t,
                Err(_) => return Some(Err(format!("I cannot read the time of day \"{clock}\"; write it as 14:30."))),
            },
            None if rest.trim().is_empty() => Time::constant(MORNING, 0, 0, 0),
            None => return None,
        };
        let day = Timestamp::from_millisecond(now).ok()?.to_zoned_datetime(tz.clone()).datetime().date().tomorrow().ok()?;
        return Some(at_local(day.at(time.hour(), time.minute(), 0, 0), tz));
    }
    let rest = lower.strip_prefix("in ").unwrap_or(lower).trim();
    let (number, unit) = rest.split_once(char::is_whitespace)?;
    let n: i64 = number.parse().ok()?;
    let unit = unit.trim();
    let step = match unit {
        "minute" | "minutes" | "min" | "mins" => MINUTE,
        "hour" | "hours" | "hr" | "hrs" => 60 * MINUTE,
        "day" | "days" => 24 * 60 * MINUTE,
        "week" | "weeks" => 7 * 24 * 60 * MINUTE,
        _ => return None,
    };
    if n <= 0 {
        return Some(Err("a relative time counts ahead: give a number above zero".into()));
    }
    Some(n.checked_mul(step).map(|d| now + d).ok_or_else(|| "that is too far ahead".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn istanbul() -> TimeZone {
        TimeZone::get("Europe/Istanbul").unwrap()
    }

    /// 2026-12-05 12:00 UTC.
    const NOW: i64 = 1_796_472_000_000;

    #[test]
    fn relative_times_count_from_now() {
        let utc = TimeZone::UTC;
        assert_eq!(parse_when("in 3 days", NOW, &utc), Ok(NOW + 3 * 86_400_000));
        assert_eq!(parse_when("In 2 hours", NOW, &utc), Ok(NOW + 2 * 3_600_000));
        assert_eq!(parse_when("30 minutes", NOW, &utc), Ok(NOW + 30 * 60_000));
        assert_eq!(parse_when("in 1 week", NOW, &utc), Ok(NOW + 7 * 86_400_000));
        assert!(parse_when("in 0 days", NOW, &utc).is_err());
        assert!(parse_when("in a while", NOW, &utc).is_err());
    }

    #[test]
    fn tomorrow_is_read_in_the_zone() {
        // 15:00 in Istanbul on 2026-12-05; tomorrow 09:00 there is 06:00 UTC on the 6th.
        let at = parse_when("tomorrow", NOW, &istanbul()).unwrap();
        assert_eq!(at, 1_796_472_000_000 - 12 * 3_600_000 + 24 * 3_600_000 + 6 * 3_600_000);
        let at = parse_when("tomorrow at 14:30", NOW, &istanbul()).unwrap();
        assert_eq!(at % 86_400_000, 11 * 3_600_000 + 30 * 60_000);
    }

    #[test]
    fn iso_times_with_an_offset_are_taken_as_they_are() {
        let tz = istanbul();
        assert_eq!(parse_when("2026-12-10T09:00:00+03:00", NOW, &tz), parse_when("2026-12-10T06:00:00Z", NOW, &tz));
        assert_eq!(parse_when("2026-12-10T06:00:00Z", NOW, &tz).unwrap() % 86_400_000, 6 * 3_600_000);
    }

    #[test]
    fn iso_times_without_an_offset_are_read_in_the_zone() {
        let tz = istanbul();
        let at = parse_when("2026-12-10 09:00", NOW, &tz).unwrap();
        assert_eq!(at % 86_400_000, 6 * 3_600_000);
        assert_eq!(parse_when("2026-12-10T09:00", NOW, &tz), Ok(at));
        assert_eq!(parse_when("2026-12-10", NOW, &tz), Ok(at));
        assert_eq!(parse_when("2026-12-10 14:30", NOW, &tz), Ok(at + 5 * 3_600_000 + 30 * 60_000), "the time of a date and time is kept");
        assert_eq!(parse_when("2026-12-10T14:30", NOW, &tz), Ok(at + 5 * 3_600_000 + 30 * 60_000));
        assert!(parse_when("next tuesday-ish", NOW, &tz).is_err());
        assert!(parse_when("", NOW, &tz).is_err());
    }
}
