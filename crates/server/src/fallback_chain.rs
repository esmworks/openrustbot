//! The bot's own list of where a turn goes when none of its accounts can answer it: another model, another account or
//! another engine, in the order its owner chose, and after them the server's fallback model (`fallback`). A bot with no
//! list has the server's fallback alone, as ever.
//!
//! Only a turn that took no step gets here (`turn_trouble::decide`), and one that takes a step on a target ends there.
//! The list is walked once, forwards, and nothing the turn ran on already is run again, so it always ends. Each target
//! runs in a session of its own with its engine's own login for the account: no login goes from one to another. What
//! holds a bot, its approvals and the steps that need two people's yes, holds it on every engine, and one that cannot
//! be held so does not run (`runner_agent`); the next target is tried then.

use crate::App;
use crate::api::{Body, Failure, bad, body, own_bot, who_is};
use crate::hub::ChatRow;
use crate::runner::{McpKey, Plan, make_driver_with};
use crate::turn_trouble::{Attempt, Recovery, Resting, reason, recover, rest_key, say};
use axum::Json;
use axum::extract::{Path, State};
use engine::trouble::Kind;
use engine::{Driver, End, Event};
use i18n::{Key, Text};
use protocol::plan::own_account;
use protocol::{DEFAULT_ACCOUNT, FALLBACKS_MAX, FallbackTarget, Fallbacks, Person};
use std::sync::Arc;

pub(crate) async fn of(app: &App, bot: &str) -> anyhow::Result<Vec<FallbackTarget>> {
    let kept: Option<String> = sqlx::query_scalar("SELECT targets FROM bot_fallbacks WHERE bot = ?").bind(bot).fetch_optional(&app.hub.read).await?;
    Ok(kept.map(|t| serde_json::from_str(&t)).transpose()?.unwrap_or_default())
}

/// [`of`], and none when the list cannot be read: the server's fallback is still there.
async fn list(app: &App, bot: &str) -> Vec<FallbackTarget> {
    of(app, bot).await.unwrap_or_else(|e| {
        tracing::error!(bot, "cannot read where a bot's turns go on: {e:#}");
        vec![]
    })
}

/// What the turn would go on on first, by a name of its own; none without a fallback of any kind.
pub(crate) async fn first(app: &App, chat: &ChatRow, failed: &str) -> Option<String> {
    if let Some(t) = list(app, &chat.bot.id).await.first() {
        return Some(key(&t.engine, t.account.as_deref(), t.model.as_deref()));
    }
    crate::usage::setting(app, "fallback_model").await.ok().flatten().map(|f| f.trim().to_owned()).filter(|f| f != failed)
}

/// How far a turn is along the list.
#[derive(Debug, Default)]
pub struct Walk {
    next: usize,
    /// The server's fallback model has been tried.
    server: bool,
    /// What the turn ran on, each as [`key`] has it.
    tried: Vec<String>,
    /// What it runs on now, and what the chat calls it.
    pub(crate) on: Option<FallbackTarget>,
    pub(crate) name: String,
    /// The target's agent did not start, so whatever it said, the next may.
    unstarted: bool,
}

fn key(engine: &str, account: Option<&str>, model: Option<&str>) -> String {
    format!("{engine}\n{}\n{}", account.unwrap_or_default(), model.unwrap_or_default())
}

/// What rests when `model` alone met a limit on `account`, for the engines that limit models apart.
pub(crate) fn model_key(account: &str, model: Option<&str>) -> String {
    format!("{account}\n{}", model.unwrap_or_default())
}

/// Whether `target`'s account is known not to answer its model now. An account rests as a whole, but some engines limit
/// models apart: another model than `failed` on the same account is held to rest only when it met a limit itself or
/// the plan says a window of every model is full (`whole`).
fn rests(resting: &Resting, engine: &str, account: &str, model: Option<&str>, failed: Option<&str>, whole: bool, now: i64) -> bool {
    resting.is_resting(&rest_key(engine, account, model), now) && (model == failed || whole || resting.is_resting(&model_key(account, model), now))
}

fn account_rests(app: &App, chat: &ChatRow, t: &FallbackTarget, account: &str, failed: Option<&str>, now: i64) -> bool {
    let failed = if t.engine == chat.engine { failed } else { t.model.as_deref() };
    let whole = crate::turn_trouble::full_until(app, &t.engine, account, t.model.as_deref(), now).is_some();
    rests(&app.runners.resting, &t.engine, account, t.model.as_deref(), failed, whole, now)
}

/// The accounts a target may run on, in the order they are tried; the server's own sign-in goes by its engine's name.
/// The bad news is why there is none.
async fn accounts(app: &App, t: &FallbackTarget) -> Result<Vec<Option<String>>, Key> {
    let Some(own) = own_account(&t.engine) else { return Ok(vec![None]) };
    let added = crate::ai_accounts::list(app).await.unwrap_or_default().into_iter().filter(|a| a.kind == t.engine);
    let mut out = vec![];
    let wants = |id: &str| t.account.as_deref().is_none_or(|a| a == id);
    // Claude's and OpenCode's own sign-in may be a key given to the server, which no look at a login finds.
    if wants(DEFAULT_ACCOUNT) && (matches!(t.engine.as_str(), "claude" | "opencode") || crate::subscriptions::is_signed_in(app, &t.engine, None).await) {
        out.push(Some(own.to_owned()));
    }
    let mut known = t.account.as_deref().is_none_or(|a| a == DEFAULT_ACCOUNT);
    for a in added.filter(|a| wants(&a.id)) {
        known = true;
        let ready = if t.engine == "claude" { crate::ai_accounts::credential(app, &a.id).await.is_some() } else { crate::subscriptions::is_signed_in(app, &t.engine, Some(&a)).await };
        if ready {
            out.push(Some(a.id));
        }
    }
    match (out.is_empty(), known) {
        (false, _) => Ok(out),
        (true, true) => Err(Key::FallbackSignedOut),
        (true, false) => Err(Key::FallbackAccountGone),
    }
}

/// Which of `free` accounts to run on: the first with room its plan tells of, else the first.
fn best(app: &App, t: &FallbackTarget, free: Vec<Option<String>>, now: i64) -> Option<Option<String>> {
    let roomy = |a: &Option<String>| a.as_deref().is_none_or(|a| crate::early_backup::has_room(app, &t.engine, a, t.model.as_deref(), now));
    free.iter().position(roomy).or(Some(0)).and_then(|i| free.into_iter().nth(i))
}

/// What the chat calls a target: its model, or its engine, and the account.
async fn name_of(app: &App, t: &FallbackTarget, account: Option<&str>, locale: i18n::Locale) -> String {
    let engine = match t.engine.as_str() {
        "claude" => "Claude",
        "codex" => "Codex",
        id => engine::agents::spec(id).map_or(id, |s| s.name),
    };
    let what = match &t.model {
        Some(m) if t.engine == "codezal" => m.clone(),
        Some(m) => format!("{engine} {m}"),
        None => engine.to_owned(),
    };
    match account {
        Some(a) => format!("{what} ({})", crate::ai_accounts::label_of(app, a, locale).await),
        None => what,
    }
}

/// `chat` as a run on the target sees it: a new session on its engine, model and account. Nothing of the stored chat
/// changes.
fn row_on(chat: &ChatRow, t: &FallbackTarget, account: Option<String>) -> ChatRow {
    let mut row = crate::fallback::row_for(chat, t.model.as_deref().unwrap_or_default());
    row.engine.clone_from(&t.engine);
    row.bot.engine = Some(t.engine.clone());
    row.bot.model.clone_from(&t.model);
    row.bot.account = account;
    // An engine's words for how much a model thinks are its own.
    if t.engine != chat.engine {
        row.bot.effort = None;
    }
    row
}

pub(crate) enum Next {
    Run(Recovery),
    /// The server's fallback model cannot run, and why.
    Unavailable(String),
    Nothing,
}

/// The next place the turn goes on, after `failed`, the model of the chat's own run. An outage goes past the list, as
/// it passes by itself (`outage_retry`).
pub(crate) async fn next(app: &App, chat: &ChatRow, a: &mut Attempt, kind: Kind, failed: &str) -> Next {
    let now = crate::now_ms();
    let locale = app.locale_of(&chat.owner);
    let own = Some(failed).filter(|m| !m.is_empty());
    if a.walk.tried.is_empty() {
        a.walk.tried = a.tried.iter().map(|on| key(&chat.engine, Some(on), own)).collect();
        a.walk.tried.push(key(&chat.engine, None, own));
    }
    let targets = if kind == Kind::Network { vec![] } else { list(app, &chat.bot.id).await };
    while let Some(t) = targets.get(a.walk.next) {
        a.walk.next += 1;
        let skipped = match accounts(app, t).await {
            Err(why) => Some(Text::from(why).render(locale)),
            Ok(all) => {
                let free = all
                    .into_iter()
                    .filter(|on| !a.walk.tried.contains(&key(&t.engine, on.as_deref(), t.model.as_deref())))
                    .filter(|on| on.as_deref().is_none_or(|on| !account_rests(app, chat, t, on, own, now)))
                    .collect();
                let Some(account) = best(app, t, free, now) else { continue };
                a.walk.tried.push(key(&t.engine, account.as_deref(), t.model.as_deref()));
                let row = row_on(chat, t, account.clone());
                let no_key = if t.engine == "codezal" { crate::runner::codezal_provider(app, &row, t.model.as_deref().unwrap_or_default()).await.err() } else { None };
                if no_key.is_none() {
                    let name = name_of(app, t, account.as_deref(), locale).await;
                    a.current.clone_from(&account);
                    a.walk.on = Some(FallbackTarget { account, ..t.clone() });
                    let text = crate::fallback::told(app, chat, &a.plain, a.person).await;
                    return Next::Run(on_its_way(a, row, text, name, kind, locale));
                }
                no_key
            }
        };
        if let Some(why) = skipped {
            let name = name_of(app, t, t.account.as_deref(), locale).await;
            say(app, chat, &Text::with(Key::FallbackSkipped, [("model", name), ("why", why)]).render(locale)).await;
        }
    }
    let server = crate::usage::setting(app, "fallback_model").await.ok().flatten().map(|f| f.trim().to_owned()).filter(|f| !f.is_empty() && f != failed);
    let Some(model) = server.filter(|m| !a.walk.server && !a.walk.tried.contains(&key("codezal", None, Some(m)))) else { return Next::Nothing };
    a.walk.server = true;
    match crate::fallback::prepare(app, chat, &model, &a.plain, a.person).await {
        Ok((row, text)) => {
            a.current = None;
            a.walk.on = None;
            Next::Run(on_its_way(a, row, text, model, kind, locale))
        }
        Err(why) => Next::Unavailable(Text::with(Key::FallbackUnavailable, [("model", model), ("why", why)]).render(i18n::Locale::En)),
    }
}

fn on_its_way(a: &mut Attempt, row: ChatRow, text: String, name: String, kind: Kind, locale: i18n::Locale) -> Recovery {
    a.fell_back = true;
    // The chat is told once the run has started, so a line never says an answer came from a model that did not run.
    let line = Text::with(Key::FallbackUsed, [("model", name.clone()), ("reason", reason(kind, locale))]).render(locale);
    a.walk.name = name;
    a.walk.unstarted = false;
    Recovery::Fallback { row: Box::new(row), text, line }
}

/// Whether a turn that failed on a target may go on to the next.
pub(crate) fn goes_on(a: &Attempt, kind: Kind) -> bool {
    !a.stopped && !a.acted && (a.walk.unstarted || kind.allows_fallback())
}

/// Starts the run `recovery` says, on to the next target when its agent does not start. The chat's own agent waits in
/// `parked` meanwhile. Gives the turn's end when nothing could start.
#[allow(clippy::too_many_arguments, reason = "the runner's own places, each filled here")]
pub(crate) async fn start<'a>(
    app: &'a App,
    chat: &ChatRow,
    a: &mut Attempt,
    mut recovery: Recovery,
    driver: &mut Driver,
    parked: &mut Option<Driver>,
    key: &mut Option<McpKey<'a>>,
    on: &mut Option<ChatRow>,
) -> Option<Event> {
    let mut last = String::new();
    loop {
        let (row, text, line) = match recovery {
            Recovery::Fallback { row, text, line } => (row, text, line),
            Recovery::Failed(text) => return Some(Event::Ended(End::Failed(text))),
            _ => return Some(Event::Ended(End::Failed(last))),
        };
        let plan = Plan { model: row.bot.model.clone(), account: row.bot.account.clone(), private_sub: Some(crate::fallback::PRIVATE_SUB), ..Plan::default() };
        let (made, its_key) = make_driver_with(app, &row, &plan).await;
        let mut gone = std::mem::replace(driver, made);
        if parked.is_some() {
            // A run's session, or a target's, gives way; the chat's own agent stays parked.
            gone.close().await;
        } else {
            *parked = Some(gone);
        }
        *key = its_key;
        *on = Some(*row);
        driver.set_person(a.person);
        match driver.start_turn(&text).await {
            Ok(()) => {
                say(app, chat, &line).await;
                return None;
            }
            Err(e) => {
                last = format!("{e:#}");
                a.walk.unstarted = true;
                recovery = recover(app, chat, a, &last, false, "").await;
            }
        }
    }
}

/// When the first of the list's targets may answer, `now` when one may already; none without one that can.
pub(crate) async fn free_at(app: &App, chat: &ChatRow, now: i64) -> Option<i64> {
    let own = crate::routine_model::for_limits(app, chat).await;
    let mut first: Option<i64> = None;
    for t in list(app, &chat.bot.id).await {
        for on in accounts(app, &t).await.unwrap_or_default() {
            let at = match on.as_deref() {
                Some(on) if account_rests(app, chat, &t, on, own.as_deref(), now) => app.runners.resting.until(&rest_key(&t.engine, on, t.model.as_deref()), now).unwrap_or(now),
                _ => now,
            };
            first = Some(first.map_or(at, |f| f.min(at)));
        }
    }
    first
}

/// Whether there is such an engine here, and it takes such a model.
pub(crate) fn runs(engine: &str, model: Option<&str>) -> bool {
    let known = own_account(engine).is_some() || engine == "codezal" || engine::agents::spec(engine).is_some();
    known
        && match model {
            Some(m) => crate::routine_model::suits(engine, m) && crate::routine_model::checked(engine, Some(m), 1).is_ok(),
            None => engine != "codezal",
        }
}

async fn cleaned(app: &App, me: &Person, list: Vec<FallbackTarget>) -> Result<Vec<FallbackTarget>, Failure> {
    let added = crate::ai_accounts::list(app).await?;
    let word = |w: Option<String>| w.map(|w| w.trim().to_owned()).filter(|w| !w.is_empty());
    let mut out: Vec<FallbackTarget> = vec![];
    for t in list {
        let t = FallbackTarget { engine: t.engine.trim().to_owned(), model: word(t.model), account: word(t.account) };
        if !runs(&t.engine, t.model.as_deref()) {
            return Err(bad(Key::FallbackTargetModel));
        }
        let account_fits = t.account.as_ref().is_none_or(|a| own_account(&t.engine).is_some() && (a == DEFAULT_ACCOUNT || added.iter().any(|x| x.id == *a && x.kind == t.engine)));
        if !account_fits {
            return Err(bad(Key::BotAccountsUnknown));
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.len() > FALLBACKS_MAX {
        return Err(bad(Text::with(Key::FallbackTargetsMax, [("max", FALLBACKS_MAX.to_string())])));
    }
    tracing::debug!(person = me.id, targets = out.len(), "a bot's fallbacks were set");
    Ok(out)
}

async fn read(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<Fallbacks>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    Ok(Json(Fallbacks { targets: of(&app, &bot.id).await? }))
}

async fn write(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<Fallbacks>) -> Result<Json<Fallbacks>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let targets = cleaned(&app, &me, body(b)?.targets).await?;
    if targets != of(&app, &bot.id).await? {
        let text = serde_json::to_string(&targets).map_err(anyhow::Error::from)?;
        sqlx::query("INSERT OR REPLACE INTO bot_fallbacks (bot, targets) VALUES (?, ?)").bind(&bot.id).bind(text).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
        crate::access_log::record(&app, Some(&who_is(&me)), "bot.fallbacks", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(Json(Fallbacks { targets }))
}

pub fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/bots/{bot}/fallbacks", axum::routing::get(read).put(write))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_model_on_a_resting_account_is_tried_until_it_or_the_whole_account_is_full() {
        let resting = Resting::default();
        let rests = |model: Option<&str>, whole: bool| rests(&resting, "antigravity", "a", model, Some("pro"), whole, 1_000);
        assert!(!rests(Some("pro"), false), "nothing rests");
        resting.rest("a", 9_000);
        assert!(rests(Some("pro"), false), "the model that met the limit");
        assert!(!rests(Some("flash"), false), "another of the engine's groups");
        assert!(rests(Some("flash"), true), "a window of every model is full");
        resting.rest_guessed(&model_key("a", Some("flash")), 9_000);
        assert!(rests(Some("flash"), false), "it met its own limit");
    }

    #[test]
    fn a_turn_goes_on_only_while_it_took_no_step() {
        let mut a = Attempt::new("hi", "hi", true, None);
        assert!(goes_on(&a, Kind::Limit) && !goes_on(&a, Kind::Other));
        a.walk.unstarted = true;
        assert!(goes_on(&a, Kind::Other), "an agent that does not start did nothing");
        a.acted = true;
        assert!(!goes_on(&a, Kind::Limit));
    }

    #[test]
    fn a_run_on_a_target_is_on_its_engine_model_and_account_alone() {
        let bot = protocol::Bot { id: "b".into(), effort: Some("max".into()), backup_accounts: vec!["x".into()], approval: Some("ask".into()), ..Default::default() };
        let chat = ChatRow { id: "c".into(), owner: "p".into(), bot, engine: "claude".into(), session_id: "s".into(), session_started: true, archived: false, handoff: false, group: false, guest: None, worktree: None };
        let t = FallbackTarget { engine: "opencode".into(), model: Some("opencode-go/kimi".into()), account: None };
        let row = row_on(&chat, &t, Some("o1".into()));
        assert_eq!((row.engine.as_str(), row.bot.model.as_deref(), row.bot.account.as_deref()), ("opencode", Some("opencode-go/kimi"), Some("o1")));
        assert!(row.bot.backup_accounts.is_empty() && row.bot.effort.is_none() && row.session_id != "s" && !row.session_started);
        assert_eq!(row.bot.approval.as_deref(), Some("ask"), "what holds the bot holds it there too");
    }
}
