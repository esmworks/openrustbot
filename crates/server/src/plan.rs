//! How much of each AI account's usage limits is used, and of each person's OpenCode Go key, kept in memory and sent to
//! the apps as `plan`.
//!
//! Every account the bots run on (the server's own sign-ins, by `protocol::plan::own_account`, and those added beside
//! them, by their ids) has its own plan. Every Claude turn tells its account's five-hour and weekly windows as it goes; the CLI is asked, as that
//! account, at most once every few minutes: when an app connects (the sign-in) and after a turn on the account ends.
//! Only the CLI tells a model's own weekly window. An Antigravity turn tells nothing of its limits, so its CLI is
//! asked the same way, and OpenCode for an account's Go subscription. A Codex turn tells its account's limits as they
//! change, and the app-server is asked the same way. OpenCode Go answers its own usage address with the person's
//! key; that plan is the person's alone and is sent to them only. Nothing is stored: after a restart it is asked again.
//!
//! When a question fails the apps are told the kind of the failure beside the windows last heard, as a plan that is not
//! shown reads like one that is not used. The error itself stays in the log: it may name the server's folders, and most
//! plans go to everyone. An account that answers with no plan is not a failure and nothing is said of it.

use crate::{App, EngineChoice};
use protocol::plan::{PlanUsage, PlanWindow};
use engine::plan::Unread;
use serde_json::Value;
use protocol::{DEFAULT_ACCOUNT, ServerMsg};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long the CLI's answer stands before it is asked again. A running chat keeps the five-hour and weekly windows
/// newer on its own in between.
const ASK_EVERY: Duration = Duration::from_secs(5 * 60);
/// How long an account that cannot say (an API key has no plan) is left before it is asked again.
const ASK_QUIET: Duration = Duration::from_secs(60 * 60);

/// Takes what an event of a turn of `row` tells of the plan of `account`, the one the turn runs on: its windows, and at
/// the turn's end that the rest of the plan is to be asked for, as a turn tells only part of it.
pub(crate) async fn heard(app: &App, row: &crate::hub::ChatRow, account: Option<&str>, event: &engine::Event) {
    // The turn may have ended on the fallback model, which runs on none of the bot's accounts.
    let account = account.filter(|_| protocol::plan::own_account(&row.engine).is_some());
    match (event, account) {
        (engine::Event::Plan(windows), Some(account)) => app.plan.take(app, account, windows.clone(), false),
        (engine::Event::Ended(_), Some(account)) => app.plan.refresh_on(app, &row.engine, account, Some(&row.id)).await,
        // The bot runs on its owner's key, so that is whose plan moved.
        (engine::Event::Ended(_), None) if row.engine == "codezal" && row.bot.model.as_deref().is_some_and(|m| m.starts_with("opencode-go/")) => {
            app.plan.refresh_opencode_go(app, row.bot.owner.as_deref().unwrap_or(&row.owner));
        }
        _ => {}
    }
}

#[derive(Default)]
pub struct Plan {
    accounts: Mutex<HashMap<String, Account>>,
    /// How many questions were asked, which numbers them.
    questions: AtomicU64,
    /// Moves on each time an account told its whole plan, for what waits until one has room (`plan_gate`).
    pub(crate) told: tokio::sync::watch::Sender<u64>,
}

#[derive(Default)]
struct Account {
    usage: Option<PlanUsage>,
    /// Why the last question failed ([`PlanUsage::unread`]); kept apart from `usage`, which says that there is a plan.
    unread: Option<&'static str>,
    /// When the CLI may be asked again, so a quiet server does not ask on every turn.
    next_ask: Option<Instant>,
    /// The number of the question under way. Another one, or none, stands here once the login it was asked of was
    /// signed out or replaced: its answer is then about an account that is no longer this one.
    asking: Option<u64>,
}

impl Account {
    /// Takes windows the account told, all of them when `whole`: what the apps are then to be told, if it is new, and
    /// the plan as it is now.
    fn hear(&mut self, windows: Vec<engine::plan::PlanWindow>, whole: bool) -> (Option<PlanUsage>, PlanUsage) {
        let windows = windows
            .into_iter()
            .map(|w| PlanWindow { kind: w.kind, label: w.label, used: w.used, resets_at: w.resets_at })
            .collect();
        let mut usage = self.usage.take().unwrap_or_default();
        let before = usage.windows.clone();
        if whole {
            usage.take_whole(windows, crate::now_ms());
        } else {
            usage.take(windows, crate::now_ms());
        }
        // Taken by itself: beside the windows' own change it would be left standing.
        let was_unread = self.unread.take().is_some();
        let changed = was_unread || usage.windows != before;
        self.usage = Some(usage.clone());
        // A turn tells the same windows many times; the apps hear only a change.
        (changed.then(|| usage.clone()), usage)
    }

    /// The account told no windows: `unread` says why, or is `None` when it has no plan or cannot be asked. What the
    /// apps are then to be told, if it is new.
    fn miss(&mut self, unread: Option<&'static str>) -> Option<PlanUsage> {
        let changed = self.unread != unread;
        self.unread = unread;
        changed.then(|| self.told().unwrap_or_default())
    }

    /// What the apps are told of the account; `None` when nothing is known of a plan.
    fn told(&self) -> Option<PlanUsage> {
        if self.usage.is_none() && self.unread.is_none() {
            return None;
        }
        Some(PlanUsage { unread: self.unread.map(str::to_owned), ..self.usage.clone().unwrap_or_default() })
    }
}

/// Tells the apps `plan`, when there is news of it.
fn tell(app: &App, account: &str, plan: Option<PlanUsage>) {
    if let Some(plan) = plan {
        app.hub.announce(ServerMsg::Plan { account: account.to_owned(), plan });
    }
}

/// The kind of failure the apps are told for an error.
fn unread_kind(e: &anyhow::Error) -> &'static str {
    match e.downcast_ref::<Unread>() {
        Some(Unread::Slow(_)) => "slow",
        Some(Unread::Unreachable(_)) => "unreachable",
        Some(Unread::Busy(_)) => "busy",
        None => "failed",
    }
}

impl Plan {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Account>> {
        self.accounts.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Every account's plan as last heard, and why it could not be read.
    pub fn all(&self) -> Vec<(String, PlanUsage)> {
        self.lock().iter().filter_map(|(id, a)| a.told().map(|u| (id.clone(), u))).collect()
    }

    /// `account`'s plan as last heard.
    pub fn of(&self, account: &str) -> Option<PlanUsage> {
        self.lock().get(account).and_then(|a| a.usage.clone())
    }

    /// Takes the windows a turn on `account` or the CLI told and sends that account's plan to the apps when it changed.
    /// `whole` when the account was asked and so told all its windows: one it left out is gone.
    pub fn take(&self, app: &App, account: &str, windows: Vec<engine::plan::PlanWindow>, whole: bool) {
        if windows.is_empty() {
            return;
        }
        let (news, now) = self.lock().entry(account.to_owned()).or_default().hear(windows, whole);
        crate::limit_watch::heard(app, account, &now, whole);
        tell(app, account, news);
    }

    /// Asks the CLI for `account`'s plan on a task of its own, unless it was asked for lately, is being asked, or the
    /// server runs no Claude. An added account is asked with its own credential; one that cannot be read is not asked.
    pub fn refresh(&self, app: &App, account: &str) {
        let EngineChoice::Claude(config) = &app.config.engine else { return };
        let Some(question) = self.claim(account) else { return };
        let Some(app) = app.runners.app() else {
            self.drop_question(account, question);
            return;
        };
        let (config, account) = (config.clone(), account.to_owned());
        tokio::spawn(async move {
            let credential = if account == DEFAULT_ACCOUNT {
                None
            } else {
                match crate::ai_accounts::credential(&app, &account).await {
                    Some((_, c)) => Some(c),
                    None => {
                        app.plan.settle(&app, &account, question, Ok(vec![]), false);
                        return;
                    }
                }
            };
            let scratch = app.config.data_dir.join("private").join(format!("plan-{}", uuid::Uuid::new_v4()));
            let read = engine::claude::Claude::plan_usage(config, credential, &scratch).await;
            let _ = tokio::fs::remove_dir_all(&scratch).await;
            app.plan.settle(&app, &account, question, read, false);
        });
    }

    /// Asks for the plan of `account`, one a bot on `engine` runs on, as [`Plan::refresh`] does. Nothing is asked for an
    /// account that is not signed in or whose CLI is not on the server or is being installed, nor of OpenCode while a turn
    /// runs on it, other than the one ending in the chat `ending`: both would renew the same login at once, and the
    /// service may take its refresh token only once.
    pub async fn refresh_on(&self, app: &App, engine: &str, account: &str, ending: Option<&str>) {
        if app.installing.borrow().contains(engine) {
            return;
        }
        let ask = match engine {
            "claude" => return self.refresh(app, account),
            "codex" => {
                let config = crate::account_logins::codex(app, account);
                config.login_home().join("auth.json").is_file().then_some(Ask::Codex(config))
            }
            "antigravity" => {
                let bin = engine::agents::spec("antigravity").and_then(|spec| app.config.agents.find(spec));
                let home = crate::account_logins::google_home(app, account).filter(|h| engine::sign_in::antigravity_login(h).is_file());
                bin.zip(home).map(|(bin, home)| Ask::Antigravity(bin, home))
            }
            "opencode" => {
                let config = crate::account_logins::agents(app, engine, account);
                let there = engine::agents::spec("opencode").is_some_and(|spec| config.installed(spec));
                // The sign-in of an added account makes its database; without one, asking would make an empty one.
                let signed_in = config.account.as_ref().is_none_or(|folder| folder.join("opencode.db").is_file());
                (there && signed_in).then_some(Ask::OpenCode(config))
            }
            _ => None,
        };
        let Some(ask) = ask else {
            self.not_asked(app, account);
            return;
        };
        if engine == "opencode" && app.hub.runs_on(engine, ending).await {
            return;
        }
        let Some(question) = self.claim(account) else { return };
        let Some(app) = app.runners.app() else {
            self.drop_question(account, question);
            return;
        };
        let account = account.to_owned();
        tokio::spawn(async move {
            // A ChatGPT login of an OpenAI key has no plan, and asking again soon would say the same.
            let no_plan = matches!(&ask, Ask::Codex(config) if !engine::codex_plan::has_plan(config));
            let read = ask.windows(&app.config.data_dir).await;
            app.plan.settle(&app, &account, question, read, no_plan);
        });
    }

    /// Forgets what is known of `account`, as it was signed out, removed or signed in anew. The apps are told, as
    /// another login may have no plan to tell and what they show would stay.
    pub fn forget(&self, app: &App, account: &str) {
        let was = self.lock().remove(account).and_then(|a| a.told());
        tell(app, account, was.map(|_| PlanUsage::default()));
    }

    /// `account` is not signed in or its CLI is gone, so nothing will be asked: a failure told before would stand for
    /// good, and a question still under way is about the login it had.
    fn not_asked(&self, app: &App, account: &str) {
        let told = self.lock().get_mut(account).and_then(|a| {
            a.asking = None;
            a.miss(None)
        });
        tell(app, account, told);
    }

    /// Asks OpenCode Go for the usage of `person`'s key on a task of its own, unless it was asked for lately or is
    /// being asked. Without a key nothing is asked.
    pub fn refresh_opencode_go(&self, app: &App, person: &str) {
        let account = protocol::plan::opencode_go_plan(person);
        let Some(question) = self.claim(&account) else { return };
        let Some(app) = app.runners.app() else {
            self.drop_question(&account, question);
            return;
        };
        let person = person.to_owned();
        tokio::spawn(async move {
            let read = opencode_go_usage(&app, &person).await;
            app.plan.settle(&app, &account, question, read, false);
        });
    }

    /// Marks `account` as being asked and gives the question's number, unless it was asked for lately or is being asked.
    fn claim(&self, account: &str) -> Option<u64> {
        let mut accounts = self.lock();
        let entry = accounts.entry(account.to_owned()).or_default();
        if entry.asking.is_some() || entry.next_ask.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        let question = self.questions.fetch_add(1, Ordering::Relaxed);
        entry.asking = Some(question);
        // Asked, whatever comes of it: a CLI that fails is not asked again at once.
        entry.next_ask = Some(Instant::now() + ASK_EVERY);
        Some(question)
    }

    /// The question could not be asked after all.
    fn drop_question(&self, account: &str, question: u64) {
        if let Some(entry) = self.lock().get_mut(account).filter(|a| a.asking == Some(question)) {
            entry.asking = None;
        }
    }

    /// Takes what came of `question` on `account`: its windows, none for an account that has no plan, or an error.
    /// `no_plan` when the login is known to have none, so that an error says nothing. The apps hear what is new.
    fn settle(&self, app: &App, account: &str, question: u64, read: anyhow::Result<Vec<engine::plan::PlanWindow>>, no_plan: bool) {
        let (news, now) = {
            let mut accounts = self.lock();
            let Some(entry) = accounts.get_mut(account).filter(|a| a.asking == Some(question)) else { return };
            entry.asking = None;
            match read {
                Ok(windows) if !windows.is_empty() => {
                    let (news, now) = entry.hear(windows, true);
                    (news, Some(now))
                }
                Err(e) if !no_plan => {
                    tracing::info!(account, "cannot ask for the plan's usage: {e:#}");
                    (entry.miss(Some(unread_kind(&e))), None)
                }
                _ => {
                    tracing::debug!(account, "the account tells no plan; asking again later");
                    entry.next_ask = Some(Instant::now() + ASK_QUIET);
                    (entry.miss(None), None)
                }
            }
        };
        if let Some(now) = now {
            crate::limit_watch::heard(app, account, &now, true);
        }
        tell(app, account, news);
    }
}

/// Whose plan is asked for, and how.
enum Ask {
    Codex(engine::codex::CodexConfig),
    /// The CLI, and the home its sign-in is in.
    Antigravity(std::path::PathBuf, std::path::PathBuf),
    OpenCode(engine::agents::AgentsConfig),
}

impl Ask {
    async fn windows(&self, data: &std::path::Path) -> anyhow::Result<Vec<engine::plan::PlanWindow>> {
        let scratch = data.join("private").join(format!("plan-{}", uuid::Uuid::new_v4()));
        let read = match self {
            Ask::Codex(config) => engine::codex_plan::usage(config, &scratch).await,
            Ask::Antigravity(bin, home) => engine::antigravity_plan::usage(bin, home, &scratch).await,
            Ask::OpenCode(config) => return engine::opencode_plan::usage(config, data).await,
        };
        let _ = tokio::fs::remove_dir_all(&scratch).await;
        read
    }
}

/// The usage of `person`'s OpenCode Go key, from the address beside its API (`…/go/openai/v1` → `…/go/v1/usage`).
/// Empty without a key, or when the key has no Go subscription (refused with 401 or 403).
async fn opencode_go_usage(app: &App, person: &str) -> anyhow::Result<Vec<engine::plan::PlanWindow>> {
    use anyhow::Context;
    let Some((sealed, base_url)) = app.hub.provider_key(person, "opencode-go").await? else { return Ok(vec![]) };
    let api_key = app.secrets.open(&sealed, &crate::secrets::provider_bound(person, "opencode-go")).context("the OpenCode Go key cannot be read")?;
    let (_, base, headers) = engine::codezal::endpoint(&engine::codezal::Provider { id: "opencode-go".into(), api_key, base_url });
    let mut request = app.http.get(usage_address(&base)).timeout(std::time::Duration::from_secs(20)).header("accept", "application/json");
    for (k, v) in &headers {
        request = request.header(k, v);
    }
    // The error leaves the address out: nothing of the key is in it, but nothing else is needed.
    let response = request.send().await.map_err(|e| {
        let slow = e.is_timeout();
        let words = format!("OpenCode Go could not be reached: {}", e.without_url());
        if slow { Unread::Slow(words) } else { Unread::Unreachable(words) }
    })?;
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Ok(vec![]);
    }
    anyhow::ensure!(status.as_u16() != 429, Unread::Busy("OpenCode Go was asked too often".into()));
    anyhow::ensure!(status.is_success(), "OpenCode Go answered HTTP {status}");
    // An answer that breaks off or is no JSON is a failure too: taken for none, it would read as a key without a plan.
    let answer: Value = response.json().await.map_err(|e| {
        let slow = e.is_timeout();
        let words = format!("OpenCode Go's answer could not be read: {}", e.without_url());
        if slow { Unread::Slow(words).into() } else { anyhow::Error::msg(words) }
    })?;
    Ok(from_opencode_go(&answer))
}

/// Where OpenCode Go tells a key's usage: the API's address without its `openai` part.
fn usage_address(base: &str) -> String {
    let go = base.trim_end_matches('/').trim_end_matches("/v1").trim_end_matches("/openai");
    format!("{go}/v1/usage")
}

/// The windows of OpenCode Go's answer: `usage.rolling` is the five-hour limit, then `weekly` and `monthly`, each a
/// whole `percent` used and a `resetsAt` time.
fn from_opencode_go(answer: &Value) -> Vec<engine::plan::PlanWindow> {
    [("rolling", "five_hour"), ("weekly", "seven_day"), ("monthly", "month")]
        .into_iter()
        .filter_map(|(meter, kind)| {
            let m = answer.pointer(&format!("/usage/{meter}"))?;
            let used = m.get("percent")?.as_f64().filter(|p| p.is_finite())?;
            Some(engine::plan::PlanWindow {
                kind: kind.to_owned(),
                label: None,
                used: Some((used / 100.0).clamp(0.0, 1.0)),
                resets_at: m.get("resetsAt").and_then(engine::plan::iso_ms),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opencode_gos_usage_is_beside_its_api() {
        assert_eq!(usage_address("https://opencode.ai/inference/go/openai/v1"), "https://opencode.ai/inference/go/v1/usage");
        assert_eq!(usage_address("http://127.0.0.1:9/go/openai/v1/"), "http://127.0.0.1:9/go/v1/usage");
    }

    #[test]
    fn opencode_gos_three_meters_are_the_five_hour_weekly_and_monthly_windows() {
        let answer = json!({ "usage": {
            "rolling": { "status": "ok", "percent": 30, "resetsAt": "2026-11-21T15:00:00.000Z" },
            "weekly": { "status": "rate-limited", "percent": 100, "resetsAt": "2026-11-23T00:00:00.000Z" },
            "monthly": { "status": "ok", "percent": 50 }
        } });
        let w = from_opencode_go(&answer);
        assert_eq!(w.iter().map(|w| (w.kind.as_str(), w.used)).collect::<Vec<_>>(), [("five_hour", Some(0.3)), ("seven_day", Some(1.0)), ("month", Some(0.5))]);
        assert!(w[0].resets_at.is_some() && w[2].resets_at.is_none());
        assert!(from_opencode_go(&json!({ "type": "error" })).is_empty());
    }
}
