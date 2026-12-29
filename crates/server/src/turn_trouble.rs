//! What the runner does when a turn fails because its AI account or model cannot answer (a limit, a refused sign-in,
//! no credit, an overloaded provider, a model that is gone). A turn that has not done anything yet runs again on the
//! next of the bot's accounts, or once on the server's fallback model; a turn that did something is never run again,
//! as its steps would happen twice. Nothing here changes how any other failure ends.

use crate::App;
use crate::fallback_chain::Next;
use crate::hub::ChatRow;
use engine::trouble::{Kind, Trouble, classify};
use engine::Event;
use i18n::{Key, Text};
use protocol::DEFAULT_ACCOUNT;
use protocol::plan::{OPENCODE_GO, own_account};
use std::collections::HashMap;

/// How long an account rests when its provider did not say when its limit lifts.
const REST_UNKNOWN_MS: i64 = 60 * 60 * 1000;
/// Added to a reset time the provider gave, so the first turn after it does not meet the limit again.
const REST_GRACE_MS: i64 = 30 * 1000;

/// How far a window's time to start over may lie from the one its provider named with the limit, for both to be the same.
const SAME_RESET_MS: i64 = 5 * 60 * 1000;

/// The accounts that hit a limit lately, by id, and until when each rests. Kept in memory: after a restart an
/// account is tried again and rests again when it still cannot answer.
#[derive(Default)]
pub struct Resting(std::sync::Mutex<HashMap<String, Rest>>);

struct Rest {
    until: i64,
    /// The provider named no time, so the account may answer before.
    guessed: bool,
    /// The plan's window that is full, once the plan told of one that starts over when the account may answer again.
    window: Option<String>,
}

impl Resting {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Rest>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `account` rests until the time its provider named.
    pub fn rest(&self, account: &str, until_ms: i64) {
        self.lock().insert(account.to_owned(), Rest { until: until_ms, guessed: false, window: None });
    }

    /// `account` rests for a while guessed, its provider having named no time: it may answer before.
    pub fn rest_guessed(&self, account: &str, until_ms: i64) {
        self.lock().insert(account.to_owned(), Rest { until: until_ms, guessed: true, window: None });
    }

    /// `account` rests no more, nor does its Go subscription: another login took its place, or it is gone.
    pub fn free(&self, engine: &str, account: &str) {
        let mut map = self.lock();
        map.remove(account);
        map.remove(&go_key(engine, account));
    }

    pub fn is_resting(&self, account: &str, now_ms: i64) -> bool {
        let mut map = self.lock();
        match map.get(account) {
            Some(rest) if rest.until > now_ms => true,
            Some(_) => {
                map.remove(account);
                false
            }
            None => false,
        }
    }

    /// When `account` may answer again, while it rests until a time its provider named.
    pub fn until(&self, account: &str, now_ms: i64) -> Option<i64> {
        self.lock().get(account).filter(|r| !r.guessed && r.until > now_ms).map(|r| r.until)
    }

    /// The accounts that rest until a time their provider named, themselves or their Go subscription.
    pub fn named(&self, now_ms: i64) -> Vec<String> {
        let go = format!("/{OPENCODE_GO}");
        self.lock().iter().filter(|(_, r)| !r.guessed && r.until > now_ms).map(|(key, _)| key.strip_suffix(&go).unwrap_or(key).to_owned()).collect()
    }

    /// Takes what the plan of `account` says now, `whole` when the account was asked and told all of it. The account
    /// rests no more, and this answers true, when the window that was full has room again well before its time and no
    /// other that holds the whole account is full. The window is known by its time, which the provider named with the
    /// limit; until the plan told of it, nothing it says of the others frees the account.
    pub fn heard(&self, account: &str, plan: &protocol::plan::PlanUsage, whole: bool, now_ms: i64) -> bool {
        let mut map = self.lock();
        let mut freed = false;
        for key in [account.to_owned(), format!("{account}/{OPENCODE_GO}")] {
            let Some(rest) = map.get_mut(&key).filter(|r| !r.guessed && r.until > now_ms) else { continue };
            let full = |w: &&protocol::plan::PlanWindow| w.used.is_some_and(|u| u >= crate::plan_gate::HOLD);
            let Some(window) = &rest.window else {
                let named = rest.until - REST_GRACE_MS;
                rest.window = plan.windows.iter().filter(full).find(|w| w.resets_at.is_some_and(|at| (at - named).abs() <= SAME_RESET_MS)).map(|w| w.kind.clone());
                continue;
            };
            let has_room = plan.windows.iter().any(|w| w.kind == *window && w.used.is_some_and(|u| u < crate::plan_gate::HOLD));
            let other_full = plan.windows.iter().filter(full).any(|w| crate::plan_gate::WINDOWS.contains(&w.kind.as_str()));
            if whole && has_room && !other_full {
                map.remove(&key);
                freed = true;
            }
        }
        freed
    }
}

/// What rests when `account` cannot answer a turn on `model`: the account, but an OpenCode account's Go subscription
/// apart from the rest of it, whose models go on answering when Go's limit is reached.
pub fn rest_key(engine: &str, account: &str, model: Option<&str>) -> String {
    if crate::plan_gate::on_go(model) { go_key(engine, account) } else { account.to_owned() }
}

/// What rests for `account`'s Go subscription; the account itself on an engine without one.
fn go_key(engine: &str, account: &str) -> String {
    if engine == "opencode" { format!("{account}/{OPENCODE_GO}") } else { account.to_owned() }
}

/// When the first account of `bot` may answer a turn on `model` again, while every one of them rests until a time its
/// provider named.
pub fn all_rest_until(resting: &Resting, engine: &str, bot: &protocol::Bot, model: Option<&str>, now_ms: i64) -> Option<i64> {
    chain(engine, bot).iter().map(|a| resting.until(&rest_key(engine, a, model), now_ms)).collect::<Option<Vec<_>>>()?.into_iter().min()
}

/// How long what is written to `chat` waits: while every account of its bot rests and no fallback model would
/// answer instead. `run` is the routine's run that comes next, if one does: it goes on when its own model answers. One
/// whose own model is at its limit is not held while the chat's answers, as what the person writes would wait behind
/// it; its turn fails and is taken up again after the reset (`routine_retry`).
pub(crate) async fn hold_for(app: &App, chat: &ChatRow, run: Option<&str>) -> Option<std::time::Duration> {
    own_account(&chat.engine)?;
    let now = crate::now_ms();
    let until = |model: Option<String>| all_rest_until(&app.runners.resting, &chat.engine, &chat.bot, model.as_deref(), now);
    let mut first = until(crate::routine_model::for_limits(app, chat).await)?;
    if let Some(run) = run
        && let Some(model) = crate::routine_model::of_run(app, run, &chat.engine).await
    {
        first = first.min(until(Some(model))?);
    }
    let fallback = crate::usage::setting(app, "fallback_model").await.ok().flatten().unwrap_or_default();
    if !fallback.trim().is_empty() {
        return None;
    }
    if let Some(at) = crate::fallback_chain::free_at(app, chat, now).await {
        first = first.min(at);
    }
    if first <= now {
        return None;
    }
    Some(std::time::Duration::from_millis(u64::try_from(first - now).unwrap_or(0)))
}

/// When an account that failed at `now_ms` may be tried again: its reset time (Unix seconds) and a little more, or an
/// hour when the provider gave none or one already past.
pub fn rest_until(now_ms: i64, resets_at: Option<i64>) -> i64 {
    match resets_at.map(|t| t.saturating_mul(1000)) {
        Some(at) if at > now_ms => at + REST_GRACE_MS,
        _ => now_ms + REST_UNKNOWN_MS,
    }
}

/// The accounts a bot runs on `engine` with, in the order it tries them: its own (the server's sign-in when it names
/// none), then its backups. The server's sign-in goes by its engine's name for it (`own_account`).
pub fn chain(engine: &str, bot: &protocol::Bot) -> Vec<String> {
    let own = own_account(engine).unwrap_or(DEFAULT_ACCOUNT);
    let mut out: Vec<String> = vec![];
    for account in std::iter::once(bot.account.as_deref().unwrap_or_default()).chain(bot.backup_accounts.iter().map(String::as_str)) {
        let key = if account.is_empty() || account == DEFAULT_ACCOUNT { own } else { account };
        if !out.iter().any(|k| k == key) {
            out.push(key.to_owned());
        }
    }
    out
}

/// The account a turn of `bot` on `model` starts on: the first of its chain that does not rest; its own when all of
/// them do, as one of them may have recovered early.
pub fn start_account(resting: &Resting, engine: &str, bot: &protocol::Bot, model: Option<&str>, now_ms: i64) -> String {
    let chain = chain(engine, bot);
    let free = chain.iter().find(|a| !resting.is_resting(&rest_key(engine, a, model), now_ms));
    free.or(chain.first()).cloned().unwrap_or_else(|| DEFAULT_ACCOUNT.to_owned())
}

/// The account a chat's agent should run on now: the first of the bot's accounts that does not rest; none on an engine
/// without accounts.
pub(crate) async fn account_now(app: &App, chat: &ChatRow) -> Option<String> {
    own_account(&chat.engine)?;
    let model = crate::routine_model::for_limits(app, chat).await;
    Some(crate::early_backup::account(app, &chat.engine, &chat.bot, model.as_deref(), crate::now_ms()))
}

/// The account the chat's agent moves to before its next turn, when that is not `on`, the one it runs on. An agent whose
/// work in the background still runs stays where it is while its account answers: only a return to an account before it
/// in the list would end that work, and the next turn after the work makes it.
///
/// An agent is started again on the same account, or on none, when the computer's proxy changed since `network`: it was
/// given the one before for as long as it runs.
pub(crate) async fn moves_to(app: &App, chat: &ChatRow, on: &Option<String>, works: bool, network: &mut u64) -> Option<Option<String>> {
    let now = system_proxy::changes();
    let want = account_now(app, chat).await;
    if want.is_none() || want == *on {
        if works || *network == now {
            return None;
        }
        *network = now;
        return Some(on.clone());
    }
    let model = crate::routine_model::for_limits(app, chat).await;
    if works && answers(&app.runners.resting, &chat.engine, &chat.bot, on.as_deref(), model.as_deref(), crate::now_ms()) {
        return None;
    }
    *network = now;
    Some(want)
}

/// Whether `account` is still one of the bot's and does not rest.
fn answers(resting: &Resting, engine: &str, bot: &protocol::Bot, account: Option<&str>, model: Option<&str>, now_ms: i64) -> bool {
    account.is_some_and(|a| chain(engine, bot).iter().any(|c| c == a) && !resting.is_resting(&rest_key(engine, a, model), now_ms))
}

/// What is known of one turn's attempts, for the runner to decide whether it may run again.
#[derive(Debug, Default)]
pub struct Attempt {
    /// What the person (or routine, or bot) asked, before any note about the chat was put in front of it.
    pub plain: String,
    /// What the first run was sent: sent again, as it was, when another account runs the turn.
    pub sent: String,
    /// The newest saved message is the one being sent, so a recap of the chat leaves it out.
    pub person: bool,
    /// The turn called a tool or wrote one of the steps it takes: running it again could do it twice.
    pub acted: bool,
    /// The turn was carried on on another account, where it has taken no step yet.
    pub moved: bool,
    /// A person asked the turn to stop.
    pub stopped: bool,
    trouble: Option<Trouble>,
    /// The accounts the turn ran on, so none runs it twice.
    pub tried: Vec<String>,
    /// The account it runs on now; none for an engine without accounts.
    pub current: Option<String>,
    /// The turn runs on a fallback, and how far it is along them.
    pub fell_back: bool,
    pub walk: crate::fallback_chain::Walk,
    /// The turn runs again in a new session, its own one lost or full; that is done once.
    pub renewed: bool,
    /// The turn went on, or ran again, after a dropped connection; that is done once.
    pub went_on: bool,
    first_failure: Option<String>,
    /// The agent started the turn on its own: nothing was asked, so nothing is sent again.
    pub unasked: bool,
    /// The newest saved message of the person's the turn answers, steered-in words included; none when it took words
    /// handed without one.
    pub message: Option<String>,
    /// The chat as its next turn is to find it, in a new session: the runner takes it up before it starts one, in place
    /// of a change that waited, which was read before and is in it.
    pub next_row: Option<Box<ChatRow>>,
}

impl Attempt {
    pub fn new(plain: &str, sent: &str, person: bool, account: Option<String>) -> Self {
        Attempt { plain: plain.to_owned(), sent: sent.to_owned(), person, tried: account.iter().cloned().collect(), current: account, ..Default::default() }
    }

    /// A turn the agent started on its own, on `account`.
    pub fn unasked(account: Option<String>) -> Self {
        Attempt { unasked: true, ..Attempt::new("", "", false, account) }
    }

    /// Notes what an event of the turn tells: a step taken, or why the turn is about to fail.
    pub fn see(&mut self, event: &Event) {
        match event {
            Event::ToolStarted { .. } | Event::ToolTitled { .. } | Event::ToolEnded { .. } => (self.acted, self.moved) = (true, false),
            Event::Trouble(t) => self.trouble = Some(*t),
            _ => {}
        }
    }
}

/// What to do with a turn that failed.
#[derive(Debug, PartialEq)]
pub enum Step {
    Fail,
    /// Run the same prompt again on this account, in the same session.
    Account(String),
    /// Run it once on the fallback model.
    Fallback,
    /// Carry on on this account, in the same session, from where the turn stopped: it had taken steps already, which
    /// running it again could take twice.
    Continue(String),
    /// Carry on once with the same agent, from where a dropped connection cut the turn: it had taken steps already.
    GoOn,
}

/// What a turn cut by a dropped connection, after taking steps, is told.
const GO_ON: &str = "The connection to your AI provider dropped in the middle of your work. Carry on from where you stopped: check what \
     is done already, the step under way then included, and do not do any step a second time.";

/// What a turn that stopped at its account's limit, after taking steps, is told on the next account.
pub const CARRY_ON: &str = "The AI account you were running on reached its limit in the middle of your work, so you now run on \
     another one. Carry on from where you stopped: check what is done already and do not do any step a second time.";

/// Whether a session on `engine` stays with the account it was opened on. Claude's and Codex's are files of the chat's,
/// which the next account reads.
pub fn session_stays(engine: &str) -> bool {
    matches!(engine, "antigravity" | "opencode")
}

/// What the session on the next account is told of the chat, where the one before stays behind: a run's own recap (`run`),
/// or the chat's.
pub(crate) async fn recap_elsewhere(app: &App, chat: &ChatRow, run: Option<Option<String>>, a: &Attempt) -> Option<String> {
    if !session_stays(&chat.engine) {
        return None;
    }
    match run {
        Some(recap) => recap,
        None => crate::runner_recap::recap(app, &chat.id, a.person, &a.plain, crate::runner_recap::HANDOFF_MESSAGES).await,
    }
}

/// What the next account is sent for a turn that had taken steps. Where the session stays behind, that is also what
/// was asked and what the turn did: the recap of the chat holds only what was saved before it.
async fn carry_on(app: &App, chat: &ChatRow, a: &Attempt) -> String {
    if !session_stays(&chat.engine) {
        return CARRY_ON.to_owned();
    }
    work_so_far(app, chat, a).await
}

/// What a new session is told of a turn that had taken steps on another account: to carry on, and with what.
pub(crate) async fn work_so_far(app: &App, chat: &ChatRow, a: &Attempt) -> String {
    let done = app.hub.turn_so_far(&chat.id).await;
    format!("{CARRY_ON}\n\nThis is a new session, which has none of that work. What you were asked:\n\n{}\n\nWhat you wrote and did so far, in order:\n\n{done}", a.sent)
}

/// What the decision besides the turn's own record depends on.
pub struct Options<'a> {
    pub engine: &'a str,
    /// The bot's accounts; none on an engine without accounts.
    pub chain: Option<&'a [String]>,
    pub resting: &'a Resting,
    pub now_ms: i64,
    /// Where the turn goes when no account answers: the first of the bot's own fallbacks, or the server's model.
    pub fallback: Option<&'a str>,
    /// The model that just failed.
    pub failed_model: &'a str,
    /// The bot's spending limit stopped the turn, which no other account or model would change.
    pub cut: bool,
}

/// Whether a turn that took no step failed only because its connection was too old to be used: the same account answers
/// over a new one, which a new agent opens.
fn runs_again(a: &Attempt, why: &str) -> bool {
    engine::trouble::connection_spent(why) && !a.stopped && !a.unasked && !a.acted && !a.went_on
}

/// Decides from what is known.
pub fn decide(a: &Attempt, kind: Kind, o: &Options) -> Step {
    if a.stopped || o.cut || a.unasked {
        return Step::Fail;
    }
    let next = || o.chain.and_then(|c| c.iter().find(|k| !a.tried.contains(k) && !o.resting.is_resting(&rest_key(o.engine, k, Some(o.failed_model)), o.now_ms)));
    if a.acted {
        return match next() {
            Some(next) if kind.is_about_account() => Step::Continue(next.clone()),
            // The agent has tried the call again itself by now, for minutes; a second drop is an outage.
            _ if matches!(kind, Kind::Network | Kind::Overloaded) && !a.went_on => Step::GoOn,
            _ => Step::Fail,
        };
    }
    if kind.is_about_account()
        && let Some(next) = next()
    {
        return Step::Account(next.clone());
    }
    if !a.fell_back && kind.allows_fallback() && o.fallback.is_some_and(|f| !f.is_empty() && f != o.failed_model) {
        return Step::Fallback;
    }
    Step::Fail
}

/// What the runner does next with a turn that failed with `why`.
pub enum Recovery {
    /// The failure stands; it is saved as it is.
    Pass,
    /// The turn failed on the fallback model too, or the fallback could not start: this text is the failure.
    Failed(String),
    /// Run the prompt again on this account.
    Account(String),
    /// Carry on on this account with what the turn did kept: send it this text.
    Continue(String, String),
    /// Send the agent that ran the turn this text, to carry on with what it did kept.
    GoOn(&'static str),
    /// Run it on the fallback model: the chat as that run sees it (another engine and session), and its prompt.
    Fallback { row: Box<ChatRow>, text: String, line: String },
}

pub(crate) fn reason(kind: Kind, locale: i18n::Locale) -> String {
    let key = match kind {
        Kind::Limit | Kind::Other => Key::TroubleLimit,
        Kind::Auth => Key::TroubleAuth,
        Kind::Billing => Key::TroubleBilling,
        Kind::Overloaded => Key::TroubleOverloaded,
        Kind::ModelGone => Key::TroubleModelGone,
        Kind::Network => Key::TroubleNetwork,
    };
    Text::from(key).render(locale)
}

/// Decides what follows a failed turn of `chat`, makes what has to be settled before another run (the failing account
/// rests, what the turn wrote so far is dropped, a line in the chat tells of the move) and says what to run. `model`
/// is the model the failed run used; `cut` says the bot's spending limit stopped the turn.
pub async fn recover(app: &App, chat: &ChatRow, a: &mut Attempt, why: &str, cut: bool, model: &str) -> Recovery {
    if a.fell_back {
        let seen = a.trouble.take().unwrap_or_else(|| classify(why));
        if let Some(t) = a.walk.on.as_ref().filter(|_| !cut && seen.kind.is_about_account())
            && let Some(account) = &t.account
        {
            rest(app, chat, &t.engine, account, t.model.as_deref(), &seen);
        }
        if !cut && crate::fallback_chain::goes_on(a, seen.kind) && let Next::Run(run) = crate::fallback_chain::next(app, chat, a, seen.kind, "").await {
            drop_partial(app, chat).await;
            return run;
        }
        let first = a.first_failure.take().unwrap_or_default();
        return Recovery::Failed(Text::with(Key::FallbackAlsoFailed, [("why", first), ("model", a.walk.name.clone()), ("fallback", why.to_owned())]).render(i18n::Locale::En));
    }
    let seen = a.trouble.take().unwrap_or_else(|| classify(why));
    // No other account or model gets past a certificate this computer does not trust: the person is told what to set.
    if !cut && untrusted_certificate(why) {
        return Recovery::Failed(format!("{why}\n\n{}", Text::with(Key::CertificateUntrusted, []).render(i18n::Locale::En)));
    }
    if !cut && let Some(text) = leave_thrashing(app, chat, a, why).await {
        return Recovery::Failed(text);
    }
    if cut || seen.kind == Kind::Other {
        return Recovery::Pass;
    }
    let now = crate::now_ms();
    let has_accounts = own_account(&chat.engine).is_some();
    if has_accounts && seen.kind.is_about_account() && let Some(current) = &a.current {
        rest(app, chat, &chat.engine, current, Some(model), &seen);
    }
    if runs_again(a, why)
        && let Some(current) = a.current.clone()
    {
        a.went_on = true;
        drop_partial(app, chat).await;
        return Recovery::Account(current);
    }
    let accounts = has_accounts.then(|| chain(&chat.engine, &chat.bot));
    let fallback = crate::fallback_chain::first(app, chat, model).await;
    let mut step = decide(a, seen.kind, &Options { engine: &chat.engine, chain: accounts.as_deref(), resting: &app.runners.resting, now_ms: now, fallback: fallback.as_deref(), failed_model: model, cut });
    let locale = app.locale_of(&chat.owner);
    if step == Step::Fallback {
        match crate::fallback_chain::next(app, chat, a, seen.kind, model).await {
            Next::Run(run) => {
                a.first_failure = Some(why.to_owned());
                drop_partial(app, chat).await;
                return run;
            }
            Next::Unavailable(text) => return Recovery::Failed(format!("{why}\n\n{text}")),
            Next::Nothing => step = Step::Fail,
        }
    }
    if step == Step::Fail && let Some(minutes) = crate::outage_retry::schedule(app, chat, a, seen.kind).await {
        let when = crate::plan_gate::span_words(minutes, locale);
        // A provider out of reach still says what to check, before when it is tried again.
        let check = if seen.kind == Kind::Network { format!("{}\n\n", Text::from(Key::NetworkUnreachable).render(i18n::Locale::En)) } else { String::new() };
        return Recovery::Failed(format!("{why}\n\n{check}{}", Text::with(Key::OutageTryAgain, [("when", when)]).render(locale)));
    }
    match step {
        // A provider out of reach is said in plain words under what the agent said.
        Step::Fail if seen.kind == Kind::Network => Recovery::Failed(format!("{why}\n\n{}", Text::from(Key::NetworkUnreachable).render(i18n::Locale::En))),
        // Where a fallback ran, that was returned above.
        Step::Fail | Step::Fallback => Recovery::Pass,
        Step::Account(next) => {
            let label = crate::ai_accounts::label_of(app, &next, locale).await;
            let bot = chat.bot.name.trim().to_owned();
            let line = Text::with(Key::AccountMoved, [("bot", bot), ("label", label), ("reason", reason(seen.kind, locale))]).render(locale);
            a.tried.push(next.clone());
            a.current = Some(next.clone());
            drop_partial_and_say(app, chat, &line).await;
            Recovery::Account(next)
        }
        Step::Continue(next) => {
            let label = crate::ai_accounts::label_of(app, &next, locale).await;
            let bot = chat.bot.name.trim().to_owned();
            let line = Text::with(Key::AccountCarriesOn, [("bot", bot), ("label", label), ("reason", reason(seen.kind, locale))]).render(locale);
            a.tried.push(next.clone());
            a.current = Some(next.clone());
            a.moved = true;
            say(app, chat, &line).await;
            Recovery::Continue(next, carry_on(app, chat, a).await)
        }
        Step::GoOn => {
            a.went_on = true;
            let line = Text::with(Key::CutWorkGoesOn, [("bot", chat.bot.name.trim().to_owned()), ("reason", reason(seen.kind, locale))]).render(locale);
            say(app, chat, &line).await;
            // What was written up to the cut may end in the middle of a sentence; what follows starts a paragraph.
            crate::runner::apply(app, chat, Event::Text("\n\n".into())).await;
            Recovery::GoOn(GO_ON)
        }
    }
}

/// `account` of `engine` rests until its limit lifts, as far as that is known.
fn rest(app: &App, chat: &ChatRow, engine: &str, account: &str, model: Option<&str>, seen: &Trouble) {
    let now = crate::now_ms();
    // OpenCode and Antigravity do not say when a limit lifts, but the account's plan may tell.
    let told = seen.resets_at.filter(|t| t.saturating_mul(1000) > now);
    let known = told.or_else(|| (seen.kind == Kind::Limit).then(|| full_until(app, engine, account, model, now)).flatten().map(|ms| ms / 1000));
    let (key, until) = (rest_key(engine, account, model), rest_until(now, known));
    if known.is_some() {
        app.runners.resting.rest(&key, until);
        // The turn often tells its plan's full window before it fails on it.
        if let Some(plan) = app.plan.of(account) {
            app.runners.resting.heard(account, &plan, false, now);
        }
    } else {
        app.runners.resting.rest_guessed(&key, until);
    }
    app.runners.resting.rest_guessed(&crate::fallback_chain::model_key(account, model), until);
    tracing::info!(chat = chat.id, account, kind = ?seen.kind, "an AI account rests");
}

/// When the used up plan of `account` starts over, for the windows that hold every model.
pub(crate) fn full_until(app: &App, engine: &str, account: &str, model: Option<&str>, now: i64) -> Option<i64> {
    crate::plan_gate::full_until(app, engine, account, model.unwrap_or_default(), now)
}

/// A turn that took steps in a session that fills again right after each summing up is not run again, and the next one
/// would take steps and stop the same way: the chat's next message goes to a new session, told the recent conversation.
/// Gives what the failure then says. A routine's run has a session of its own, which the chat's is not left for.
async fn leave_thrashing(app: &App, chat: &ChatRow, a: &mut Attempt, why: &str) -> Option<String> {
    let of_run = app.runners.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&chat.id).is_some_and(|t| t.run.is_some());
    if !why.to_lowercase().contains(THRASHING) || a.stopped || of_run {
        return None;
    }
    if let Err(e) = app.hub.renew_session(&chat.id).await {
        tracing::error!(chat = chat.id, "cannot give the chat a new session: {e:#}");
        return None;
    }
    match app.hub.chat(&chat.id).await {
        Ok(Some(row)) => a.next_row = Some(Box::new(row)),
        Ok(None) => {}
        Err(e) => tracing::error!(chat = chat.id, "cannot read the chat's new session: {e:#}"),
    }
    Some(format!("{why}\n\n{}", Text::from(Key::SessionLeftFull).render(app.locale_of(&chat.owner))))
}

/// Whether `why` says the agent cannot go on in the chat's session: the session is gone, or holds more than the
/// model can take in. A new session told the recent conversation can.
pub fn session_cannot_go_on(why: &str) -> Option<SessionTrouble> {
    let lower = why.to_lowercase();
    if lower.contains("no conversation found") {
        Some(SessionTrouble::Lost)
    } else if ["prompt is too long", "context length", "context window", "context_length_exceeded", "too many tokens", "request_too_large", "request too large", "exceeds the maximum number of tokens", "inline media budget exceeded", THRASHING]
        .iter()
        .any(|n| lower.contains(n))
    {
        Some(SessionTrouble::Full)
    } else if REFUSED_HISTORY.iter().any(|n| lower.contains(n)) || lower.contains("encrypted content") && lower.contains("could not be verified") {
        Some(SessionTrouble::Refused)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionTrouble {
    Lost,
    Full,
    /// The model's service will not read what the session holds.
    Refused,
}

impl SessionTrouble {
    /// What the chat is told when the bot called `bot` goes on in a new session for it.
    pub fn line(self, bot: &str, locale: i18n::Locale) -> String {
        let key = match self {
            SessionTrouble::Lost => i18n::Key::SessionRenewedLost,
            SessionTrouble::Full => i18n::Key::SessionRenewedFull,
            SessionTrouble::Refused => i18n::Key::SessionRenewedRefused,
        };
        i18n::Text::with(key, [("bot", bot.trim().to_owned())]).render(locale)
    }
}

/// How Claude Code ends a turn whose session fills again right after each time it was summed up.
const THRASHING: &str = "autocompact is thrashing";

/// How a model's service refuses a session's history: a step's result twice, one without the other, a kind of record
/// it does not take, a picture it cannot read, reasoning sealed for the organization of another ChatGPT account, or a
/// call Gemini made without the signature Google wants back with it. The history is sent with every turn, so each one
/// after it is refused as well.
const REFUSED_HISTORY: [&str; 12] = [
    "duplicate function_call_output",
    "no tool output found for function call",
    "no tool call found for function call output",
    "no tool call found for custom tool call output",
    "invalid image in your last message",
    "unsupported content type 'mcp_tool_use'",
    "`tool_use` ids were found without `tool_result`",
    "unexpected `tool_use_id` found in `tool_result`",
    "tool_use` ids must be unique",
    "invalid_encrypted_content",
    "encrypted content organization_id did not match",
    "missing a thought_signature",
];

/// Whether `why` says a secure connection failed on a certificate this computer does not trust, as a network that
/// looks inside secure connections causes.
fn untrusted_certificate(why: &str) -> bool {
    let lower = why.to_lowercase();
    [
        "self signed certificate",
        "self-signed certificate",
        "unable to get local issuer certificate",
        "unable to verify the first certificate",
        "certificate verify failed",
        "unknownissuer",
        "cert_untrusted",
        "certificate is not trusted",
    ]
    .iter()
    .any(|n| lower.contains(n))
}

/// The turn's end when the run meant to follow could not start; none when it did.
pub(crate) fn not_started(started: anyhow::Result<()>) -> Option<Event> {
    started.err().map(|e| Event::Ended(engine::End::Failed(format!("{e:#}"))))
}

/// Drops the words the failed run wrote and says in the chat what happens next.
async fn drop_partial_and_say(app: &App, chat: &ChatRow, line: &str) {
    drop_partial(app, chat).await;
    say(app, chat, line).await;
}

async fn drop_partial(app: &App, chat: &ChatRow) {
    if let Err(e) = app.hub.reset_turn(&chat.id).await {
        tracing::error!(chat = chat.id, "cannot drop what a failed run wrote: {e:#}");
    }
}

pub async fn say(app: &App, chat: &ChatRow, line: &str) {
    if let Err(e) = app.hub.add_system_message(&chat.id, line).await {
        tracing::error!(chat = chat.id, "cannot tell the chat that the turn runs again: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_or_full_session_is_told_apart() {
        assert_eq!(session_cannot_go_on("No conversation found with session ID: 1f3"), Some(SessionTrouble::Lost));
        assert_eq!(session_cannot_go_on("Prompt is too long"), Some(SessionTrouble::Full));
        assert_eq!(session_cannot_go_on("Codex ran out of room in the model's context window."), Some(SessionTrouble::Full));
        assert_eq!(session_cannot_go_on("413 request_too_large: Request exceeds the maximum size"), Some(SessionTrouble::Full));
        assert_eq!(session_cannot_go_on("The input token count (1200000) exceeds the maximum number of tokens allowed (1048576)."), Some(SessionTrouble::Full));
        // The pictures a chat gathered are sent with every turn, so it would fail for good.
        assert_eq!(
            session_cannot_go_on("Agent execution error: streaming response: media part[4] (image/png): mediaresolve: request inline media budget exceeded"),
            Some(SessionTrouble::Full)
        );
        assert_eq!(session_cannot_go_on("Duplicate function_call_output for call_id 'call_9'"), Some(SessionTrouble::Refused));
        assert_eq!(session_cannot_go_on("Function call is missing a thought_signature in functionCall parts."), Some(SessionTrouble::Refused));
        assert_eq!(session_cannot_go_on("Request contains an invalid argument."), None, "said of more than the history");
        assert_eq!(session_cannot_go_on("No tool call found for custom tool call output with call_id call_7."), Some(SessionTrouble::Refused));
        assert_eq!(session_cannot_go_on("Invalid image in your last message. Please remove it and try again."), Some(SessionTrouble::Refused));
        assert_eq!(session_cannot_go_on("Autocompact is thrashing: the context refilled to the limit within 3 turns of the previous compact."), Some(SessionTrouble::Full));
        assert_eq!(session_cannot_go_on("API Error: 400 messages.3.content.1: unsupported content type 'mcp_tool_use'"), Some(SessionTrouble::Refused));
        assert_eq!(session_cannot_go_on("The script was asked to fail."), None);
    }

    #[test]
    fn a_certificate_this_computer_does_not_trust_is_told_apart() {
        assert!(untrusted_certificate("API Error: SELF_SIGNED_CERT_IN_CHAIN: self signed certificate in certificate chain"));
        assert!(untrusted_certificate("error sending request: invalid peer certificate: UnknownIssuer"));
        assert!(untrusted_certificate("unable to get local issuer certificate"));
        assert!(!untrusted_certificate("Prompt is too long"));
    }

    fn accounts(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    fn opts<'a>(chain: Option<&'a [String]>, resting: &'a Resting, now_ms: i64, fallback: Option<&'a str>, cut: bool) -> Options<'a> {
        Options { engine: "claude", chain, resting, now_ms, fallback, failed_model: "m", cut }
    }

    fn attempt(on: &str) -> Attempt {
        Attempt::new("hi", "hi", true, Some(on.into()))
    }

    #[test]
    fn a_turn_whose_connection_was_too_old_runs_again_once_unless_it_took_a_step() {
        let aged = "websocket_connection_limit_reached: Responses websocket connection limit reached (60 minutes)";
        assert!(runs_again(&attempt("a"), aged) && !runs_again(&attempt("a"), "error sending request"));
        let not: [fn(&mut Attempt); 4] = [|a| a.went_on = true, |a| a.acted = true, |a| a.stopped = true, |a| a.unasked = true];
        for with in not {
            let mut a = attempt("a");
            with(&mut a);
            assert!(!runs_again(&a, aged), "{a:?}");
        }
    }

    #[test]
    fn an_account_answers_while_it_is_the_bots_and_does_not_rest() {
        let resting = Resting::default();
        let bot = protocol::Bot { backup_accounts: vec!["a".into()], ..Default::default() };
        let answers = |account: Option<&str>, now| answers(&resting, "claude", &bot, account, None, now);
        assert!(answers(Some("a"), 0) && answers(Some("default"), 0));
        assert!(!answers(Some("b"), 0), "an account taken off the bot runs nothing more, whatever works on it");
        assert!(!answers(None, 0));
        resting.rest("a", 2000);
        assert!(!answers(Some("a"), 1000) && answers(Some("a"), 3000));
    }

    #[test]
    fn a_limited_turn_moves_to_the_next_account_that_rests_not() {
        let resting = Resting::default();
        let chain = accounts(&["default", "a", "b"]);
        resting.rest("a", 2000);
        let step = decide(&attempt("default"), Kind::Limit, &opts(Some(&chain), &resting, 1000, None, false));
        assert_eq!(step, Step::Account("b".into()));
        // Once a's rest is over it is tried again.
        let step = decide(&attempt("default"), Kind::Limit, &opts(Some(&chain), &resting, 3000, None, false));
        assert_eq!(step, Step::Account("a".into()));
    }

    #[test]
    fn a_turn_that_acted_or_was_stopped_never_runs_again() {
        let resting = Resting::default();
        let chain = accounts(&["default", "a"]);
        let mut acted = attempt("default");
        acted.see(&Event::ToolStarted { id: "1".into(), name: "Bash".into() });
        // It carries on on another account with what it did kept, but never starts again on another model.
        assert_eq!(decide(&acted, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), false)), Step::Continue("a".into()));
        acted.tried.push("a".into());
        assert_eq!(decide(&acted, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), false)), Step::Fail);
        let mut acted = attempt("default");
        acted.see(&Event::ToolStarted { id: "1".into(), name: "Bash".into() });
        // A dropped connection says nothing of the account: the same agent carries on, once.
        for kind in [Kind::Overloaded, Kind::Network] {
            acted.went_on = false;
            assert_eq!(decide(&acted, kind, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), false)), Step::GoOn);
            assert_eq!(decide(&acted, kind, &opts(None, &resting, 0, None, false)), Step::GoOn, "on an engine without accounts too");
            assert_eq!(decide(&acted, kind, &opts(None, &resting, 0, None, true)), Step::Fail, "a spending limit stopped it");
            acted.went_on = true;
            assert_eq!(decide(&acted, kind, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), false)), Step::Fail);
        }
        let mut stopped = attempt("default");
        stopped.stopped = true;
        assert_eq!(decide(&stopped, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), false)), Step::Fail);
        assert_eq!(decide(&attempt("default"), Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt"), true)), Step::Fail, "a spending limit is not a provider's");
    }

    #[test]
    fn an_account_is_tried_once_and_the_fallback_follows_when_none_is_left() {
        let resting = Resting::default();
        let chain = accounts(&["default", "a"]);
        let mut a = attempt("default");
        a.tried.push("a".into());
        assert_eq!(decide(&a, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt-5"), false)), Step::Fallback);
        assert_eq!(decide(&a, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("m"), false)), Step::Fail, "the model that failed is no fallback");
        assert_eq!(decide(&a, Kind::Limit, &opts(Some(&chain), &resting, 0, None, false)), Step::Fail);
        a.fell_back = true;
        assert_eq!(decide(&a, Kind::Limit, &opts(Some(&chain), &resting, 0, Some("openai/gpt-5"), false)), Step::Fail, "the fallback runs once");
    }

    #[test]
    fn an_overloaded_provider_goes_to_the_fallback_not_to_another_account() {
        let resting = Resting::default();
        let chain = accounts(&["default", "a"]);
        assert_eq!(decide(&attempt("default"), Kind::Overloaded, &opts(Some(&chain), &resting, 0, Some("openai/gpt-5"), false)), Step::Fallback);
        assert_eq!(decide(&attempt("default"), Kind::Other, &opts(Some(&chain), &resting, 0, Some("openai/gpt-5"), false)), Step::Fail);
        // A bot not on Claude has no accounts to move to.
        assert_eq!(decide(&attempt("x"), Kind::Limit, &opts(None, &resting, 0, Some("openai/gpt-5"), false)), Step::Fallback);
    }

    #[test]
    fn a_resting_account_is_skipped_at_the_start_of_a_turn() {
        let resting = Resting::default();
        let bot = protocol::Bot { account: Some("own".into()), backup_accounts: accounts(&["default", "b"]), ..Default::default() };
        assert_eq!(start_account(&resting, "claude", &bot, None, 0), "own");
        resting.rest("own", 10_000);
        assert_eq!(start_account(&resting, "claude", &bot, None, 0), "default");
        resting.rest("default", 10_000);
        resting.rest("b", 10_000);
        assert_eq!(start_account(&resting, "claude", &bot, None, 0), "own", "when all rest, the bot's own is tried again");
        assert_eq!(start_account(&resting, "claude", &bot, None, 10_001), "own");
        assert_eq!(start_account(&resting, "claude", &protocol::Bot::default(), None, 0), "default");
    }

    #[test]
    fn each_services_own_sign_in_rests_by_itself() {
        let resting = Resting::default();
        let bot = protocol::Bot { backup_accounts: accounts(&["b", "default"]), ..Default::default() };
        assert_eq!(chain("codex", &bot), ["codex", "b"], "the sign-in is named once");
        resting.rest("default", 10_000);
        assert_eq!(start_account(&resting, "codex", &bot, None, 0), "codex", "Claude's limit is not ChatGPT's");
        resting.rest("codex", 10_000);
        assert_eq!(start_account(&resting, "codex", &bot, None, 0), "b");
    }

    #[test]
    fn a_full_go_subscription_leaves_the_accounts_other_models_free() {
        let resting = Resting::default();
        // The model asked for is the turn's own, not the bot's: a routine may have another.
        let bot = protocol::Bot { model: Some("opencode/free".into()), backup_accounts: accounts(&["b"]), ..Default::default() };
        let start = |model: &str| start_account(&resting, "opencode", &bot, Some(model), 0);
        let all = |model: &str| all_rest_until(&resting, "opencode", &bot, Some(model), 0);
        resting.rest(&rest_key("opencode", "opencode", Some("opencode-go/m")), 10_000);
        assert_eq!(start("opencode-go/other"), "b");
        assert_eq!(start("opencode/free"), "opencode");
        assert_eq!(all("opencode-go/m"), None, "the backup may answer");
        resting.rest(&rest_key("opencode", "b", Some("opencode-go/m")), 5_000);
        assert_eq!(all("opencode-go/m"), Some(5_000));
        assert_eq!(all("opencode/free"), None);
    }

    #[test]
    fn a_new_sign_in_ends_the_rest_of_the_account_and_of_its_go_subscription() {
        let resting = Resting::default();
        for key in ["opencode", "opencode/opencode-go", "b/opencode-go"] {
            resting.rest(key, 10_000);
        }
        resting.rest_guessed("codex", 10_000);
        resting.free("opencode", "opencode");
        resting.free("codex", "codex");
        assert!(!resting.is_resting("opencode", 0) && !resting.is_resting("opencode/opencode-go", 0) && !resting.is_resting("codex", 0));
        assert!(resting.is_resting("b/opencode-go", 0), "another account's");
    }

    #[test]
    fn an_account_rests_no_more_once_its_plan_shows_room_in_the_window_that_was_full() {
        use protocol::plan::{PlanUsage, PlanWindow};
        let plan = |windows: &[(&str, f64, i64)]| PlanUsage {
            windows: windows.iter().map(|(kind, used, at)| PlanWindow { kind: (*kind).into(), label: None, used: Some(*used), resets_at: Some(*at) }).collect(),
            at: 0,
            unread: None,
        };
        let day = 86_400_000;
        let resting = Resting::default();
        resting.rest("a", 3 * day + REST_GRACE_MS);
        // A plan with room everywhere says nothing before the full window was seen in it.
        assert!(!resting.heard("a", &plan(&[("five_hour", 0.1, 1_000), ("seven_day", 0.4, 5 * day)]), true, 0));
        assert!(!resting.heard("a", &plan(&[("five_hour", 0.1, 1_000), ("seven_day", 1.0, 3 * day)]), false, 0));
        assert_eq!(resting.named(0), ["a"]);
        // What a turn on another model tells is not the whole plan, a plan without the window tells nothing of it, and
        // another full window holds the account as well.
        assert!(!resting.heard("a", &plan(&[("seven_day", 0.4, 3 * day)]), false, 0));
        assert!(!resting.heard("a", &plan(&[("five_hour", 0.1, 1_000)]), true, 0));
        assert!(!resting.heard("a", &plan(&[("five_hour", 1.0, 1_000), ("seven_day", 0.4, 3 * day)]), true, 0));
        assert!(resting.is_resting("a", 0));
        assert!(resting.heard("a", &plan(&[("five_hour", 0.1, 1_000), ("seven_day", 0.4, 3 * day)]), true, 0));
        assert!(!resting.is_resting("a", 0));
        // A guessed rest is no limit the plan could lift.
        resting.rest_guessed("a", 1_000);
        assert!(!resting.heard("a", &plan(&[("seven_day", 0.4, 3 * day)]), true, 0) && resting.is_resting("a", 0));
    }

    #[test]
    fn a_reset_time_sets_the_rest_and_an_unknown_one_is_an_hour() {
        assert_eq!(rest_until(1_000_000, Some(2_000)), 2_000_000 + REST_GRACE_MS);
        assert_eq!(rest_until(5_000_000, Some(2_000)), 5_000_000 + REST_UNKNOWN_MS, "a reset time already past says nothing");
        assert_eq!(rest_until(5_000_000, None), 5_000_000 + REST_UNKNOWN_MS);
    }

    #[test]
    fn events_tell_whether_the_turn_acted() {
        let mut a = attempt("default");
        for event in [Event::Text("hello".into()), Event::Thought("hm".into())] {
            a.see(&event);
        }
        assert!(!a.acted, "words are no steps");
        a.see(&Event::ToolStarted { id: "1".into(), name: "Bash".into() });
        assert!(a.acted);
    }
}
