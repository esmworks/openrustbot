//! The server's sign-ins to the people's subscriptions, started from the desktop app: Claude Code to Claude, Codex to
//! ChatGPT, Antigravity to Google ([`engine::sign_in`]). Each CLI keeps one login on the server for every bot on it,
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

/// The CLIs, by the engine that uses each: its id, the subscription and the CLI.
const KINDS: [(&str, &str, &str); 3] = [("claude", "Claude", "Claude Code"), ("codex", "ChatGPT", "Codex"), ("antigravity", "Google", "Antigravity")];

/// How long Claude Code's answer to whether it is signed in is kept: the page asks every few seconds while a sign-in
/// runs, and each answer starts the CLI.
const CLAUDE_STATUS_KEPT: std::time::Duration = std::time::Duration::from_secs(60);
/// How long it is kept while turns run, which may be renewing the login as the CLI is asked; a server that is never
/// idle still asks now and then.
const CLAUDE_STATUS_KEPT_BUSY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The sign-ins under way, by CLI, Claude Code's last answer to whether it is signed in, and the CLIs whose ended
/// sign-in was already counted: it is kept until it is closed, and the list is read every few seconds.
#[derive(Default)]
pub struct SignIns(
    tokio::sync::Mutex<HashMap<&'static str, SignIn>>,
    std::sync::Mutex<Option<(std::time::Instant, bool)>>,
    std::sync::Mutex<std::collections::HashSet<&'static str>>,
);

/// Where a CLI is and where its login goes, as the engines run it.
enum Cli {
    Claude { bin: PathBuf, config_dir: Option<PathBuf> },
    Codex { bin: PathBuf, login_home: PathBuf },
    Antigravity { bin: PathBuf, home: PathBuf },
    /// Not on this server: the script engine runs, the CLI is not downloaded yet, or there is no home folder.
    Missing,
}

fn cli(app: &App, id: &str) -> Cli {
    let present = |bin: &Path| if bin.components().count() > 1 { engine::platform::runs(bin) } else { on_path(bin) };
    match id {
        "claude" => match &app.config.engine {
            EngineChoice::Claude(c) if present(&c.bin) => Cli::Claude { bin: c.bin.clone(), config_dir: c.config_dir.clone() },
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
        _ => Cli::Missing,
    }
}

fn on_path(name: &Path) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|d| engine::platform::program_files(&d, name.as_os_str()).iter().any(|p| engine::platform::runs(p)))
    })
}

/// Whether the CLI holds a login. Claude Code is asked, unless it answered lately; the others are known by their login
/// file.
async fn signed_in(app: &App, cli: &Cli) -> bool {
    match cli {
        Cli::Claude { bin, config_dir } => {
            // A turn running now may be renewing the login as the CLI is asked: the last answer stands meanwhile.
            if let Some((at, yes)) = *app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                && (at.elapsed() < CLAUDE_STATUS_KEPT || at.elapsed() < CLAUDE_STATUS_KEPT_BUSY && app.runners.any_running())
            {
                return yes;
            }
            // Asked twice before it counts as no answer: a CLI that is slow or busy updating gives none now and then.
            let fresh = match engine::sign_in::claude_signed_in(bin, config_dir.as_deref()).await {
                Ok(yes) => Some(yes),
                Err(e) => {
                    tracing::info!("Claude Code did not say whether it is signed in, asking once more: {e:#}");
                    engine::sign_in::claude_signed_in(bin, config_dir.as_deref()).await.ok()
                }
            };
            let mut last = app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let (yes, kept) = settle(*last, fresh, std::time::Instant::now());
            *last = Some(kept);
            yes
        }
        Cli::Codex { login_home, .. } => engine::sign_in::codex_login(login_home).is_file(),
        Cli::Antigravity { home, .. } => engine::sign_in::antigravity_login(home).is_file(),
        Cli::Missing => false,
    }
}

/// What is shown and kept after Claude Code was asked whether it is signed in. No answer is not a sign-out: the last
/// answer stands. Either way the time is kept, so a CLI that does not answer is not started again at each look.
fn settle(last: Option<(std::time::Instant, bool)>, fresh: Option<bool>, now: std::time::Instant) -> (bool, (std::time::Instant, bool)) {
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
    // A sign-in that ended changed the answer, once: Claude Code is not started again at each look while it is shown.
    let ended = sign_in.as_ref().is_some_and(|s| matches!(s.state, SignInState::Done | SignInState::Failed));
    if ended && app.sign_ins.2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id) {
        if id == "claude" {
            app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        }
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
        Cli::Claude { bin, config_dir } => engine::sign_in::claude(&bin, config_dir.as_deref()).await,
        Cli::Codex { bin, login_home } => engine::sign_in::codex(&bin, &login_home).await,
        Cli::Antigravity { bin, home } => engine::sign_in::antigravity(&bin, &home).await,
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
        Cli::Claude { bin, config_dir } => engine::sign_in::claude_sign_out(&bin, config_dir.as_deref()).await,
        Cli::Codex { login_home, bin } => engine::sign_in::codex_sign_out(&bin, &login_home).await,
        Cli::Antigravity { home, .. } => engine::sign_in::antigravity_sign_out(&home),
        Cli::Missing => return Err(bad(Text::with(Key::SubscriptionNotInstalled, [("cli", k.2.to_string())]))),
    };
    // Claude Code's last answer may say it is signed in; whatever the sign-out did, it is asked again.
    if k.0 == "claude" {
        app.sign_ins.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    }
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
