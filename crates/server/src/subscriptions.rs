//! The server's sign-ins to the people's subscriptions, started from the desktop app: Claude Code to Claude, Codex to
//! ChatGPT, Antigravity to Google, OpenCode to an OpenCode account ([`engine::sign_in`]). Each CLI keeps one login on the server for every bot on it,
//! so only the owner and the admins start or end them and see the page and code a sign-in shows; everyone sees which
//! are signed in, so the model menu offers only the engines that can answer. One sign-in per CLI runs at a time; it ends when it is done,
//! fails, is cancelled or a new one replaces it.

use crate::access::Caller;
use crate::api::{Body, Failure, bad, body};
use crate::{App, EngineChoice};
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use engine::sign_in::{Prompt, SignIn, State as Step};
use i18n::{Key, Text};
use protocol::ErrorCode;
use protocol::subscription::{SignInCode, SignInState, Subscription};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The CLIs, by the engine that uses each: its id, the subscription and the CLI.
const KINDS: [(&str, &str, &str); 4] =
    [("claude", "Claude", "Claude Code"), ("codex", "ChatGPT", "Codex"), ("antigravity", "Google", "Antigravity"), ("opencode", "OpenCode", "OpenCode")];

/// How long a CLI's answer to whether it is signed in is kept: the page asks every few seconds while a sign-in runs,
/// and each answer starts the CLI.
const STATUS_KEPT: Duration = Duration::from_secs(60);
/// How long it is kept while turns run, which may be renewing the login as the CLI is asked; a server that is never
/// idle still asks now and then. OpenCode's is always kept so long, as it starts a server of its own to answer.
const STATUS_KEPT_BUSY: Duration = Duration::from_secs(10 * 60);

/// What a CLI last said of whether it is signed in, and when.
type Answer = (Instant, bool);

/// The sign-ins under way, by CLI, the last answers of the CLIs that are asked whether they are signed in, and the
/// CLIs whose ended sign-in was already counted: it is kept until it is closed, and the list is read every few seconds.
#[derive(Default)]
pub struct SignIns(
    tokio::sync::Mutex<HashMap<&'static str, SignIn>>,
    std::sync::Mutex<HashMap<&'static str, Answer>>,
    std::sync::Mutex<std::collections::HashSet<&'static str>>,
);

/// Where a CLI is and where its login goes, as the engines run it.
enum Cli {
    Claude(engine::claude::ClaudeConfig),
    Codex { bin: PathBuf, login_home: PathBuf },
    Antigravity { bin: PathBuf, home: PathBuf },
    OpenCode,
    /// Not on this server: the script engine runs, the CLI is not downloaded yet, or there is no home folder.
    Missing,
}

fn cli(app: &App, id: &str) -> Cli {
    let present = |bin: &Path| if bin.components().count() > 1 { engine::platform::runs(bin) } else { on_path(bin) };
    match id {
        "claude" => match &app.config.engine {
            EngineChoice::Claude(c) if present(&c.bin) => Cli::Claude(c.clone()),
            _ => Cli::Missing,
        },
        "codex" if present(&app.config.codex.bin) => {
            Cli::Codex { bin: app.config.codex.bin.clone(), login_home: app.config.codex.login_home() }
        }
        "antigravity" => {
            let Some(spec) = engine::agents::spec("antigravity") else { return Cli::Missing };
            match (app.config.agents.find(spec), engine::platform::home()) {
                (Some(bin), Some(home)) => Cli::Antigravity { bin, home },
                _ => Cli::Missing,
            }
        }
        "opencode" if engine::agents::spec("opencode").is_some_and(|spec| app.config.agents.installed(spec)) => Cli::OpenCode,
        _ => Cli::Missing,
    }
}

fn on_path(name: &Path) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|d| engine::platform::program_files(&d, name.as_os_str()).iter().any(|p| engine::platform::runs(p)))
    })
}

/// Whether the CLI holds a login. Claude Code and OpenCode are asked, unless they answered lately; the others are known
/// by their login file.
async fn signed_in(app: &App, cli: &Cli) -> bool {
    match cli {
        Cli::Claude(config) => asked(app, "claude", STATUS_KEPT, || engine::sign_in::claude_signed_in(config)).await,
        Cli::OpenCode => asked(app, "opencode", STATUS_KEPT_BUSY, || engine::sign_in::opencode_signed_in(&app.config.agents, &app.config.data_dir)).await,
        Cli::Codex { login_home, .. } => engine::sign_in::codex_login(login_home).is_file(),
        Cli::Antigravity { home, .. } => engine::sign_in::antigravity_login(home).is_file(),
        Cli::Missing => false,
    }
}

/// The answer of the CLI of `id` to whether it is signed in: its last one while that is younger than `kept`, else what
/// `ask` gives.
async fn asked<F: Future<Output = anyhow::Result<bool>>>(app: &App, id: &'static str, kept: Duration, ask: impl Fn() -> F) -> bool {
    let answers = || app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = answers().get(id).copied();
    // A turn running now may be renewing the login as the CLI is asked: the last answer stands meanwhile.
    if let Some((at, yes)) = last
        && (at.elapsed() < kept || at.elapsed() < STATUS_KEPT_BUSY && app.runners.any_running())
    {
        return yes;
    }
    // Asked twice before it counts as no answer: a CLI that is slow or busy updating gives none now and then.
    let fresh = match ask().await {
        Ok(yes) => Some(yes),
        Err(e) => {
            tracing::info!(cli = id, "did not say whether it is signed in, asking once more: {e:#}");
            ask().await.ok()
        }
    };
    let (yes, answer) = settle(last, fresh, Instant::now());
    answers().insert(id, answer);
    yes
}

/// What is shown and kept after a CLI was asked whether it is signed in. No answer is not a sign-out: the last
/// answer stands. Either way the time is kept, so a CLI that does not answer is not started again at each look.
fn settle(last: Option<Answer>, fresh: Option<bool>, now: Instant) -> (bool, Answer) {
    let yes = fresh.unwrap_or_else(|| last.is_some_and(|(_, yes)| yes));
    (yes, (now, yes))
}

fn kind(id: &str) -> Result<(&'static str, &'static str, &'static str), Failure> {
    KINDS.into_iter().find(|(k, _, _)| *k == id).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSubscription.into()))
}

fn managers_only(caller: &Caller) -> Result<(), Failure> {
    if matches!(caller.role, protocol::account::Role::Owner | protocol::account::Role::Admin) {
        Ok(())
    } else {
        Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SubscriptionsManagersOnly.into()))
    }
}

fn shown(sign_in: &SignIn) -> protocol::subscription::SignIn {
    let (url, code) = match &sign_in.prompt {
        Prompt::Code { url, code } => (url.clone(), Some(code.clone())),
        Prompt::Paste { url } => (url.clone(), None),
    };
    let (state, error) = match sign_in.state() {
        Step::Waiting => (SignInState::Waiting, None),
        Step::Checking => (SignInState::Checking, None),
        Step::Done => (SignInState::Done, None),
        Step::Failed(why) => (SignInState::Failed, Some(why)),
    };
    protocol::subscription::SignIn { url, code, state, error }
}

async fn subscription(app: &App, (id, name, cli_name): (&'static str, &'static str, &'static str)) -> Subscription {
    let cli = cli(app, id);
    let sign_in = app.sign_ins.0.lock().await.get(id).map(shown);
    // A sign-in that ended changed the answer, once: the CLI is not started again at each look while it is shown.
    let ended = sign_in.as_ref().is_some_and(|s| matches!(s.state, SignInState::Done | SignInState::Failed));
    if ended && app.sign_ins.2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id) {
        app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
        if sign_in.as_ref().is_some_and(|s| s.state == SignInState::Done) {
            app.models.sign_in_finished(id).await;
        }
    }
    let installed = !matches!(cli, Cli::Missing);
    let install_error = if installed { None } else { app.install_errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(id).cloned() };
    Subscription {
        id: id.into(),
        name: name.into(),
        cli: cli_name.into(),
        installed,
        install_error,
        signed_in: signed_in(app, &cli).await,
        sign_in,
    }
}

/// `GET /api/subscriptions`: for someone other than the owner or an admin, without a sign-in under way.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Vec<Subscription>>, Failure> {
    let manager = managers_only(&caller).is_ok();
    let mut out = vec![];
    for k in KINDS {
        let mut one = subscription(&app, k).await;
        if !manager {
            // The reason may name the server's folders.
            one.sign_in = None;
            one.install_error = None;
        }
        out.push(one);
    }
    Ok(Json(out))
}

/// `POST /api/subscriptions/{id}/sign-in`: starts a sign-in, in place of one under way, and answers once the CLI has
/// shown its link or code.
pub async fn start_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<Subscription>, Failure> {
    managers_only(&caller)?;
    let k = kind(&id)?;
    let started = match cli(&app, k.0) {
        Cli::Claude(config) => engine::sign_in::claude(&config).await,
        Cli::Codex { bin, login_home } => engine::sign_in::codex(&bin, &login_home).await,
        Cli::Antigravity { bin, home } => engine::sign_in::antigravity(&bin, &home).await,
        Cli::OpenCode => engine::sign_in::opencode(&app.config.agents, &app.config.data_dir).await,
        Cli::Missing => return Err(bad(Text::with(Key::SubscriptionNotInstalled, [("cli", k.2.to_string())]))),
    };
    let sign_in = started.map_err(|e| {
        tracing::warn!(cli = k.2, "sign-in did not start: {e:#}");
        bad(Text::Raw(format!("{e:#}")))
    })?;
    tracing::info!(cli = k.2, "sign-in started");
    {
        let mut running = app.sign_ins.0.lock().await;
        running.insert(k.0, sign_in);
        app.sign_ins.2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(k.0);
    }
    app.models.sign_in_changed(k.0).await;
    Ok(Json(subscription(&app, k).await))
}

/// `POST /api/subscriptions/{id}/code`: the code the vendor's page showed, for the CLI.
pub async fn code_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    UrlPath(id): UrlPath<String>,
    b: Body<SignInCode>,
) -> Result<Json<Subscription>, Failure> {
    managers_only(&caller)?;
    let k = kind(&id)?;
    let given = body(b)?;
    {
        let running = app.sign_ins.0.lock().await;
        let sign_in = running.get(k.0).ok_or_else(|| bad(Key::SubscriptionNoSignIn))?;
        sign_in.submit(&given.code).map_err(|e| bad(Text::Raw(format!("{e:#}"))))?;
    }
    Ok(Json(subscription(&app, k).await))
}

/// `DELETE /api/subscriptions/{id}/sign-in`: ends the sign-in under way, or forgets one that has ended.
pub async fn cancel_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    UrlPath(id): UrlPath<String>,
) -> Result<StatusCode, Failure> {
    managers_only(&caller)?;
    let k = kind(&id)?;
    app.sign_ins.0.lock().await.remove(k.0);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/subscriptions/{id}/sign-out`: ends the CLI's login, and any sign-in under way that would put one back,
/// so the bots on it stop running on that subscription.
pub async fn sign_out_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<Subscription>, Failure> {
    managers_only(&caller)?;
    let k = kind(&id)?;
    app.sign_ins.0.lock().await.remove(k.0);
    let ended = match cli(&app, k.0) {
        Cli::Claude(config) => engine::sign_in::claude_sign_out(&config).await,
        Cli::Codex { login_home, bin } => engine::sign_in::codex_sign_out(&bin, &login_home).await,
        Cli::Antigravity { home, .. } => engine::sign_in::antigravity_sign_out(&home),
        Cli::OpenCode => engine::sign_in::opencode_sign_out(&app.config.agents, &app.config.data_dir).await,
        Cli::Missing => return Err(bad(Text::with(Key::SubscriptionNotInstalled, [("cli", k.2.to_string())]))),
    };
    // The CLI's last answer may say it is signed in; whatever the sign-out did, it is asked again.
    app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(k.0);
    ended.map_err(|e| {
        tracing::warn!(cli = k.2, "sign-out did not finish: {e:#}");
        bad(Text::Raw(format!("{e:#}")))
    })?;
    tracing::info!(cli = k.2, "signed out");
    app.models.sign_in_changed(k.0).await;
    Ok(Json(subscription(&app, k).await))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_answer_keeps_the_last_one_and_waits_before_asking_again() {
        let (then, now) = (std::time::Instant::now(), std::time::Instant::now() + std::time::Duration::from_secs(90));
        assert_eq!(settle(Some((then, true)), None, now), (true, (now, true)), "signed in, then no answer");
        assert_eq!(settle(Some((then, true)), Some(false), now), (false, (now, false)), "an answer wins");
        assert_eq!(settle(None, None, now), (false, (now, false)), "nothing known yet");
    }
}
