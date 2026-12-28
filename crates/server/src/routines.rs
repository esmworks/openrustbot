//! Routines: a prompt a bot runs on a schedule, and the steps that follow it. Each routine has a chat of its own; a
//! run writes in the person's main chat with the bot or in that one (`run_place`), chosen as it starts. The
//! scheduler wakes when a routine is due (or changed), starts the run as a turn of its chat and records how each
//! step ended.
//!
//! A run walks its own copy of the steps: a bot step is a turn of the run's chat (or a question to another of the
//! person's bots, whose answer is copied into the chat), a notify step writes its words there without a bot.
//! Each step reads what the last bot step before it gave. A bot that answers only [`QUIET`] has nothing to report:
//! the run ends there, quietly, and the prompts of its steps and its bot's answers leave the chat.
//!
//! A slot is run once (`UNIQUE(routine, slot)`). A slot that comes while the previous run still goes is skipped,
//! not queued. After the server was off, a slot missed by less than [`LATE_GRACE`] still runs; an older one runs once
//! or is recorded as skipped, as the routine's `missed` says, and the schedule goes on from now.
//!
//! A run may also start by hand (with values of its own for the routine's `{{name}}` inputs), from the routine's
//! outside address (with the words of the call, given to the bot as data) and as the server starts. A routine that
//! watches a page runs at its time only when the page changed since the last look, and is given what it reads now.
//! A routine may also start from a new mail, a table row the person writes, a Slack message or a calendar event
//! (`routine_triggers`), each item once, with the item as the words the run is given.
//!
//! A step may hold a condition a model judges (`routine_ask`), an agent step on the routine's own bot may run on a
//! model of its own (`routine_model`), and a command step runs a shell command in the bot's own computer
//! (`routine_command`).
//!
//! Some steps need no bot: a fetch step reads an address, an extract step takes named values out of the JSON before
//! it for the steps after it. A wait step and an approval step hold the run as `waiting` in the database, with when
//! the wait ends: the scheduler goes on with it then (or stops an approval nobody answered), a person's answer goes
//! on with it sooner, and a server that restarts keeps it waiting. While a run waits no other run of the routine
//! starts.

use crate::App;
use i18n::{Key, Text};
use crate::hub::write_event;
use crate::notes::Error;
use crate::schedule;
use crate::{new_id, now_ms};
use protocol::{EditRoutine, NewRoutine, Routine, RoutineInput, RoutineSettings, RoutineVersion, Schedule, ServerMsg};
use sqlx::Row;
use crate::routine_waits::end_held;

/// How late a run may start after its time, when the server was off or busy.
pub const LATE_GRACE: i64 = 15 * 60_000;
/// Routines one bot may have: more is a list no one reads, and each wakes the scheduler.
pub const PER_BOT_MAX: i64 = 50;
pub(crate) const PROMPT_MAX: usize = 20_000;
pub const STEPS_MAX: usize = 10;
/// A notify step's words, and what a step keeps of what it gave.
pub(crate) const TEXT_MAX: usize = 20_000;
/// What a bot answers when a run has nothing worth reporting.
pub use protocol::quiet::QUIET;
/// Runs in a row that failed, after which a routine that is off is named as turned off by its failures. Routines no
/// longer turn themselves off (`routine_backoff` spaces their times out instead); one an earlier version turned off
/// still reads so.
pub const STOP_AFTER_FAILURES: i64 = 10;

/// Why a run the server's restart cut off failed. Such a run says nothing of the routine, so it is not counted
/// among its failures in a row.
pub(crate) const SERVER_STOPPED: &str = "The server stopped during the run.";
/// What one of a routine's inputs may hold.
pub(crate) const INPUT_VALUE_MAX: usize = 500;
/// What a run is given of the last report it builds on.
pub(crate) const CARRIED_MAX: usize = 4000;
/// Versions kept of a routine.
const VERSIONS_KEPT: i64 = 50;
/// Words that come with a run from outside, at most.
pub const GIVEN_MAX: usize = 50_000;

/// What a call from outside or a trigger's item gives a run: its first [`GIVEN_MAX`] characters, and when it was
/// longer, a line that says so, so the bot does not take the start for the whole.
pub(crate) fn given_cut(text: &str) -> String {
    let kept: String = text.chars().take(GIVEN_MAX).collect();
    let left = text.chars().count().saturating_sub(GIVEN_MAX);
    if left == 0 {
        return kept;
    }
    format!("{kept}\n\n(This is only the start: {left} more characters were cut.)")
}
pub(crate) const QUESTION_MAX: usize = 2000;

pub(crate) const COLUMNS: &str = "id, bot, chat, name, prompt, schedule, timezone, enabled, next_run_at, last_run_at, owner, steps, settings, webhook, layout, notes, \
    EXISTS(SELECT 1 FROM people WHERE work_finder = routines.id), \
    (SELECT MAX(CASE status WHEN 'done' THEN started_at ELSE ended_at END) FROM routine_runs WHERE routine = routines.id \
        AND (status = 'done' OR (status = 'skipped' AND reason = 'Nothing new came since the last look.')) \
        AND routine IN (SELECT work_finder FROM people))";
/// Routines of people removed from the server wait; their runs come again if the person does.
pub(crate) const RUNNABLE: &str = "owner NOT IN (SELECT id FROM people WHERE removed_at IS NOT NULL)";

pub(crate) fn from_row(r: &sqlx::sqlite::SqliteRow) -> anyhow::Result<(String, Routine)> {
    let routine = Routine {
        id: r.get(0),
        bot: r.get(1),
        chat: r.get(2),
        name: r.get(3),
        prompt: r.get(4),
        // A schedule this version cannot read stays listed, and never runs.
        schedule: serde_json::from_str(r.get::<&str, _>(5)).unwrap_or(Schedule::Unknown),
        timezone: r.get(6),
        enabled: r.get::<i64, _>(7) != 0,
        next_run_at: r.get(8),
        last_run_at: r.get(9),
        // A step this version cannot read keeps its kind as unknown; steps that do not parse at all are dropped.
        steps: serde_json::from_str(r.get::<&str, _>(11)).unwrap_or_default(),
        settings: serde_json::from_str(r.get::<&str, _>(12)).unwrap_or_default(),
        webhook: r.get(13),
        layout: serde_json::from_str(r.get::<&str, _>(14)).unwrap_or_default(),
        notes: serde_json::from_str(r.get::<&str, _>(15)).unwrap_or_default(),
        follows_work: r.get(16),
        looked_at: r.get(17),
    };
    Ok((r.get(10), routine))
}

/// A person's routines, oldest first.
pub async fn list(app: &App, owner: &str) -> anyhow::Result<Vec<Routine>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM routines WHERE owner = ? ORDER BY created_at"))
        .bind(owner)
        .fetch_all(&app.hub.read)
        .await?;
    rows.iter().map(|r| from_row(r).map(|(_, routine)| routine)).collect()
}

/// A routine and its owner.
pub async fn get(app: &App, id: &str) -> anyhow::Result<Option<(String, Routine)>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM routines WHERE id = ?")).bind(id).fetch_optional(&app.hub.read).await?;
    row.as_ref().map(from_row).transpose()
}

/// When `routine` runs next after the run due at `slot`, as its schedule says; for a run that has just started, whose
/// next time is set only once it has.
pub(crate) fn next_after(routine: &Routine, slot: i64) -> Option<i64> {
    plan(&routine.schedule, &routine.timezone, Some(slot), routine.settings.ends_on.as_deref()).ok().flatten()
}

/// The next run of a schedule after now, or why it cannot be saved.
fn plan(s: &Schedule, timezone: &str, last: Option<i64>, ends_on: Option<&str>) -> Result<Option<i64>, Error> {
    schedule::check(s).map_err(Error::Refused)?;
    let tz = schedule::time_zone(timezone).map_err(Error::Refused)?;
    let next = next_within(s, &tz, now_ms(), last, ends_on);
    // A one-time run set for a time gone by, or for after the routine's last day, would never run: it is refused, not
    // kept silently.
    if let Schedule::Once { at } = s
        && next.is_none()
        && let Some(due) = schedule::once_ms(s, &tz).filter(|due| last.is_none_or(|l| l < *due))
    {
        if due <= now_ms() {
            return Err(Error::Refused(Text::with(Key::OncePassed, [("at", at.clone())])));
        }
        if let Some(day) = ends_on {
            return Err(Error::Refused(Text::with(Key::OnceAfterEnd, [("at", at.clone()), ("day", day.to_owned())])));
        }
    }
    Ok(next)
}

/// The next run after `after`, none once it would fall after the routine's last day.
pub(crate) fn next_within(s: &Schedule, tz: &jiff::tz::TimeZone, after: i64, last: Option<i64>, ends_on: Option<&str>) -> Option<i64> {
    let next = schedule::next_run(s, tz, after, last)?;
    match ends_on.and_then(|d| d.parse::<jiff::civil::Date>().ok()) {
        None => Some(next),
        Some(end) => {
            let day = jiff::Timestamp::from_millisecond(next).ok()?.to_zoned_datetime(tz.clone()).date();
            (day <= end).then_some(next)
        }
    }
}

/// Whether the routine's last day is what keeps it from running again: its schedule would go on without it.
pub(crate) fn ended(routine: &Routine) -> bool {
    let Some(end) = routine.settings.ends_on.as_deref() else { return false };
    let Ok(tz) = schedule::time_zone(&routine.timezone) else { return false };
    let now = now_ms();
    next_within(&routine.schedule, &tz, now, routine.last_run_at, Some(end)).is_none() && schedule::next_run(&routine.schedule, &tz, now, routine.last_run_at).is_some()
}

/// How many more times of `routine` came after `slot` and before `now`, counted up to a thousand.
pub(crate) fn missed_since(routine: &Routine, slot: i64, now: i64) -> u32 {
    let Ok(tz) = schedule::time_zone(&routine.timezone) else { return 0 };
    let mut count = 0;
    let mut at = slot;
    while count < 1000 {
        match next_within(&routine.schedule, &tz, at, Some(at), routine.settings.ends_on.as_deref()) {
            Some(next) if next < now - LATE_GRACE => {
                count += 1;
                at = next;
            }
            _ => break,
        }
    }
    count
}

/// What a run is told of the times skipped since the routine last ran: how many, and the last one's reason.
pub(crate) async fn skipped_since_last(app: &App, routine: &str, this_run: &str) -> anyhow::Result<Option<String>> {
    let row: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT COALESCE(SUM(repeats), 0), (SELECT reason FROM routine_runs WHERE routine = ?1 AND status = 'skipped' ORDER BY slot DESC LIMIT 1)
         FROM routine_runs WHERE routine = ?1 AND status = 'skipped'
         AND slot > COALESCE((SELECT MAX(slot) FROM routine_runs WHERE routine = ?1 AND status != 'skipped' AND id != ?2), 0)",
    )
    .bind(routine)
    .bind(this_run)
    .fetch_optional(&app.hub.read)
    .await?;
    Ok(match row {
        Some((count, reason)) if count > 0 => {
            let reason = reason.unwrap_or_default();
            Some(format!("Since it last ran, it skipped {count} of its times; the last one because: {reason} Cover what those runs would have, if it matters."))
        }
        _ => None,
    })
}

/// Puts each `{{name}}` in `text` with its value; a name with no value stays as written.
pub fn fill(text: &str, inputs: &[RoutineInput]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        match after.find("}}") {
            Some(close) => {
                let name = after[..close].trim();
                match inputs.iter().find(|i| i.name == name) {
                    Some(i) => out.push_str(&i.value),
                    None => out.push_str(&rest[open..open + 2 + close + 2]),
                }
                rest = &after[close + 2..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The routine's inputs with the values a run was given in place of theirs; a name the routine does not have is
/// left out, so a caller cannot put words where the routine has none.
pub(crate) fn inputs_for(routine: &Routine, given: &[RoutineInput]) -> Vec<RoutineInput> {
    routine
        .settings
        .inputs
        .iter()
        .map(|i| match given.iter().find(|g| g.name == i.name) {
            Some(g) => RoutineInput { name: i.name.clone(), value: g.value.chars().take(INPUT_VALUE_MAX).collect() },
            None => i.clone(),
        })
        .collect()
}

/// Keeps what a routine does now as a version, when its prompt, steps or model differ from the last one kept.
pub(crate) async fn keep_version(tx: &mut sqlx::SqliteConnection, routine: &Routine) -> anyhow::Result<()> {
    let steps = serde_json::to_string(&routine.steps)?;
    let checks = serde_json::to_string(&routine.settings.checks)?;
    let last: Option<(String, String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT prompt, steps, model, checks FROM routine_versions WHERE routine = ? ORDER BY at DESC, rowid DESC LIMIT 1")
            .bind(&routine.id)
            .fetch_optional(&mut *tx)
            .await?;
    // A version from before versions held checks counts as holding the routine's present ones, so an upgrade alone
    // keeps no new version.
    if last.is_some_and(|(p, s, m, c)| p == routine.prompt && s == steps && m == routine.settings.model && c.is_none_or(|c| c == checks)) {
        return Ok(());
    }
    sqlx::query("INSERT INTO routine_versions (id, routine, at, prompt, steps, model, checks) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(new_id())
        .bind(&routine.id)
        .bind(now_ms())
        .bind(&routine.prompt)
        .bind(&steps)
        .bind(&routine.settings.model)
        .bind(&checks)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM routine_versions WHERE routine = ? AND id NOT IN
         (SELECT id FROM routine_versions WHERE routine = ? ORDER BY at DESC, rowid DESC LIMIT ?)",
    )
    .bind(&routine.id)
    .bind(&routine.id)
    .bind(VERSIONS_KEPT)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// A routine's kept versions, newest first.
pub async fn versions(app: &App, routine: &str) -> anyhow::Result<Vec<RoutineVersion>> {
    // id, at, prompt, steps, model, checks
    type Row = (String, i64, String, String, Option<String>, Option<String>);
    let rows: Vec<Row> =
        sqlx::query_as("SELECT id, at, prompt, steps, model, checks FROM routine_versions WHERE routine = ? ORDER BY at DESC, rowid DESC")
            .bind(routine)
            .fetch_all(&app.hub.read)
            .await?;
    let versions = rows
        .into_iter()
        .map(|(id, at, prompt, steps, model, checks)| RoutineVersion {
            id,
            at,
            prompt,
            steps: serde_json::from_str(&steps).unwrap_or_default(),
            model,
            checks: checks.and_then(|c| serde_json::from_str(&c).ok()),
            stats: None,
        })
        .collect();
    crate::routine_health::with_stats(app, routine, versions).await
}

/// Saves a routine for one of the owner's bots, with a chat of its own for its runs.
pub async fn create(app: &App, owner: &str, bot: &protocol::Bot, new: &NewRoutine) -> Result<Routine, Error> {
    // A routine runs unattended in its owner's name, so only on the person's own bot.
    if bot.owner.as_deref() != Some(owner) {
        return Err(Error::Refused(Key::RoutineOwnerOnly.into()));
    }
    let name = checked_name(&new.name)?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routines WHERE bot = ?").bind(&bot.id).fetch_one(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if count >= PER_BOT_MAX {
        return Err(Error::Refused(Text::with(Key::RoutinesPerBot, [("max", PER_BOT_MAX.to_string())])));
    }
    let prompt = checked_prompt(&new.prompt)?;
    let steps = checked_steps(app, owner, &bot.id, new.steps.as_deref().unwrap_or_default()).await?;
    let settings = checked_settings(&new.settings.clone().unwrap_or_default())?;
    checked_timed(&new.schedule, &settings)?;
    checked_look(bot, &settings, &steps)?;
    checked_reach(app, owner, &bot.id, &settings, None).await?;
    let layout = checked_layout(new.layout.clone().unwrap_or_default())?;
    let notes = checked_notes(new.notes.clone().unwrap_or_default())?;
    let enabled = new.enabled.unwrap_or(true);
    let next = plan(&new.schedule, &new.timezone, None, settings.ends_on.as_deref())?;
    let id = new_id();
    let chat = protocol::Chat { id: new_id(), title: name.clone(), bot: bot.id.clone(), routine: Some(id.clone()), ..Default::default() };
    let chat = app.hub.add_chat(owner, chat).await?;
    let routine = Routine {
        id,
        bot: bot.id.clone(),
        chat: chat.id,
        name,
        prompt,
        schedule: new.schedule.clone(),
        timezone: new.timezone.clone(),
        enabled,
        next_run_at: if enabled { next } else { None },
        last_run_at: None,
        steps,
        settings,
        webhook: None,
        layout,
        notes,
        follows_work: false,
        looked_at: None,
    };
    let now = now_ms();
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query(
        "INSERT INTO routines (id, owner, bot, chat, name, prompt, schedule, timezone, enabled, next_run_at, created_at, updated_at, steps, settings, layout, notes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&routine.id)
    .bind(owner)
    .bind(&routine.bot)
    .bind(&routine.chat)
    .bind(&routine.name)
    .bind(&routine.prompt)
    .bind(serde_json::to_string(&routine.schedule).map_err(anyhow::Error::from)?)
    .bind(&routine.timezone)
    .bind(enabled)
    .bind(routine.next_run_at)
    .bind(now)
    .bind(now)
    .bind(serde_json::to_string(&routine.steps).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.settings).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.layout).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.notes).map_err(anyhow::Error::from)?)
    .execute(&mut *tx)
    .await?;
    keep_version(&mut tx, &routine).await?;
    let event = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine.clone()) }).await?;
    tx.commit().await?;
    drop(conn);
    app.hub.publish(event);
    app.routines_changed.notify_one();
    crate::routine_triggers::saved(app, &routine, None).await;
    Ok(routine)
}

/// Refuses settings that reach what the owner or the bot may not use: a table, a tool, a check's place, the bot's
/// mail address, its Telegram bot, a WhatsApp link. For a change, `before` is what the routine had: a table checked
/// when it was chosen may be gone later, so only a new choice is checked again; a tool or a link may have been taken
/// since, so they are checked on every change, and one the person unlinked does not stay watched.
pub(crate) async fn checked_reach(app: &App, owner: &str, bot: &str, settings: &RoutineSettings, before: Option<&RoutineSettings>) -> Result<(), Error> {
    let chosen = |now: &Option<protocol::TableTrigger>, was: Option<&Option<protocol::TableTrigger>>| now.clone().filter(|t| was.is_none_or(|w| w.as_ref() != Some(t)));
    for t in [chosen(&settings.table, before.map(|b| &b.table)), chosen(&settings.check_table, before.map(|b| &b.check_table))].into_iter().flatten() {
        crate::routine_triggers::check_table(app, owner, &t).await?;
    }
    if let Some(w) = &settings.watch_tool {
        crate::routine_checks::check_tool(app, owner, bot, w).await?;
    }
    crate::routine_conditions::check_owned(app, owner, bot, &settings.checks).await?;
    crate::routine_mail::check_own(app, bot, settings.email.as_ref()).await?;
    if settings.telegram.is_some() {
        crate::telegram::check_watching(app, owner, bot).await?;
    }
    if let Some(t) = &settings.whatsapp {
        crate::routine_whatsapp::check(app, owner, t).await?;
    }
    Ok(())
}

/// Refuses a schedule that cannot be planned in `timezone` up to `ends_on`, as saving would.
pub(crate) fn checked_plan(s: &Schedule, timezone: &str, ends_on: Option<&str>) -> Result<(), Error> {
    plan(s, timezone, None, ends_on).map(|_| ())
}

/// Changes what is given; a new schedule, time zone or turning it on plans the next run again.
pub async fn edit(app: &App, owner: &str, mut routine: Routine, change: &EditRoutine) -> Result<Routine, Error> {
    if let Some(name) = &change.name {
        routine.name = checked_name(name)?;
    }
    let was_on = routine.enabled;
    if let Some(prompt) = &change.prompt {
        routine.prompt = checked_prompt(prompt)?;
    }
    if let Some(steps) = &change.steps {
        routine.steps = checked_steps(app, owner, &routine.bot, steps).await?;
    }
    let old_model = routine.settings.model.clone();
    let old_look = routine.settings.report_only;
    let old_watch = (routine.settings.watch_url.clone(), routine.settings.watch_tool.clone());
    let old_checks = routine.settings.checks.clone();
    let watched_mailbox = crate::routine_mail::Mailbox::of(&routine);
    let mut replan = change.schedule.is_some() || change.timezone.is_some() || change.enabled == Some(true) && !routine.enabled;
    if let Some(settings) = &change.settings {
        let settings = checked_settings(settings)?;
        replan |= settings.ends_on != routine.settings.ends_on;
        checked_reach(app, owner, &routine.bot, &settings, Some(&routine.settings)).await?;
        routine.settings = settings;
    }
    if let Some(s) = &change.schedule {
        routine.schedule = s.clone();
    }
    // Only a change to its times or settings is held to this, so a routine saved before can still be paused.
    if change.schedule.is_some() || change.settings.is_some() {
        checked_timed(&routine.schedule, &routine.settings)?;
    }
    if let Some(tz) = &change.timezone {
        routine.timezone = tz.clone();
    }
    if let Some(enabled) = change.enabled {
        routine.enabled = enabled;
    }
    if let Some(layout) = &change.layout {
        routine.layout = checked_layout(layout.clone())?;
    }
    if let Some(notes) = &change.notes {
        routine.notes = checked_notes(notes.clone())?;
    }
    if change.settings.is_some() || change.steps.is_some() {
        let Some((_, bot)) = app.hub.bot(&routine.bot).await? else { return Err(Error::Other(anyhow::anyhow!("the routine's bot is gone"))) };
        checked_look(&bot, &routine.settings, &routine.steps)?;
    }
    if !routine.enabled {
        routine.next_run_at = None;
    } else if replan || routine.next_run_at.is_none() {
        routine.next_run_at = plan(&routine.schedule, &routine.timezone, routine.last_run_at, routine.settings.ends_on.as_deref())?;
    }
    // Switched on with its last day gone, it would never run: said, rather than kept on silently.
    if routine.enabled && !was_on && routine.next_run_at.is_none() && ended(&routine) {
        return Err(Error::Refused(Key::RoutineEnded.into()));
    }
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query(
        "UPDATE routines SET name = ?, prompt = ?, schedule = ?, timezone = ?, enabled = ?, next_run_at = ?, updated_at = ?,
         steps = ?, settings = ?, layout = ?, notes = ? WHERE id = ?",
    )
    .bind(&routine.name)
    .bind(&routine.prompt)
    .bind(serde_json::to_string(&routine.schedule).map_err(anyhow::Error::from)?)
    .bind(&routine.timezone)
    .bind(routine.enabled)
    .bind(routine.next_run_at)
    .bind(now_ms())
    .bind(serde_json::to_string(&routine.steps).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.settings).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.layout).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&routine.notes).map_err(anyhow::Error::from)?)
    .bind(&routine.id)
    .execute(&mut *tx)
    .await?;
    keep_version(&mut tx, &routine).await?;
    if (routine.settings.watch_url.clone(), routine.settings.watch_tool.clone()) != old_watch {
        // Another page or tool: what the old one read says nothing of it.
        sqlx::query("UPDATE routines SET watch_hash = NULL, watch_text = NULL WHERE id = ?").bind(&routine.id).execute(&mut *tx).await?;
    }
    crate::routine_conditions::forget_changed(&mut tx, &routine.id, &old_checks, &routine.settings.checks).await?;
    let event = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine.clone()) }).await?;
    tx.commit().await?;
    drop(conn);
    app.hub.publish(event);
    app.routines_changed.notify_one();
    crate::routine_triggers::saved(app, &routine, watched_mailbox).await;
    if routine.enabled && !was_on {
        crate::routine_pause::switched_on(app, &routine.id).await;
    }
    if was_on && !routine.enabled {
        // Boxed: ending a held run can switch a failing routine off, which comes back here.
        Box::pin(end_held(app, &routine.id, "The routine was switched off.")).await;
    }
    // Its chat's agent is started again once no turn runs: on the new model, or held to looking only (or let go).
    if (routine.settings.model != old_model || routine.settings.report_only != old_look)
        && let Ok(Some(chat)) = app.hub.chat(&routine.chat).await
    {
        app.runners.reload(&chat).await;
    }
    Ok(routine)
}

/// Gives the routine an address that starts a run from outside, a new one each time (the old one stops working).
pub async fn set_webhook(app: &App, owner: &str, mut routine: Routine) -> anyhow::Result<Routine> {
    routine.webhook = Some(crate::oauth::random_token());
    save_webhook(app, owner, &routine).await?;
    Ok(routine)
}

pub async fn clear_webhook(app: &App, owner: &str, mut routine: Routine) -> anyhow::Result<Routine> {
    routine.webhook = None;
    save_webhook(app, owner, &routine).await?;
    Ok(routine)
}

async fn save_webhook(app: &App, owner: &str, routine: &Routine) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query("UPDATE routines SET webhook = ?, updated_at = ? WHERE id = ?").bind(&routine.webhook).bind(now_ms()).bind(&routine.id).execute(&mut *tx).await?;
    let event = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine.clone()) }).await?;
    tx.commit().await?;
    drop(conn);
    app.hub.publish(event);
    // A new address lets anyone who has it start runs, so the managers' record names it (never its token).
    crate::access_log::record(app, crate::access_log::person(app, owner).await.as_ref(), "routine.changed", &routine.id, Some(&routine.name), &["webhook".into()]).await;
    Ok(())
}

/// The path that starts a run of `routine` from outside with `token`.
pub fn webhook_path(routine: &str, token: &str) -> String {
    format!("/api/hooks/routines/{routine}/{token}")
}

/// Removes a routine and its history; its chat stays with what the runs wrote.
pub async fn delete(app: &App, owner: &str, id: &str) -> anyhow::Result<()> {
    // A run going on is stopped: its routine is gone, so nothing would read what it finds.
    let going: Vec<(String, String)> = sqlx::query_as(
        "SELECT r.id, COALESCE(r.chat, o.chat) FROM routine_runs r JOIN routines o ON o.id = r.routine
         WHERE r.routine = ? AND r.status IN ('running', 'waiting')",
    )
    .bind(id)
    .fetch_all(&app.hub.read)
    .await?;
    let sessions = crate::agent_records::of_routine(app, id).await?;
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query("DELETE FROM routines WHERE id = ?").bind(id).execute(&mut *tx).await?;
    let event = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::RoutineDeleted { rev, id: id.into() }).await?;
    tx.commit().await?;
    drop(conn);
    app.hub.publish(event);
    for (run, chat) in going {
        app.runners.stop_run(&chat, &run).await;
    }
    crate::agent_records::forget(app, sessions).await;
    Ok(())
}

// A routine's runs are started, walked, held and scheduled in modules of their own; what the rest of the server
// calls of them stays reachable here.
pub use crate::routine_run_list::{going, runs};
pub use crate::routine_health::health;
pub use crate::routine_records::turn_taken;
pub(crate) use crate::routine_records::{run_exists, run_of, send_result, shown, status_name, step_status_of};
pub(crate) use crate::routine_rules::{checked_layout, checked_look, checked_look_on, checked_name, checked_notes, checked_prompt, checked_settings, checked_steps, checked_timed, input_name_ok, shaped_steps};
pub use crate::routine_scheduler::{close_leftover_runs, spawn_scheduler, tick};
pub(crate) use crate::routine_scheduler::{announce, record_skip};
pub use crate::routine_start::{retry, run_from_hook, run_now};
pub(crate) use crate::routine_start::{run_again, run_from_trigger, run_queued, run_words};
pub use crate::routine_waits::{answer, ask_change, stop_waiting};
pub(crate) use crate::routine_waits::{NOT_COME_WORDS, UNANSWERED_WORDS};
pub use crate::routine_walk::finished;
pub(crate) use crate::routine_walk::resume_with;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_run_is_given_says_when_it_was_cut() {
        let short = "Sipariş 42";
        assert_eq!(given_cut(short), short);
        let long = format!("{}SONU", "ş".repeat(GIVEN_MAX));
        let cut = given_cut(&long);
        assert!(cut.starts_with(&"ş".repeat(GIVEN_MAX)) && !cut.contains("SONU"));
        assert!(cut.ends_with("(This is only the start: 4 more characters were cut.)"), "{}", &cut[cut.len() - 80..]);
    }
}
