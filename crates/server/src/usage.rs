//! What turns use and cost, the limits on spending, and the server's settings they are counted by.
//!
//! A turn's usage is written when its engine reports it, just before the turn ends, one row per model. A cost the
//! engine did not give is taken from the price list. Limits are checked before a turn starts, so a running turn
//! always finishes: the server's for the day and the month, the bot's for the day and the month, then the person's
//! for the month (the chat's owner, whom every turn in their chat works for; the server's owner has none). Days and
//! months begin at midnight in the server's time zone.

use std::collections::HashMap;

use i18n::{Key, Text};
use jiff::tz::TimeZone;
use protocol::{
    BotUsage, DayUsage, EditServerSettings, Limits, ModelUse, PersonUsage, ServerSettings, SetLimits, Spend, Tokens,
    UsageReport, UsageTotal,
};
use sqlx::Row;

use crate::App;
use crate::hub::ChatRow;

/// The largest limit; more is surely a typing mistake.
pub const MAX_LIMIT_USD: f64 = 1_000_000.0;
/// The report's lengths, in days.
pub const REPORT_DAYS: [u32; 3] = [7, 30, 90];
const DAY_MS: i64 = 24 * 3600 * 1000;

/// What `$1.5` is written as in the texts: dollars and cents.
pub fn dollars(usd: f64) -> String {
    format!("${usd:.2}")
}

// ---------- settings ----------

pub(crate) async fn setting(app: &App, key: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(&app.hub.read).await?)
}

pub(crate) async fn set_setting(app: &App, key: &str, value: Option<String>) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    match value {
        Some(v) => {
            sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
                .bind(key)
                .bind(v)
                .execute(&mut *w)
                .await?
        }
        None => sqlx::query("DELETE FROM settings WHERE key = ?").bind(key).execute(&mut *w).await?,
    };
    Ok(())
}

fn limit_of(text: Option<String>) -> Option<f64> {
    text.and_then(|t| t.parse::<f64>().ok()).filter(|v| *v > 0.0)
}

/// The time zone of the machine's clock, by its IANA name; UTC when it has none, as in most containers.
fn system_zone() -> String {
    TimeZone::system().iana_name().map(str::to_owned).unwrap_or_else(|| "UTC".to_owned())
}

pub async fn settings(app: &App) -> anyhow::Result<ServerSettings> {
    Ok(ServerSettings {
        timezone: setting(app, "timezone").await?.unwrap_or_else(system_zone),
        daily_limit_usd: limit_of(setting(app, "daily_limit_usd").await?),
        monthly_limit_usd: limit_of(setting(app, "monthly_limit_usd").await?),
        fallback_model: setting(app, "fallback_model").await?.unwrap_or_default(),
        claude_advisor_model: setting(app, "claude_advisor_model").await?.unwrap_or_default(),
        codezal_advisor_model: setting(app, "codezal_advisor_model").await?.unwrap_or_default(),
        new_bot_engine: setting(app, "new_bot_engine").await?.unwrap_or_default(),
        new_bot_model: setting(app, "new_bot_model").await?.unwrap_or_default(),
        prompt_cache_hour: setting(app, "prompt_cache_hour").await?.as_deref() == Some("1"),
        context_limit_tokens: setting(app, "context_limit_tokens").await?.and_then(|v| v.parse().ok()).unwrap_or(0),
        plans_monthly_usd: limit_of(setting(app, "plans_monthly_usd").await?),
        features: crate::features::all(app).await,
    })
}

/// The prompt cache and context limit bots start with, as the server's settings say ([`ServerSettings`]).
pub async fn agent_cache(app: &App) -> (bool, u64) {
    match settings(app).await {
        Ok(s) => (s.prompt_cache_hour, engine::context_limit(s.context_limit_tokens)),
        Err(e) => {
            tracing::warn!("cannot read the prompt cache settings: {e:#}");
            (false, engine::context_limit(0))
        }
    }
}

/// The engine and model a bot made without its own starts on, when the server's settings name one.
pub async fn new_bot_default(app: &App) -> anyhow::Result<Option<(String, Option<String>)>> {
    let Some(engine) = setting(app, "new_bot_engine").await?.filter(|e| !e.is_empty()) else { return Ok(None) };
    let model = setting(app, "new_bot_model").await?.filter(|m| !m.is_empty());
    Ok(Some((engine, model)))
}

/// Why the engine and model new bots start on cannot be saved, if they cannot. An empty engine takes no model.
fn check_new_bot(engine: &str, model: &str) -> Result<(), Text> {
    let known = matches!(engine, "" | "claude" | "codex" | "codezal") || engine::agents::spec(engine).is_some();
    if !known || (engine.is_empty() && !model.is_empty()) || model.chars().count() > 200 || model.chars().any(char::is_control) {
        return Err(Key::NewBotEngine.into());
    }
    if engine == "codezal" {
        return engine::codezal::model_problem(model).map_or(Ok(()), |why| Err(Text::Raw(why)));
    }
    Ok(())
}

/// Why a limit cannot be saved, if it cannot. 0 means none.
pub fn check_limit(usd: Option<f64>) -> Result<Option<f64>, Text> {
    match usd {
        None => Ok(None),
        Some(v) if !v.is_finite() || !(0.0..=MAX_LIMIT_USD).contains(&v) => Err(Key::LimitRange.into()),
        Some(0.0) => Ok(None),
        // Kept to the cent, as it is shown; one under a cent is a cent, not a limit of nothing that stops everything.
        Some(v) => Ok(Some(((v * 100.0).round() / 100.0).max(0.01))),
    }
}

/// An advisor given in an edit: untouched, removed (`Some(None)`) or set to a model that `check` accepts.
fn advisor_edit(given: Option<&str>, check: fn(&str) -> Result<(), String>) -> Result<Option<Option<String>>, crate::api::Failure> {
    match given.map(str::trim) {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some(model) => {
            check(model).map_err(|why| crate::api::bad(Text::Raw(why)))?;
            Ok(Some(Some(model.to_owned())))
        }
    }
}

pub async fn edit_settings(app: &App, e: EditServerSettings) -> Result<ServerSettings, crate::api::Failure> {
    let daily = check_limit(e.daily_limit_usd).map_err(crate::api::bad)?;
    let monthly = check_limit(e.monthly_limit_usd).map_err(crate::api::bad)?;
    let plans = check_limit(e.plans_monthly_usd).map_err(crate::api::bad)?;
    let claude_advisor = advisor_edit(e.claude_advisor_model.as_deref(), crate::advisor::check_claude)?;
    let codezal_advisor = advisor_edit(e.codezal_advisor_model.as_deref(), crate::advisor::check_codezal)?;
    let zone = match e.timezone.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(name) => {
            crate::schedule::time_zone(name).map_err(crate::api::bad)?;
            Some(Some(name.to_owned()))
        }
    };
    if let Some(zone) = zone {
        set_setting(app, "timezone", zone).await?;
    }
    let fallback = match e.fallback_model.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(model) => {
            crate::fallback::check_setting(model).map_err(|why| crate::api::bad(Text::Raw(why)))?;
            Some(Some(model.to_owned()))
        }
    };
    if let Some(fallback) = fallback {
        set_setting(app, "fallback_model", fallback).await?;
    }
    for (key, engine, edit) in [("claude_advisor_model", "claude", claude_advisor), ("codezal_advisor_model", "codezal", codezal_advisor)] {
        if let Some(value) = edit
            && setting(app, key).await? != value
        {
            set_setting(app, key, value).await?;
            // Running agents read it when they start; they start again at their next idle point.
            crate::advisor::reload_chats(app, engine).await?;
        }
    }
    if let Some(engine) = e.new_bot_engine.as_deref().map(str::trim) {
        // The model goes with its engine: one without the other would start bots on a model their engine lacks.
        let model = if engine.is_empty() { "" } else { e.new_bot_model.as_deref().map_or("", str::trim) };
        check_new_bot(engine, model).map_err(crate::api::bad)?;
        set_setting(app, "new_bot_engine", Some(engine.to_owned()).filter(|v| !v.is_empty())).await?;
        set_setting(app, "new_bot_model", Some(model.to_owned()).filter(|v| !v.is_empty())).await?;
    }
    if let Some(limit) = e.context_limit_tokens
        && limit != 0
        && !(engine::MIN_CONTEXT_LIMIT..=engine::MAX_CONTEXT_LIMIT).contains(&limit)
    {
        return Err(crate::api::bad(Key::ContextLimitRange));
    }
    let before = settings(app).await?;
    if let Some(hour) = e.prompt_cache_hour {
        set_setting(app, "prompt_cache_hour", hour.then(|| "1".to_owned())).await?;
    }
    if let Some(limit) = e.context_limit_tokens {
        set_setting(app, "context_limit_tokens", (limit != 0).then(|| limit.to_string())).await?;
    }
    let after = settings(app).await?;
    if (before.prompt_cache_hour, before.context_limit_tokens) != (after.prompt_cache_hour, after.context_limit_tokens) {
        // Agents read them when they start; they start again at their next idle point.
        for engine in ["codezal", "claude"] {
            crate::advisor::reload_chats(app, engine).await?;
        }
    }
    if let Some(change) = &e.features {
        crate::features::edit(app, change).await?;
    }
    if e.daily_limit_usd.is_some() {
        set_setting(app, "daily_limit_usd", daily.map(|v| v.to_string())).await?;
    }
    if e.monthly_limit_usd.is_some() {
        set_setting(app, "monthly_limit_usd", monthly.map(|v| v.to_string())).await?;
    }
    if e.plans_monthly_usd.is_some() {
        set_setting(app, "plans_monthly_usd", plans.map(|v| v.to_string())).await?;
    }
    Ok(settings(app).await?)
}

/// The zone a bot's new routine or follow-up takes when neither it nor its earlier routines name one: the server's,
/// which its person set or which the machine runs in, rather than UTC, which is hours off for most people.
pub(crate) async fn zone_name(app: &App) -> String {
    match zone(app).await {
        Ok((name, tz)) if tz != TimeZone::UTC || name == "UTC" => name,
        _ => "UTC".to_owned(),
    }
}

/// The server's time zone, by name and as a zone. A name that no longer reads falls back to UTC.
pub(crate) async fn zone(app: &App) -> anyhow::Result<(String, TimeZone)> {
    let name = setting(app, "timezone").await?.unwrap_or_else(system_zone);
    let tz = TimeZone::get(&name).unwrap_or(TimeZone::UTC);
    Ok((name, tz))
}

/// Midnight today and on the first of the month, in `tz`, as UTC milliseconds.
fn period_starts(now: jiff::Timestamp, tz: &TimeZone) -> (i64, i64) {
    let local = now.to_zoned_datetime(tz.clone());
    let day = local.start_of_day().map(|z| z.timestamp().as_millisecond()).unwrap_or(now.as_millisecond());
    let month = local
        .first_of_month()
        .and_then(|z| z.start_of_day())
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(day);
    (day, month)
}

// ---------- recording ----------

/// Writes what a turn of `chat` used. The turn is the chat's running one; a cost the engine did not give comes from
/// the price list.
pub async fn record(app: &App, chat: &ChatRow, usage: &engine::Usage) -> anyhow::Result<()> {
    let Some(turn) = app.hub.running_turn(&chat.id).await else { return Ok(()) };
    record_in(app, chat, &turn, usage).await
}

/// A skill the chat's agent loaded, with the tokens its `SKILL.md` is thought to take: the file it read, or the one
/// of that name in a skills folder of the folders the agent reaches.
pub async fn record_skill(app: &App, chat: &ChatRow, skill: &str, path: Option<&str>) -> anyhow::Result<()> {
    let roots = crate::project_dir::reachable(app, chat).await;
    let short = skill.rsplit(':').next().unwrap_or(skill);
    let mut candidates: Vec<std::path::PathBuf> = vec![];
    if let Some(p) = path {
        let p = std::path::Path::new(p);
        if p.is_absolute() {
            candidates.push(p.to_path_buf());
        } else {
            candidates.extend(roots.iter().map(|r| r.join(p)));
        }
    }
    candidates.extend(roots.iter().map(|r| r.join(".claude").join("skills").join(short).join("SKILL.md")));
    let tokens = candidates.iter().find_map(|c| std::fs::metadata(c).ok().filter(|m| m.is_file())).map(|m| m.len().div_ceil(4) as i64);
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO skill_loads (at, bot, person, skill, tokens, chat) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(crate::now_ms())
        .bind(&chat.bot.id)
        .bind(&chat.owner)
        .bind(skill)
        .bind(tokens)
        .bind(&chat.id)
        .execute(&mut *w)
        .await?;
    Ok(())
}

/// Prices the use kept without a cost because no list knew its model then, now that one does: a model released after
/// this server, priced once the list is fetched again or the server is updated. Use with no tokens counted stays
/// unpriced. Gives how many were priced.
pub async fn reprice(app: &App) -> anyhow::Result<u64> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT turn, model, engine, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens FROM turn_usage
          WHERE cost_usd IS NULL AND input_tokens + output_tokens + cache_read_tokens + cache_write_tokens > 0",
    )
    .fetch_all(&app.hub.read)
    .await?;
    let mut priced = Vec::new();
    for r in &rows {
        let m = engine::ModelUsage {
            model: r.get(1),
            input_tokens: r.get::<i64, _>(3) as u64,
            output_tokens: r.get::<i64, _>(4) as u64,
            cache_read_tokens: r.get::<i64, _>(5) as u64,
            cache_write_tokens: r.get::<i64, _>(6) as u64,
            cost_usd: None,
        };
        if let Some(cost) = app.prices.cost(&r.get::<String, _>(2), &m) {
            priced.push((r.get::<String, _>(0), m.model, cost));
        }
    }
    if priced.is_empty() {
        return Ok(0);
    }
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    for (turn, model, cost) in &priced {
        sqlx::query("UPDATE turn_usage SET cost_usd = ? WHERE turn = ? AND model = ? AND cost_usd IS NULL").bind(cost).bind(turn).bind(model).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    tracing::info!(rows = priced.len(), "priced earlier use of models the price list did not know then");
    Ok(priced.len() as u64)
}

/// Writes what was used for `turn` of `chat`, which may have ended since.
pub async fn record_in(app: &App, chat: &ChatRow, turn: &str, usage: &engine::Usage) -> anyhow::Result<()> {
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    for m in &usage.models {
        let cost = m.cost_usd.or_else(|| app.prices.cost(&chat.engine, m));
        sqlx::query(
            "INSERT INTO turn_usage (turn, model, bot, person, engine, input_tokens, output_tokens, cache_read_tokens,
                                     cache_write_tokens, cost_usd, at, on_plan, run, routine)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                     (SELECT t.run FROM routine_run_turns t WHERE t.turn = ?1 LIMIT 1),
                     (SELECT r.routine FROM routine_run_turns t JOIN routine_runs r ON r.id = t.run WHERE t.turn = ?1 LIMIT 1))
             ON CONFLICT(turn, model) DO UPDATE SET
                 input_tokens = input_tokens + excluded.input_tokens,
                 output_tokens = output_tokens + excluded.output_tokens,
                 cache_read_tokens = cache_read_tokens + excluded.cache_read_tokens,
                 cache_write_tokens = cache_write_tokens + excluded.cache_write_tokens,
                 cost_usd = CASE WHEN cost_usd IS NULL OR excluded.cost_usd IS NULL THEN NULL
                                 ELSE cost_usd + excluded.cost_usd END,
                 at = excluded.at",
        )
        .bind(turn)
        .bind(&m.model)
        .bind(&chat.bot.id)
        .bind(&chat.owner)
        .bind(&chat.engine)
        .bind(m.input_tokens as i64)
        .bind(m.output_tokens as i64)
        .bind(m.cache_read_tokens as i64)
        .bind(m.cache_write_tokens as i64)
        .bind(cost)
        .bind(now)
        .bind(crate::plan_value::pays(app, chat, &m.model))
        .execute(&mut *w)
        .await?;
    }
    Ok(())
}

// ---------- limits ----------

/// What was spent since `since`, by everyone or only on one bot or for one person.
async fn spent(app: &App, since: i64, bot: Option<&str>, person: Option<&str>) -> anyhow::Result<f64> {
    let total: Option<f64> = sqlx::query_scalar(
        "SELECT SUM(cost_usd) FROM turn_usage WHERE at >= ?1 AND (?2 IS NULL OR bot = ?2) AND (?3 IS NULL OR person = ?3)",
    )
    .bind(since)
    .bind(bot)
    .bind(person)
    .fetch_one(&app.hub.read)
    .await?;
    Ok(total.unwrap_or(0.0))
}

async fn bot_limits(app: &App, bot: &str) -> anyhow::Result<(Option<f64>, Option<f64>)> {
    let row = sqlx::query("SELECT daily_limit_usd, monthly_limit_usd FROM bots WHERE id = ?").bind(bot).fetch_optional(&app.hub.read).await?;
    Ok(row.map(|r| (r.get::<Option<f64>, _>(0), r.get::<Option<f64>, _>(1))).unwrap_or_default())
}

/// The person's monthly limit, and whether they are the server's owner, who has none.
async fn person_limit(app: &App, person: &str) -> anyhow::Result<(Option<f64>, bool)> {
    let row = sqlx::query("SELECT monthly_limit_usd, role FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    Ok(match row {
        Some(r) => {
            let owner = r.get::<String, _>(1) == "owner";
            (if owner { None } else { r.get::<Option<f64>, _>(0) }, owner)
        }
        None => (None, false),
    })
}

/// The limit a new turn of `chat` would pass, in words for the person, or none.
pub async fn reached(app: &App, chat: &ChatRow) -> anyhow::Result<Option<Text>> {
    let s = settings(app).await?;
    let (_, tz) = zone(app).await?;
    let (day, month) = period_starts(jiff::Timestamp::now(), &tz);
    let over = |key: Key, spent: f64, limit: f64, bot: Option<&str>| {
        let mut values = vec![("spent", dollars(spent)), ("limit", dollars(limit))];
        if let Some(name) = bot {
            values.push(("bot", name.to_owned()));
        }
        Text::with(key, values)
    };
    if let Some(limit) = s.daily_limit_usd {
        let spent = spent(app, day, None, None).await?;
        if spent >= limit {
            return Ok(Some(over(Key::LimitServerDay, spent, limit, None)));
        }
    }
    if let Some(limit) = s.monthly_limit_usd {
        let spent = spent(app, month, None, None).await?;
        if spent >= limit {
            return Ok(Some(over(Key::LimitServerMonth, spent, limit, None)));
        }
    }
    let (bot_day, bot_month) = bot_limits(app, &chat.bot.id).await?;
    let name = chat.bot.name.trim();
    if let Some(limit) = bot_day {
        let spent = spent(app, day, Some(&chat.bot.id), None).await?;
        if spent >= limit {
            return Ok(Some(over(Key::LimitBotDay, spent, limit, Some(name))));
        }
    }
    if let Some(limit) = bot_month {
        let spent = spent(app, month, Some(&chat.bot.id), None).await?;
        if spent >= limit {
            return Ok(Some(over(Key::LimitBotMonth, spent, limit, Some(name))));
        }
    }
    if let (Some(limit), _) = person_limit(app, &chat.owner).await? {
        let spent = spent(app, month, None, Some(&chat.owner)).await?;
        if spent >= limit {
            return Ok(Some(over(Key::LimitPersonMonth, spent, limit, None)));
        }
    }
    Ok(None)
}

/// A bot's limits and what it spent today and this month.
pub async fn of_bot(app: &App, bot: &str) -> anyhow::Result<Limits> {
    let (_, tz) = zone(app).await?;
    let (day, month) = period_starts(jiff::Timestamp::now(), &tz);
    let (daily, monthly) = bot_limits(app, bot).await?;
    Ok(Limits {
        today: Spend { cost_usd: spent(app, day, Some(bot), None).await?, limit_usd: daily },
        month: Spend { cost_usd: spent(app, month, Some(bot), None).await?, limit_usd: monthly },
        turn_limit_usd: crate::turn_limit::of_bot(app, bot).await?,
    })
}

pub async fn set_bot(app: &App, bot: &str, l: SetLimits) -> Result<Limits, crate::api::Failure> {
    let daily = check_limit(l.daily_limit_usd).map_err(crate::api::bad)?;
    let monthly = check_limit(l.monthly_limit_usd).map_err(crate::api::bad)?;
    let turn = check_limit(l.turn_limit_usd).map_err(crate::api::bad)?;
    sqlx::query("UPDATE bots SET daily_limit_usd = ?, monthly_limit_usd = ?, turn_limit_usd = ? WHERE id = ?")
        .bind(daily)
        .bind(monthly)
        .bind(turn)
        .bind(bot)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(of_bot(app, bot).await?)
}

/// A person's monthly limit and what the turns that worked for them spent today and this month.
pub async fn of_person(app: &App, person: &str) -> anyhow::Result<Limits> {
    let (_, tz) = zone(app).await?;
    let (day, month) = period_starts(jiff::Timestamp::now(), &tz);
    let (limit, _) = person_limit(app, person).await?;
    Ok(Limits {
        today: Spend { cost_usd: spent(app, day, None, Some(person)).await?, limit_usd: None },
        month: Spend { cost_usd: spent(app, month, None, Some(person)).await?, limit_usd: limit },
        turn_limit_usd: None,
    })
}

pub async fn set_person(app: &App, person: &str, l: SetLimits) -> Result<Limits, crate::api::Failure> {
    let monthly = check_limit(l.monthly_limit_usd).map_err(crate::api::bad)?;
    let (_, owner) = person_limit(app, person).await?;
    if owner && monthly.is_some() {
        return Err(crate::api::bad(Key::OwnerHasNoLimit));
    }
    let done = sqlx::query("UPDATE people SET monthly_limit_usd = ? WHERE id = ? AND removed_at IS NULL")
        .bind(monthly)
        .bind(person)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(crate::api::bad(Key::NoSuchPersonHere));
    }
    Ok(of_person(app, person).await?)
}

// ---------- the report ----------

#[derive(Default)]
struct TurnSeen {
    bot: String,
    ended_at: i64,
    /// Whether every model of the turn was priced, whether it had any usage at all, and whether that told any tokens.
    priced: bool,
    used: bool,
    counted: bool,
}

fn add_tokens(t: &mut Tokens, r: &sqlx::sqlite::SqliteRow) {
    t.input += r.get::<i64, _>("input_tokens") as u64;
    t.output += r.get::<i64, _>("output_tokens") as u64;
    t.cache_read += r.get::<i64, _>("cache_read_tokens") as u64;
    t.cache_write += r.get::<i64, _>("cache_write_tokens") as u64;
}

/// The local date of a moment in `tz`.
fn date_of(ms: i64, tz: &TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.to_zoned_datetime(tz.clone()).date().to_string()).unwrap_or_default()
}

/// The report for `days` days up to today. `person` is whom it is for; `everyone` lets them see the whole server.
pub async fn report(app: &App, person: &str, everyone: bool, days: u32, bot: Option<&str>) -> anyhow::Result<UsageReport> {
    let (timezone, tz) = zone(app).await?;
    let now = jiff::Timestamp::now();
    let (day, month) = period_starts(now, &tz);
    let today = now.to_zoned_datetime(tz.clone()).date();
    let first = today.checked_sub(jiff::Span::new().days(days.saturating_sub(1) as i64)).unwrap_or(today);
    let since = first.to_zoned_datetime(tz.clone()).map(|z| z.timestamp().as_millisecond()).unwrap_or(day - (days as i64 - 1) * DAY_MS);
    let only = (!everyone).then_some(person);

    let mut turns: HashMap<String, TurnSeen> = HashMap::new();
    let rows = sqlx::query(
        "SELECT t.id, t.bot, t.ended_at FROM turns t JOIN chats c ON c.id = t.chat
         WHERE t.ended_at >= ?1 AND t.status != 'running' AND (?2 IS NULL OR c.owner = ?2) AND (?3 IS NULL OR t.bot = ?3)",
    )
    .bind(since)
    .bind(only)
    .bind(bot)
    .fetch_all(&app.hub.read)
    .await?;
    for r in &rows {
        turns.insert(r.get(0), TurnSeen { bot: r.get(1), ended_at: r.get(2), priced: true, used: false, counted: false });
    }

    let mut total = UsageTotal::default();
    let mut bots: HashMap<String, BotUsage> = HashMap::new();
    let mut models: HashMap<(String, String), (ModelUse, std::collections::HashSet<String>)> = HashMap::new();
    let mut daily: HashMap<String, DayUsage> = HashMap::new();
    let usage = sqlx::query(
        "SELECT turn, model, bot, engine, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, at
         FROM turn_usage WHERE at >= ?1 AND (?2 IS NULL OR person = ?2) AND (?3 IS NULL OR bot = ?3)",
    )
    .bind(since)
    .bind(only)
    .bind(bot)
    .fetch_all(&app.hub.read)
    .await?;
    for r in &usage {
        let turn: String = r.get("turn");
        let cost: Option<f64> = r.get("cost_usd");
        let at: i64 = r.get("at");
        let bot_id: String = r.get("bot");
        // Usage of a turn that ended before the report's first day, or is still open, has no turn row here.
        let seen = turns.entry(turn.clone()).or_insert_with(|| TurnSeen { bot: bot_id.clone(), ended_at: at, priced: true, used: false, counted: false });
        seen.used = true;
        seen.counted |= ["input_tokens", "output_tokens", "cache_read_tokens", "cache_write_tokens"].iter().any(|c| r.get::<i64, _>(*c) > 0);
        seen.priced &= cost.is_some();
        let c = cost.unwrap_or(0.0);
        total.cost_usd += c;
        add_tokens(&mut total.tokens, r);
        bots.entry(bot_id.clone()).or_insert_with(|| BotUsage { bot: bot_id.clone(), ..Default::default() }).cost_usd += c;
        daily.entry(date_of(at, &tz)).or_default().cost_usd += c;
        let key = (r.get::<String, _>("engine"), r.get::<String, _>("model"));
        let (m, seen_turns) = models.entry(key.clone()).or_insert_with(|| {
            (ModelUse { engine: key.0.clone(), model: key.1.clone(), ..Default::default() }, Default::default())
        });
        m.cost_usd += c;
        add_tokens(&mut m.tokens, r);
        if seen_turns.insert(turn) {
            m.turns += 1;
        }
        if cost.is_none() {
            m.unpriced += 1;
        }
    }
    for t in turns.values() {
        let unpriced = !(t.used && t.priced);
        total.turns += 1;
        total.unpriced += unpriced as u32;
        total.no_tokens += (unpriced && !t.counted) as u32;
        let b = bots.entry(t.bot.clone()).or_insert_with(|| BotUsage { bot: t.bot.clone(), ..Default::default() });
        b.turns += 1;
        b.unpriced += unpriced as u32;
        daily.entry(date_of(t.ended_at, &tz)).or_default().turns += 1;
    }

    let mut bots: Vec<BotUsage> = bots.into_values().collect();
    bots.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.turns.cmp(&a.turns)).then(a.bot.cmp(&b.bot)));
    let mut models: Vec<ModelUse> = models.into_values().map(|(m, _)| m).collect();
    models.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.turns.cmp(&a.turns)).then(a.model.cmp(&b.model)));
    let mut days_out = vec![];
    let mut d = first;
    while d <= today {
        let date = d.to_string();
        let found = daily.remove(&date).unwrap_or_default();
        days_out.push(DayUsage { date, cost_usd: found.cost_usd, turns: found.turns });
        d = match d.tomorrow() {
            Ok(next) => next,
            Err(_) => break,
        };
    }

    let (today_spend, month_spend, people, plans) = if everyone {
        let s = settings(app).await?;
        let mut people = vec![];
        for p in crate::access::people(app).await? {
            let (limit, _) = person_limit(app, &p.id).await?;
            people.push(PersonUsage { month_usd: spent(app, month, None, Some(&p.id)).await?, monthly_limit_usd: limit, person: p.id });
        }
        (
            Spend { cost_usd: spent(app, day, None, None).await?, limit_usd: s.daily_limit_usd },
            Spend { cost_usd: spent(app, month, None, None).await?, limit_usd: s.monthly_limit_usd },
            people,
            Some(crate::plan_value::since(app, month, s.plans_monthly_usd).await?),
        )
    } else {
        let own = of_person(app, person).await?;
        (own.today, own.month, vec![], None)
    };

    let mut skills: HashMap<String, (protocol::SkillUse, std::collections::HashSet<String>)> = HashMap::new();
    let loads = sqlx::query("SELECT skill, bot, tokens FROM skill_loads WHERE at >= ?1 AND (?2 IS NULL OR person = ?2) AND (?3 IS NULL OR bot = ?3)")
        .bind(since)
        .bind(only)
        .bind(bot)
        .fetch_all(&app.hub.read)
        .await?;
    for r in &loads {
        let name: String = r.get(0);
        let (u, bots_of) = skills.entry(name.clone()).or_insert_with(|| (protocol::SkillUse { skill: name, ..Default::default() }, Default::default()));
        u.loads += 1;
        u.tokens += r.get::<Option<i64>, _>(2).unwrap_or(0).max(0) as u64;
        bots_of.insert(r.get::<String, _>(1));
    }
    let mut skills: Vec<protocol::SkillUse> = skills.into_values().map(|(mut u, b)| {
        u.bots = b.len() as u32;
        u
    }).collect();
    skills.sort_by(|a, b| b.loads.cmp(&a.loads).then(b.tokens.cmp(&a.tokens)).then(a.skill.cmp(&b.skill)));

    Ok(UsageReport {
        days,
        timezone,
        everyone,
        total,
        bots,
        models,
        daily: days_out,
        people,
        today: today_spend,
        month: month_spend,
        skills,
        routines: crate::usage_routines::by_routine(app, only, bot, since).await?,
        plans,
    })
}

/// What the person's turns cost since `since`, in all and by bot.
pub async fn person_costs(app: &App, person: &str, since: i64) -> anyhow::Result<(f64, HashMap<String, f64>)> {
    let rows = sqlx::query("SELECT bot, SUM(cost_usd) FROM turn_usage WHERE person = ? AND at >= ? GROUP BY bot")
        .bind(person)
        .bind(since)
        .fetch_all(&app.hub.read)
        .await?;
    let by_bot: HashMap<String, f64> = rows.iter().map(|r| (r.get::<String, _>(0), r.get::<Option<f64>, _>(1).unwrap_or(0.0))).collect();
    // Nothing summed is -0.0, which the apps would write as "-$0.00".
    Ok((by_bot.values().fold(0.0, |all, cost| all + cost), by_bot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_kept_to_the_cent_and_zero_is_none() {
        assert_eq!(check_limit(Some(12.345)).unwrap(), Some(12.35));
        assert_eq!(check_limit(Some(0.0)).unwrap(), None);
        assert_eq!(check_limit(Some(0.004)).unwrap(), Some(0.01));
        assert_eq!(check_limit(None).unwrap(), None);
        assert!(check_limit(Some(-1.0)).is_err());
        assert!(check_limit(Some(f64::NAN)).is_err());
        assert!(check_limit(Some(MAX_LIMIT_USD + 1.0)).is_err());
    }

    #[test]
    fn days_and_months_begin_at_local_midnight() {
        let tz = TimeZone::get("Europe/Istanbul").unwrap();
        // 5 December 2026, 01:30 in Istanbul (UTC+3) is 4 December 22:30 UTC.
        let now: jiff::Timestamp = "2026-12-04T22:30:00Z".parse().unwrap();
        let (day, month) = period_starts(now, &tz);
        assert_eq!(jiff::Timestamp::from_millisecond(day).unwrap().to_string(), "2026-12-04T21:00:00Z");
        assert_eq!(jiff::Timestamp::from_millisecond(month).unwrap().to_string(), "2026-11-30T21:00:00Z");
        assert_eq!(date_of(now.as_millisecond(), &tz), "2026-12-05");
    }

    #[test]
    fn amounts_are_written_in_dollars_and_cents() {
        assert_eq!(dollars(1.5), "$1.50");
        assert_eq!(dollars(0.004), "$0.00");
    }
}
