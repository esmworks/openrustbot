//! What starts a routine besides its clock: a new mail in the owner's Gmail or Outlook, a row the person adds or
//! changes in a table, a message in a Slack channel, an event of the person's Google Calendar. Each trigger is a setting of the
//! routine (`email`, `table`, `slack`, `calendar`) with a filter, and each finds its items its own way (mail and
//! calendar are polled from the scheduler's loop, a table row and a Slack message arrive as they happen).
//!
//! All of them start a run the same way: the item is the words the run is given, as a webhook's body is, so the bot
//! reads it as data. A run starts only where a webhook's would: the routine on, the bot neither archived nor paused.
//! An item starts a run once: its key is written to `routine_events` before the run starts, and a key that is there
//! already ends the matter, so a poll that sees a mail again, a Slack event delivered twice and a row changed twice
//! do not run the routine twice.

use crate::App;
use crate::notes::Error;
use crate::routine_filter;
use crate::routine_mail::Mailbox;
use crate::routines::{COLUMNS, RUNNABLE, from_row};
use crate::tables;
use i18n::{Key, Text};
use protocol::{BotTable, CalendarTrigger, CalendarWhen, EmailTrigger, Routine, RoutineSettings, SlackTrigger, TableTrigger, TeamsTrigger, TelegramTrigger, WhatsAppTrigger};

/// The most of an item's text a run is given.
pub const TEXT_MAX: usize = 8000;
/// How long a key is kept, so a poll that looks back never starts a run for what already ran.
const KEEP_DAYS: i64 = 60;
pub const MINUTES_MAX: u32 = 1440;

pub const EMAIL_FIELDS: &[&str] = &["from", "to", "subject", "text"];
pub const SLACK_FIELDS: &[&str] = &["from", "text", "emoji", "bot"];
pub const TEAMS_FIELDS: &[&str] = &["from", "text"];
pub const TELEGRAM_FIELDS: &[&str] = &["from", "chat", "text"];
pub const CALENDAR_FIELDS: &[&str] = &["title", "guest", "organizer", "description"];
pub const WHATSAPP_FIELDS: &[&str] = &["from", "chat", "text"];

/// The triggers as they are kept: written trimmed, and a trigger of no use left out.
pub(crate) struct Kept {
    pub email: Option<EmailTrigger>,
    pub table: Option<TableTrigger>,
    pub slack: Option<SlackTrigger>,
    pub teams: Option<TeamsTrigger>,
    pub telegram: Option<TelegramTrigger>,
    pub calendar: Option<CalendarTrigger>,
    pub whatsapp: Option<WhatsAppTrigger>,
}

fn filter_of(filter: &str, known: Option<&[&str]>) -> Result<String, Error> {
    let filter = filter.trim().to_owned();
    let found = match known {
        Some(known) => routine_filter::check(&filter, |f| known.contains(&f)),
        None => routine_filter::parse(&filter).map(|_| ()),
    };
    found.map_err(|why| Error::Refused(Text::with(Key::RoutineTriggerFilter, [("why", why)])))?;
    Ok(filter)
}

/// Whether `id` looks like a Slack channel's id: `C` for a channel or `G` for a private one, then capitals and digits.
fn channel_id(id: &str) -> bool {
    (9..=15).contains(&id.len()) && id.starts_with(['C', 'G']) && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The triggers of `s`, checked for what can be known without the database.
pub(crate) fn checked(s: &RoutineSettings) -> Result<Kept, Error> {
    let email = match &s.email {
        Some(t) => Some(EmailTrigger { filter: filter_of(&t.filter, Some(EMAIL_FIELDS))?, own: t.own, outlook: t.outlook && !t.own }),
        None => None,
    };
    let table = match &s.table {
        Some(t) => Some(checked_table(t)?),
        None => None,
    };
    let slack = match &s.slack {
        Some(t) => {
            let channel = t.channel.trim();
            if !channel_id(channel) {
                return Err(Error::Refused(Key::RoutineTriggerChannel.into()));
            }
            Some(SlackTrigger { channel: channel.to_owned(), filter: filter_of(&t.filter, Some(SLACK_FIELDS))?, reactions: t.reactions })
        }
        None => None,
    };
    let teams = match &s.teams {
        Some(t) => {
            let channel = base_conversation(t.channel.trim());
            if !teams_channel(channel) {
                return Err(Error::Refused(Key::RoutineTriggerChannel.into()));
            }
            Some(TeamsTrigger { channel: channel.to_owned(), filter: filter_of(&t.filter, Some(TEAMS_FIELDS))? })
        }
        None => None,
    };
    let telegram = match &s.telegram {
        Some(t) => Some(TelegramTrigger {
            chat: crate::telegram::group_as_kept(&t.chat).ok_or_else(|| Error::Refused(Key::RoutineTriggerTelegramChat.into()))?,
            filter: filter_of(&t.filter, Some(TELEGRAM_FIELDS))?,
        }),
        None => None,
    };
    let calendar = match &s.calendar {
        Some(t) => {
            if !matches!(t.when, CalendarWhen::Before | CalendarWhen::After) {
                return Err(Error::Refused(Key::RoutineTriggerWhen.into()));
            }
            if t.minutes > MINUTES_MAX {
                return Err(Error::Refused(Text::with(Key::RoutineTriggerMinutes, [("max", MINUTES_MAX.to_string())])));
            }
            Some(CalendarTrigger { when: t.when, minutes: t.minutes, filter: filter_of(&t.filter, Some(CALENDAR_FIELDS))? })
        }
        None => None,
    };
    let whatsapp = match &s.whatsapp {
        Some(t) => {
            let link = t.link.trim();
            if link.is_empty() || link.len() > 64 {
                return Err(Error::Refused(Key::RoutineTriggerWhatsapp.into()));
            }
            let chat = match t.chat.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                Some(c) => Some(crate::whatsapp::chats::address(c).ok_or_else(|| Error::Refused(Key::RoutineTriggerWhatsappChat.into()))?),
                None => None,
            };
            // A group is never answered by itself, whatever was asked.
            let answer = t.answer && !chat.as_deref().is_some_and(crate::whatsapp::chats::is_group);
            Some(WhatsAppTrigger {
                link: link.to_owned(),
                chat,
                filter: filter_of(&t.filter, Some(WHATSAPP_FIELDS))?,
                answer,
                wait: t.wait.min(protocol::WHATSAPP_WAIT_MAX),
            })
        }
        None => None,
    };
    Ok(Kept { email, table, slack, teams, telegram, calendar, whatsapp })
}

/// A table and its filter as they are kept, before the table itself is looked at: a trigger's, or the one a routine
/// checks before a run.
pub(crate) fn checked_table(t: &TableTrigger) -> Result<TableTrigger, Error> {
    let id = t.table.trim();
    if id.is_empty() || id.len() > 64 {
        return Err(Error::Refused(Key::RoutineTriggerTable.into()));
    }
    // The columns are known only with the table: see `check_table`.
    Ok(TableTrigger { table: id.to_owned(), filter: filter_of(&t.filter, None)? })
}

/// Why a run at its time does not go, by the table it checks first: none when a row passes the filter.
pub(crate) async fn table_holds_back(app: &App, owner: &str, check: &TableTrigger) -> Option<String> {
    let table = match tables::get(app, owner, &check.table).await {
        Ok(Some(t)) => t,
        Ok(None) => return Some("The table checked first is gone.".to_owned()),
        Err(e) => return Some(format!("The table checked first could not be read: {e:#}")),
    };
    let rows = match tables::all_rows(app, &table.id).await {
        Ok(rows) => rows,
        Err(e) => return Some(format!("The table checked first could not be read: {e:#}")),
    };
    let passing = rows.iter().any(|row| {
        let cells = tables::cells(&table.columns, &row.values);
        let value = |field: &str| table.columns.iter().zip(&cells).filter(|(c, _)| c.name.to_lowercase() == field).map(|(_, v)| v.clone()).collect::<Vec<_>>();
        routine_filter::passes(&check.filter, value)
    });
    match (passing, check.filter.trim().is_empty()) {
        (true, _) => None,
        (false, true) => Some(format!("The table \"{}\" checked first has no rows.", table.name)),
        (false, false) => Some(format!("No row of the table \"{}\" checked first passes {:?}.", table.name, check.filter)),
    }
}

/// The rows of one of the person's tables, each as its cells by lower-case column name, for a check before a run.
pub(crate) async fn table_rows(app: &App, owner: &str, table: &str) -> Result<Vec<std::collections::HashMap<String, String>>, String> {
    let table = tables::get(app, owner, table).await.map_err(|e| format!("{e:#}"))?.ok_or("the table is gone")?;
    let rows = tables::all_rows(app, &table.id).await.map_err(|e| format!("{e:#}"))?;
    Ok(rows
        .iter()
        .map(|row| table.columns.iter().zip(tables::cells(&table.columns, &row.values)).map(|(c, v)| (c.name.to_lowercase(), v)).collect())
        .collect())
}

/// The table trigger's table is one of the person's and holds the columns its filter names.
pub(crate) async fn check_table(app: &App, owner: &str, trigger: &TableTrigger) -> Result<(), Error> {
    let Some(table) = tables::get(app, owner, &trigger.table).await? else { return Err(Error::Refused(Key::RoutineTriggerTable.into())) };
    let names: Vec<String> = table.columns.iter().map(|c| c.name.to_lowercase()).collect();
    routine_filter::check(&trigger.filter, |f| names.iter().any(|n| n == f)).map_err(|why| Error::Refused(Text::with(Key::RoutineTriggerFilter, [("why", why)])))
}

/// The routines of everyone (or of `owner`) that are on and have `trigger` set (`email`, `table`, `slack`, `calendar`,
/// `whatsapp`).
pub(crate) async fn with(app: &App, trigger: &str, owner: Option<&str>) -> Vec<(String, Routine)> {
    // `trigger` is one of the names written in this crate, never text from outside.
    let sql = format!(
        "SELECT {COLUMNS} FROM routines WHERE enabled = 1 AND {RUNNABLE} AND json_extract(settings, '$.{trigger}') IS NOT NULL AND (?1 IS NULL OR owner = ?1)"
    );
    match sqlx::query(&sql).bind(owner).fetch_all(&app.hub.read).await {
        Ok(rows) => rows.iter().filter_map(|r| from_row(r).ok()).collect(),
        Err(e) => {
            tracing::error!("cannot read the routines with a {trigger} trigger: {e:#}");
            Vec::new()
        }
    }
}

/// How a trigger's item went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fired {
    /// A run started.
    Started,
    /// Nothing to do now and nothing later: ran before, or the routine may not run now.
    Passed,
    /// Could not start now, and may be tried again: the previous run still goes.
    Later,
}

/// Starts a run of `routine` for the item with `key`, unless it ran for it before. `given` is the item as words. For
/// an item a poll finds again: one the routine is too busy for now is left for the next poll.
pub async fn fire(app: &App, owner: &str, routine: &Routine, key: &str, given: String) -> Fired {
    fire_as(app, owner, routine, key, given, false).await
}

/// As [`fire`], for an item that arrives once (a Slack, Teams or Telegram message, a reaction, a row): nothing offers it again,
/// so one the routine is too busy for waits in the routine's line, as a call to its address does.
pub(crate) async fn offer(app: &App, owner: &str, routine: &Routine, key: &str, given: String) {
    fire_as(app, owner, routine, key, given, true).await;
}

async fn fire_as(app: &App, owner: &str, routine: &Routine, key: &str, given: String, waits: bool) -> Fired {
    if !routine.enabled {
        return Fired::Passed;
    }
    match app.hub.bot(&routine.bot).await {
        Ok(Some((_, b))) if b.archived == Some(true) || b.paused == Some(true) => return Fired::Passed,
        Ok(_) => {}
        Err(e) => {
            tracing::error!(routine = routine.id, "cannot read a trigger's bot: {e:#}");
            return Fired::Later;
        }
    }
    match claim(app, &routine.id, key).await {
        Ok(true) => {}
        Ok(false) => return Fired::Passed,
        Err(e) => {
            tracing::error!(routine = routine.id, "cannot keep what a trigger started: {e:#}");
            return Fired::Later;
        }
    }
    let given = crate::routines::given_cut(&given);
    match crate::routines::run_from_trigger(app, owner, routine, key, given.clone()).await {
        Ok(true) => Fired::Started,
        // The key stays: the item is taken, and a second delivery of it does not wait in line again.
        Ok(false) if waits && queued(app, routine, &given).await => Fired::Started,
        outcome => {
            // The key goes, so the item may start a run when the routine is free.
            if let Err(e) = release(app, &routine.id, key).await {
                tracing::error!(routine = routine.id, "cannot give a trigger's key back: {e:#}");
            }
            if let Err(e) = outcome {
                tracing::error!(routine = routine.id, "a trigger's run did not start: {e:#}");
            }
            Fired::Later
        }
    }
}

/// Puts an item the busy routine could not start for in its line; false when it could not.
async fn queued(app: &App, routine: &Routine, given: &str) -> bool {
    match crate::routine_queue::push(app, &routine.id, given).await {
        Ok(true) => true,
        Ok(false) => {
            tracing::warn!(routine = routine.id, "a trigger's item was turned away: the routine's line is full");
            false
        }
        Err(e) => {
            tracing::error!(routine = routine.id, "cannot put a trigger's item in the routine's line: {e:#}");
            false
        }
    }
}

/// Writes the key of an item; false when it was there already.
pub async fn claim(app: &App, routine: &str, key: &str) -> anyhow::Result<bool> {
    let done = sqlx::query("INSERT OR IGNORE INTO routine_events (routine, key, at) VALUES (?, ?, ?)")
        .bind(routine)
        .bind(key)
        .bind(crate::now_ms())
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(done.rows_affected() > 0)
}

async fn release(app: &App, routine: &str, key: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM routine_events WHERE routine = ? AND key = ?").bind(routine).bind(key).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

/// Whether an item with `key` ran for the routine before.
pub async fn seen(app: &App, routine: &str, key: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_events WHERE routine = ? AND key = ?)")
        .bind(routine)
        .bind(key)
        .fetch_one(&app.hub.read)
        .await
        .unwrap_or(false)
}

/// Sets a bookkeeping key (`since:email`, `problem:calendar`) to `at`.
pub(crate) async fn note(app: &App, routine: &str, key: &str, at: i64) {
    let done = sqlx::query("INSERT INTO routine_events (routine, key, at) VALUES (?, ?, ?) ON CONFLICT (routine, key) DO UPDATE SET at = excluded.at")
        .bind(routine)
        .bind(key)
        .bind(at)
        .execute(&mut *app.hub.writer().await)
        .await;
    if let Err(e) = done {
        tracing::error!(routine, "cannot keep a trigger's note {key}: {e:#}");
    }
}

pub(crate) async fn noted(app: &App, routine: &str, key: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT at FROM routine_events WHERE routine = ? AND key = ?").bind(routine).bind(key).fetch_optional(&app.hub.read).await.ok().flatten()
}

pub(crate) async fn forget(app: &App, routine: &str, key: &str) {
    if let Err(e) = release(app, routine, key).await {
        tracing::error!(routine, "cannot drop a trigger's note {key}: {e:#}");
    }
}

/// The problems that keep the routine's triggers from working now, as codes the app words.
pub async fn problems(app: &App, routine: &str) -> Vec<String> {
    sqlx::query_scalar::<_, String>("SELECT key FROM routine_events WHERE routine = ? AND key LIKE 'problem:%' ORDER BY key")
        .bind(routine)
        .fetch_all(&app.hub.read)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|k| match k.as_str() {
            "problem:email" => Some("email-needs-gmail".to_owned()),
            "problem:outlook" => Some("email-needs-outlook".to_owned()),
            "problem:calendar" => Some("calendar-needs-google".to_owned()),
            "problem:signin" => Some("signin-lost".to_owned()),
            _ => None,
        })
        .collect()
}

/// After a routine was saved: mail counts from now on when the email trigger just came on (or the routine did, or it
/// watches another mailbox than `watched`, the one before), so mail from before never starts a run; a trigger that is
/// gone has no more to remember.
pub(crate) async fn saved(app: &App, routine: &Routine, watched: Option<Mailbox>) {
    let watches = Mailbox::of(routine);
    if watches.is_some() && watches != watched {
        note(app, &routine.id, "since:email", crate::now_ms()).await;
    }
    if routine.settings.email.is_none() {
        forget(app, &routine.id, "since:email").await;
    }
    // What was wrong with another mailbox says nothing of the one watched now.
    for (mailbox, problem) in [(Mailbox::Gmail, "problem:email"), (Mailbox::Outlook, "problem:outlook")] {
        if routine.settings.email.as_ref().map(Mailbox::named) != Some(mailbox) {
            forget(app, &routine.id, problem).await;
        }
    }
    if routine.settings.calendar.is_none() {
        forget(app, &routine.id, "problem:calendar").await;
    }
    crate::routine_whatsapp::saved(app, routine).await;
}

/// `text` cut to what a run is given.
pub(crate) fn cut(text: &str) -> String {
    text.chars().take(TEXT_MAX).collect()
}

/// A row the person added or changed in `table`: for each of their routines that watches the table, a run the first
/// time the row has something in it and passes the routine's filter.
pub async fn table_row(app: &App, owner: &str, table: &BotTable, row: &str) {
    let routines: Vec<_> = with(app, "table", Some(owner)).await.into_iter().filter(|(_, r)| r.settings.table.as_ref().is_some_and(|t| t.table == table.id)).collect();
    if routines.is_empty() {
        return;
    }
    let found = match tables::row(app, &table.id, row).await {
        Ok(Some(found)) => found,
        Ok(None) => return,
        Err(e) => return tracing::error!("cannot read the row a table trigger watches: {e:#}"),
    };
    let cells = tables::cells(&table.columns, &found.values);
    if cells.iter().all(|c| c.trim().is_empty()) {
        return;
    }
    let value = |field: &str| table.columns.iter().zip(&cells).filter(|(c, _)| c.name.to_lowercase() == field).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let mut given = format!("A row of the table \"{}\" was added or changed by the person.\n", table.name);
    for (c, v) in table.columns.iter().zip(&cells).filter(|(_, v)| !v.trim().is_empty()) {
        given.push_str(&format!("{}: {v}\n", c.name));
    }
    let given = cut(&given);
    for (owner, routine) in &routines {
        let filter = routine.settings.table.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
        if routine_filter::passes(filter, value) {
            offer(app, owner, routine, &format!("table:{row}"), given.clone()).await;
        }
    }
}

/// A message of a Slack channel, as the trigger reads it.
pub struct SlackPost<'a> {
    pub channel: &'a str,
    /// Slack's timestamp of the message, which names it within its channel.
    pub ts: &'a str,
    pub from: &'a str,
    pub text: &'a str,
    /// Another app wrote it, not a person: `bot=yes` or `bot=no` in a filter.
    pub by_app: bool,
}

/// A Teams conversation's id without the thread it names (`;messageid=…`): a reply belongs to its channel.
pub fn base_conversation(id: &str) -> &str {
    id.split(';').next().unwrap_or(id)
}

/// Whether `id` looks like a Teams channel's conversation id: `19:` and no spaces, within a length.
fn teams_channel(id: &str) -> bool {
    id.starts_with("19:") && (8..=200).contains(&id.len()) && !id.contains(char::is_whitespace)
}

/// A message of a Teams channel, as the trigger reads it.
pub struct TeamsPost<'a> {
    pub channel: &'a str,
    /// Teams' id of the message.
    pub id: &'a str,
    pub from: &'a str,
    pub text: &'a str,
}

/// The routines of `person` that watch the Teams channel.
pub async fn for_teams(app: &App, person: &str, channel: &str) -> Vec<(String, Routine)> {
    with(app, "teams", Some(person)).await.into_iter().filter(|(_, r)| r.settings.teams.as_ref().is_some_and(|t| t.channel == channel)).collect()
}

/// Offers a Teams channel's message to the routines that watch the channel.
pub async fn teams_message(app: &App, routines: &[(String, Routine)], post: &TeamsPost<'_>) {
    let value = |field: &str| match field {
        "from" => vec![post.from.to_owned()],
        "text" => vec![post.text.to_owned()],
        _ => vec![],
    };
    let given = cut(&format!("New message in the Teams channel {}\nFrom: {}\n\n{}", post.channel, post.from, post.text));
    for (owner, routine) in routines {
        let filter = routine.settings.teams.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
        if routine_filter::passes(filter, value) {
            offer(app, owner, routine, &format!("teamsmsg:{}:{}", post.channel, post.id), given.clone()).await;
        }
    }
}

/// The routines of `person` that watch the Slack channel.
pub async fn for_slack(app: &App, person: &str, channel: &str) -> Vec<(String, Routine)> {
    with(app, "slack", Some(person)).await.into_iter().filter(|(_, r)| r.settings.slack.as_ref().is_some_and(|t| t.channel == channel)).collect()
}

/// Offers a channel's message to the routines that watch the channel.
pub async fn slack_message(app: &App, routines: &[(String, Routine)], post: &SlackPost<'_>) {
    let value = |field: &str| match field {
        "from" => vec![post.from.to_owned()],
        "text" => vec![post.text.to_owned()],
        "bot" => vec![if post.by_app { "yes" } else { "no" }.to_owned()],
        _ => vec![],
    };
    let given = cut(&format!("New message in the Slack channel {}\nFrom: {}\n\n{}", post.channel, post.from, post.text));
    for (owner, routine) in routines {
        let filter = routine.settings.slack.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
        if routine_filter::passes(filter, value) {
            offer(app, owner, routine, &format!("slackmsg:{}:{}", post.channel, post.ts), given.clone()).await;
        }
    }
}

/// A reaction someone added to a message of a Slack channel, as the trigger reads it.
pub struct SlackReaction<'a> {
    pub channel: &'a str,
    /// Slack's timestamp of the message reacted to.
    pub ts: &'a str,
    /// Who reacted, by name, and their Slack id, which tells two people's same reaction apart.
    pub from: &'a str,
    pub user: &'a str,
    pub emoji: &'a str,
    /// The message reacted to, when it could be read.
    pub text: &'a str,
}

/// Offers a reaction to the routines that watch the channel's reactions.
pub async fn slack_reaction(app: &App, routines: &[(String, Routine)], r: &SlackReaction<'_>) {
    let value = |field: &str| match field {
        "from" => vec![r.from.to_owned()],
        "text" => vec![r.text.to_owned()],
        "emoji" => vec![r.emoji.to_owned()],
        _ => vec![],
    };
    let given = cut(&format!("Reaction :{}: added in the Slack channel {}\nBy: {}\nTo the message {}:\n\n{}", r.emoji, r.channel, r.from, r.ts, r.text));
    for (owner, routine) in routines.iter().filter(|(_, rt)| rt.settings.slack.as_ref().is_some_and(|t| t.reactions)) {
        let filter = routine.settings.slack.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
        if routine_filter::passes(filter, value) {
            offer(app, owner, routine, &format!("slackreact:{}:{}:{}:{}", r.channel, r.ts, r.emoji, r.user), given.clone()).await;
        }
    }
}

/// When the scheduler last looked for new mail and for calendar events.
#[derive(Default)]
pub struct Polled {
    mail: i64,
    calendar: i64,
    whatsapp: i64,
}

/// Looks for mail every [`crate::routine_mail::EVERY`], at events every [`crate::routine_calendar::EVERY`] and at
/// quiet WhatsApp chats as often as the loop comes, and forgets old keys; called from the scheduler's loop, which wakes
/// at least once a minute.
pub async fn poll_due(app: &App, polled: &mut Polled, now: i64) {
    if now - polled.mail >= crate::routine_mail::EVERY {
        polled.mail = now;
        crate::routine_mail::poll(app, now).await;
    }
    // Kept messages are in the server already: looking costs a query, so it is done every time a chat may have gone
    // quiet.
    if now - polled.whatsapp >= crate::routine_whatsapp::LOOK_EVERY {
        polled.whatsapp = now;
        crate::routine_whatsapp::poll(app, now).await;
    }
    if now - polled.calendar >= crate::routine_calendar::EVERY {
        polled.calendar = now;
        crate::routine_calendar::poll(app, now).await;
        prune(app, now).await;
    }
}

/// Forgets the keys of items older than [`KEEP_DAYS`], and the marks that are only read within days (an address's
/// repeated alerts, an advice started by itself); the bookkeeping keys stay. A table row's key stays as long as the
/// row does: a row can be changed again years later, and it ran once already.
pub async fn prune(app: &App, now: i64) {
    let done = sqlx::query(
        "DELETE FROM routine_events WHERE (at < ?1 AND (key LIKE 'mail:%' OR key LIKE 'slackmsg:%' OR key LIKE 'slackreact:%' OR key LIKE 'teamsmsg:%' OR key LIKE 'tgmsg:%'
            OR key LIKE 'calendar:%' OR key LIKE 'wa:%' OR key LIKE 'passing:%' OR key LIKE 'alert:%' OR key LIKE 'alert-told:%' OR key LIKE 'mend:%' OR key LIKE 'local:%'))
            OR (key LIKE 'table:%' AND NOT EXISTS (SELECT 1 FROM bot_table_rows t WHERE t.id = substr(routine_events.key, 7)))",
    )
    .bind(now - KEEP_DAYS * 86_400_000)
    .execute(&mut *app.hub.writer().await)
    .await;
    if let Err(e) = done {
        tracing::error!("cannot forget old trigger keys: {e:#}");
    }
}
