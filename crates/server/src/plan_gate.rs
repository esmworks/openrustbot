//! A bot's work that nobody asked for just now (a wake: a goal's extra turn, a follow-up or a task coming due;
//! a thread's turn) waits while every account the bot runs on has used [`HOLD`] of a window of its
//! plan or rests at its limit, and goes on by itself once the first of them starts over. The last share of the plan is
//! kept for the person: their own messages always run, and so does what their own act starts (a connection they made,
//! "Save as skill"), sent as `Command::Pressed`. From [`TELL`] used, the bot reads a line with the person's
//! message saying how full the plan is, so it leaves long extra work for later.
//!
//! Not knowing holds nothing: no plan heard (after every restart, until a turn or the apps ask), an engine that tells
//! none, or a window whose time to start over has passed. A held item is kept (`parked_turns`) with when it may go on,
//! and goes on by the clock at the latest; at a start the kept ones are taken up again, a few seconds apart. One the
//! person wrote after is dropped: their own turn took it over. The person is told once a chat when the first item
//! waits, with when it goes on. Each time an account tells its whole plan (it is asked for while work waits,
//! `limit_watch`), the kept items are weighed again, so a larger plan lets them go early.
//!
//! A Codex account on an OpenAI key has no plan, and holds nothing, also not by what the login before it had used. An
//! OpenCode account's plan is its Go subscription, which holds only bots on Go's models. Antigravity's windows are each
//! of a few models, so there only an account that rests at its limit holds.
//!
//! A routine set to skip its times at the limit (`skip_at_limit`) skips them from [`HOLD`] too (`routines::at_limit`);
//! another runs, and a run that meets the limit is taken up again once it resets (`routine_retry`). An answer the
//! agent begins on its own is not held.

use crate::App;
use crate::hub::ChatRow;
use crate::runner::Command;
use crate::turn_info::Marks;
use protocol::plan::{OPENCODE_GO, PlanUsage, own_account};
use std::sync::Arc;
use std::time::Duration;

/// The share of a window used from which work nobody asked for waits.
pub const HOLD: f64 = 0.95;
/// The share used from which the bot is told how full its plan is.
pub const TELL: f64 = 0.90;
/// The share from which a window is what a limit just met came from; the plan was heard a little before it was full.
const USED_UP: f64 = 0.98;
/// The windows that hold every model of an account: a model's own weekly window does not hold the others.
pub(crate) const WINDOWS: &[&str] = &["five_hour", "seven_day", "month"];
/// How far apart the items kept over a restart go on.
const APART: i64 = 10_000;

/// When the first account of the chat's bot may take work nobody asked for again, while every one of them is at
/// [`HOLD`] or rests; `None` when one is free or nothing is known.
pub async fn held_until(app: &App, chat: &ChatRow, now: i64) -> Option<i64> {
    until_free(&weighed(app, chat, now).await?, now)
}

/// Until when an account rests, and its plan as last told.
type Weighed = (Option<i64>, Option<PlanUsage>);

/// What is known of each account of the chat's bot; none for an engine whose accounts have no plan.
async fn weighed(app: &App, chat: &ChatRow, now: i64) -> Option<Vec<Weighed>> {
    own_account(&chat.engine)?;
    let model = crate::routine_model::for_limits(app, chat).await;
    let model = model.as_deref();
    let chain = crate::turn_trouble::chain(&chat.engine, &chat.bot);
    Some(chain.iter().map(|a| (app.runners.resting.until(&crate::turn_trouble::rest_key(&chat.engine, a, model), now), plan_of(app, &chat.engine, a, model))).collect())
}

/// Whether a kept item goes on before its time. Nothing known is no room here: after a restart no account rests and no
/// plan is told, though the limit still stands. So the hold must have been `seen` since, or an account's plan show room.
fn goes_early(accounts: &[Weighed], seen: &mut bool, now: i64) -> bool {
    if until_free(accounts, now).is_some() {
        *seen = true;
        return false;
    }
    *seen || accounts.iter().any(|a| a.1.is_some() && until_free(std::slice::from_ref(a), now).is_none())
}

/// [`held_until`] from each account's rest and plan.
fn until_free(accounts: &[Weighed], now: i64) -> Option<i64> {
    let mut first: Option<i64> = None;
    for (rest, plan) in accounts {
        let full = plan.iter().flat_map(|p| &p.windows).filter(|w| WINDOWS.contains(&w.kind.as_str()) && w.used.is_some_and(|u| u >= HOLD)).filter_map(|w| w.resets_at).filter(|t| *t > now).max();
        let busy = rest.filter(|t| *t > now).max(full)?;
        first = Some(first.map_or(busy, |f| f.min(busy)));
    }
    first
}

/// The plan a turn on `model` with `account` of `engine` is paid from, as last told.
pub(crate) fn plan_of(app: &App, engine: &str, account: &str, model: Option<&str>) -> Option<PlanUsage> {
    match engine {
        "claude" => app.plan.of(account),
        "codex" => app.plan.of(account).filter(|_| engine::codex_plan::has_plan(&crate::account_logins::codex(app, account))),
        "opencode" => app.plan.of(account).filter(|_| on_go(model)),
        _ => None,
    }
}

/// Whether OpenCode answers `model` from a Go subscription.
pub(crate) fn on_go(model: Option<&str>) -> bool {
    model.and_then(|m| m.split_once('/')).is_some_and(|(provider, _)| provider == OPENCODE_GO)
}

/// When the used up plan of `account` starts over, for a limit whose message names no time.
pub fn full_until(app: &App, engine: &str, account: &str, model: &str, now: i64) -> Option<i64> {
    let plan = plan_of(app, engine, account, Some(model))?;
    plan.windows.iter().filter(|w| WINDOWS.contains(&w.kind.as_str()) && w.used.is_some_and(|u| u >= USED_UP)).filter_map(|w| w.resets_at).filter(|t| *t > now).max()
}

/// The most used share of the windows of the account the chat's bot starts on, while any is told.
async fn fullest(app: &App, chat: &ChatRow, now: i64) -> Option<(f64, i64)> {
    let model = crate::routine_model::for_limits(app, chat).await;
    let account = crate::early_backup::account(app, &chat.engine, &chat.bot, model.as_deref(), now);
    let plan = plan_of(app, &chat.engine, &account, model.as_deref())?;
    plan.windows
        .iter()
        .filter(|w| WINDOWS.contains(&w.kind.as_str()))
        .filter_map(|w| Some((w.used?, w.resets_at.filter(|t| *t > now)?)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

/// What the bot reads before the person's words: that a script sent them (`asked_words`), and how full its plan is
/// from [`TELL`].
pub async fn aside(app: &App, chat: &ChatRow, by_key: bool) -> String {
    let mut out = crate::asked_words::aside(by_key).to_owned();
    let now = crate::now_ms();
    if let Some((used, resets)) = fullest(app, chat, now).await.filter(|(u, _)| *u >= TELL) {
        out.push_str(&format!(
            "[Your AI plan is {}% used; it starts over in {}. Do what is asked, and leave long extra work for later.]\n\n",
            (used * 100.0).round(),
            span_words((resets - now) / 60_000, i18n::Locale::En)
        ));
    }
    out
}

/// A span of minutes as a person reads it.
pub(crate) fn span_words(minutes: i64, locale: i18n::Locale) -> String {
    let (hour, minute) = if locale == i18n::Locale::Tr { ("sa", "dk") } else { ("h", "min") };
    match minutes.max(1) {
        m if m < 120 => format!("{m} {minute}"),
        m => format!("{} {hour} {} {minute}", m / 60, m % 60),
    }
}

/// Whether a wake (`thread` none) or a thread's turn for `chat` runs now; when its bot's plan holds it, it is kept to
/// go on later and this answers false.
pub async fn lets(app: &App, chat: &ChatRow, prompt: &str, thread: Option<&str>, marks: Marks) -> bool {
    let now = crate::now_ms();
    let Some(until) = held_until(app, chat, now).await else { return true };
    let first: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM parked_turns WHERE chat = ?)").bind(&chat.id).fetch_one(&app.hub.read).await.unwrap_or(true);
    let id: anyhow::Result<i64> = async {
        let mut w = app.hub.writer().await;
        Ok(sqlx::query_scalar("INSERT INTO parked_turns (chat, prompt, thread, asked, shared, parked_at, until) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id")
            .bind(&chat.id)
            .bind(prompt)
            .bind(thread)
            .bind(marks.asked)
            .bind(marks.shared)
            .bind(now)
            .bind(until)
            .fetch_one(&mut *w)
            .await?)
    }
    .await;
    let id = match id {
        Ok(id) => id,
        // Not kept, it runs now rather than being lost.
        Err(e) => {
            tracing::warn!(chat = chat.id, "cannot keep work the plan holds: {e:#}");
            return true;
        }
    };
    if first {
        let locale = app.locale_of(&chat.owner);
        let line = i18n::Text::with(i18n::Key::PlanHoldsWork, [("bot", chat.bot.name.trim().to_owned()), ("when", span_words((until - now) / 60_000, locale))]);
        if let Err(e) = app.hub.add_system_message(&chat.id, &line.render(locale)).await {
            tracing::warn!(chat = chat.id, "cannot tell that the plan holds work: {e:#}");
        }
    }
    if let Some(app) = app.runners.app() {
        tokio::spawn(go_on(app, id, until, true));
    }
    false
}

/// Sends a kept item to its chat again at `at`, or as soon as its bot's plan has room; it is held once more if the
/// plan still holds it there. `seen` when the hold was weighed since the server started ([`goes_early`]).
async fn go_on(app: Arc<App>, id: i64, at: i64, mut seen: bool) {
    let mut told = app.plan.told.subscribe();
    let clock = tokio::time::sleep(Duration::from_millis(u64::try_from(at - crate::now_ms()).unwrap_or(0)));
    tokio::pin!(clock);
    loop {
        tokio::select! {
            () = &mut clock => break,
            changed = told.changed() => {
                if changed.is_err() || has_room(&app, id, &mut seen).await {
                    break;
                }
            }
        }
    }
    if let Err(e) = send_again(&app, id).await {
        tracing::warn!(id, "cannot take up work the plan held: {e:#}");
    }
}

/// Whether nothing holds the kept item `id` any more; also when it is gone, as nothing is left to wait for.
async fn has_room(app: &App, id: i64, seen: &mut bool) -> bool {
    let chat: Result<Option<String>, _> = sqlx::query_scalar("SELECT chat FROM parked_turns WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await;
    match chat {
        Ok(Some(chat)) => match app.hub.chat(&chat).await {
            Ok(Some(chat)) => {
                let now = crate::now_ms();
                weighed(app, &chat, now).await.is_none_or(|accounts| goes_early(&accounts, seen, now))
            }
            Ok(None) => true,
            Err(_) => false,
        },
        Ok(None) => true,
        Err(_) => false,
    }
}

async fn send_again(app: &App, id: i64) -> anyhow::Result<()> {
    let row: Option<(String, String, Option<String>, bool, bool, i64)> = {
        let mut w = app.hub.writer().await;
        sqlx::query_as("DELETE FROM parked_turns WHERE id = ? RETURNING chat, prompt, thread, asked, shared, parked_at").bind(id).fetch_optional(&mut *w).await?
    };
    let Some((chat, prompt, thread, asked, shared, parked_at)) = row else { return Ok(()) };
    let kept = crate::asked_words::not_sent_by_key_sql();
    let wrote: bool = sqlx::query_scalar(&format!("SELECT EXISTS (SELECT 1 FROM messages WHERE chat = ? AND author_kind = 'person' AND created_at > ? AND {kept})"))
        .bind(&chat)
        .bind(parked_at)
        .fetch_one(&app.hub.read)
        .await?;
    let Some(row) = app.hub.chat(&chat).await? else { return Ok(()) };
    if wrote {
        return Ok(());
    }
    let marks = Marks { asked, shared };
    let command = match thread {
        Some(thread) => Command::Thread { prompt, thread, marks },
        None => Command::Wake { prompt, marks },
    };
    app.runners.send(&row, command).await;
    Ok(())
}

/// Takes up the items kept over a restart, each at its time and a few seconds apart.
pub async fn rearm(app: Arc<App>) {
    let rows: Vec<(i64, i64)> = match sqlx::query_as("SELECT id, until FROM parked_turns ORDER BY until, id").fetch_all(&app.hub.read).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!("cannot read the work the plan held: {e:#}");
            return;
        }
    };
    let now = crate::now_ms();
    for (n, (id, until)) in (0_i64..).zip(rows) {
        tokio::spawn(go_on(app.clone(), id, until.max(now + n * APART), false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::plan::{PlanUsage, PlanWindow};

    fn plan(kind: &str, used: f64, resets_at: i64) -> Option<PlanUsage> {
        Some(PlanUsage { windows: vec![PlanWindow { kind: kind.into(), label: None, used: Some(used), resets_at: Some(resets_at) }], at: 0, unread: None })
    }

    #[test]
    fn work_waits_only_while_every_account_is_full_or_rests() {
        let now = 1_000;
        assert_eq!(until_free(&[(None, None)], now), None, "nothing known holds nothing");
        assert_eq!(until_free(&[(None, plan("five_hour", 0.96, 5_000))], now), Some(5_000));
        assert_eq!(until_free(&[(None, plan("five_hour", 0.94, 5_000))], now), None, "below the share");
        assert_eq!(until_free(&[(None, plan("five_hour", 0.99, 500))], now), None, "a window already started over");
        assert_eq!(until_free(&[(None, plan("seven_day_opus", 0.99, 5_000))], now), None, "a model's own window");
        assert_eq!(until_free(&[(None, plan("five_hour", 0.99, 5_000)), (None, None)], now), None, "a backup account is free");
        assert_eq!(until_free(&[(None, plan("five_hour", 0.99, 5_000)), (Some(3_000), None)], now), Some(3_000), "the first to come back");
        assert_eq!(until_free(&[(Some(9_000), plan("five_hour", 0.99, 5_000))], now), Some(9_000), "both must be over");
    }

    #[test]
    fn after_a_restart_kept_work_waits_until_its_own_account_shows_room() {
        let now = 1_000;
        let mut seen = false;
        // Another account told its plan; of this one nothing is known yet.
        assert!(!goes_early(&[(None, None)], &mut seen, now) && !seen);
        assert!(goes_early(&[(None, plan("five_hour", 0.3, 5_000))], &mut seen, now), "its plan shows room");
        assert!(!goes_early(&[(None, plan("five_hour", 0.99, 5_000))], &mut seen, now) && seen);
        assert!(goes_early(&[(None, None)], &mut seen, now), "the hold that was seen is over");
    }

    #[test]
    fn a_span_reads_in_minutes_or_hours() {
        assert_eq!(span_words(0, i18n::Locale::En), "1 min");
        assert_eq!(span_words(45, i18n::Locale::Tr), "45 dk");
        assert_eq!(span_words(185, i18n::Locale::Tr), "3 sa 5 dk");
    }
}
