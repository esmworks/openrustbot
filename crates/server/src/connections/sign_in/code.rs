//! Signing a connection in with a code the person enters at the service ([`crate::oauth::code`]). The code is shown only
//! to the connection's person and kept in memory; what it is asked for with never leaves the server. The tokens are
//! written once the sign-in is made, so one given up or turned down leaves the connection as it was.

use super::{asks_for, find, signed_in};
use crate::App;
use crate::api::Failure;
use crate::connections::{client_of, load, mine, private_allowed, refuse, refuse_named, refuse_why};
use crate::oauth::code::{Asked, Code, NotOffered, Refused, ask, begin as ask_for_code};
use crate::oauth::{self, State};
use i18n::{Key, Locale, Text};
use protocol::{CodeSignIn, CodeState, ConnectionAuth, Person};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The sign-ins with a code, by connection: one each, the newest.
#[derive(Default)]
pub(in crate::connections) struct Codes(Mutex<HashMap<String, Begun>>);

struct Begun {
    /// Tells this sign-in from one begun after it.
    nonce: String,
    code: String,
    url: String,
    expires_at: i64,
    /// None while it waits; then whether it was made, or why not.
    outcome: Option<Result<(), Text>>,
}

impl Codes {
    fn with<T>(&self, f: impl FnOnce(&mut HashMap<String, Begun>) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn waits(&self, connection: &str, nonce: &str) -> bool {
        self.with(|all| all.get(connection).is_some_and(|b| b.nonce == nonce && b.outcome.is_none()))
    }

    fn view(&self, connection: &str, locale: Locale) -> CodeSignIn {
        self.with(|all| {
            let Some(b) = all.get(connection) else { return CodeSignIn::default() };
            match &b.outcome {
                None => CodeSignIn { state: CodeState::Waiting, code: Some(b.code.clone()), url: Some(b.url.clone()), expires_at: Some(b.expires_at), error: None },
                Some(Ok(())) => CodeSignIn { state: CodeState::Done, ..Default::default() },
                Some(Err(why)) => CodeSignIn { state: CodeState::Failed, error: Some(why.render(locale)), ..Default::default() },
            }
        })
    }
}

/// How long the outcome of a sign-in is kept for the app that shows it.
const KEPT_FOR_MS: i64 = 60 * 60 * 1000;

fn why(refused: Refused, name: &str) -> Text {
    let named = |key| Text::with(key, [("name", name.to_owned())]);
    match refused {
        Refused::Late => Key::ConnectionCodeLate.into(),
        Refused::Declined => named(Key::ConnectionCodeDeclined),
        Refused::Disabled => named(Key::ConnectionCodeDisabled),
        Refused::Client => named(Key::ConnectionCodeClient),
        Refused::Other(text) => Text::with(Key::ConnectionSignInBroke, [("why", text)]),
    }
}

/// Starts a sign-in with a code, in place of any other of the connection's.
pub async fn begin(app: &Arc<App>, me: &Person, id: &str, locale: Locale) -> Result<CodeSignIn, Failure> {
    let row = mine(app, me, id).await?;
    if row.auth != ConnectionAuth::Oauth {
        return Err(refuse(Key::ConnectionNotOauth));
    }
    let failed = |e: anyhow::Error| match e.downcast_ref::<NotOffered>() {
        Some(_) => refuse_named(Key::ConnectionNoCode, &row.name),
        None => refuse_why(Key::ConnectionSignInFailed, &row.mask(&format!("{e:#}"))),
    };
    let mut state = find(app, &row, None).await.map_err(failed)?;
    let had = row.secrets.oauth.clone().unwrap_or_default();
    state.scope = asks_for(&state, &had, None, crate::now_ms()).0.or(state.scope);
    let code = ask_for_code(&client_of(app, &row), &state, private_allowed(app, &row.owner)).await.map_err(failed)?;
    let code = code.map_err(|r| crate::api::bad(why(r, &row.name)))?;
    let now = crate::now_ms();
    let nonce = oauth::random_token();
    let expires_at = now + i64::try_from(code.lasts.as_millis()).unwrap_or(KEPT_FOR_MS);
    app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|_, p| p.connection != row.id);
    app.connections.codes.with(|all| {
        all.retain(|_, b| b.outcome.is_none() || now - b.expires_at < KEPT_FOR_MS);
        all.insert(row.id.clone(), Begun { nonce: nonce.clone(), code: code.code.clone(), url: code.url.clone(), expires_at, outcome: None });
    });
    tokio::spawn(wait(app.clone(), row.id.clone(), me.id.clone(), nonce, state, code));
    Ok(app.connections.codes.view(&row.id, locale))
}

pub async fn state(app: &App, me: &Person, id: &str, locale: Locale) -> Result<CodeSignIn, Failure> {
    let row = mine(app, me, id).await?;
    Ok(app.connections.codes.view(&row.id, locale))
}

pub async fn end(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let row = mine(app, me, id).await?;
    give_up(app, &row.id);
    Ok(())
}

/// Drops the connection's sign-in with a code; the one asking for it sees that at its next turn and stops.
pub(crate) fn give_up(app: &App, connection: &str) {
    app.connections.codes.with(|all| all.remove(connection));
}

/// Asks the service until the code is entered, runs out or is given up.
async fn wait(app: Arc<App>, id: String, person: String, nonce: String, mut state: State, code: Code) {
    let mut stopping = app.stopping.subscribe();
    let until = tokio::time::Instant::now() + code.lasts;
    let mut every = code.every;
    let outcome = loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
        if !app.connections.codes.waits(&id, &nonce) {
            return;
        }
        let row = match load(&app, &id).await {
            Ok(Some(row)) if row.owner == person => row,
            Ok(_) => return give_up(&app, &id),
            Err(e) => {
                tracing::warn!(connection = id, "reading a connection that is signed in to: {e:#}");
                continue;
            }
        };
        match ask(&client_of(&app, &row), &mut state, &code, every).await {
            Ok(Asked::Signed) => break finish(&app, &id, &person, &nonce, &state).await,
            Ok(Asked::Refused(r)) => break Err(why(r, &row.name)),
            _ if tokio::time::Instant::now() >= until => break Err(Key::ConnectionCodeLate.into()),
            Ok(Asked::NotYet) => {}
            Ok(Asked::Slower(slower)) => every = slower,
            Err(e) => break Err(Text::with(Key::ConnectionSignInBroke, [("why", row.mask(&format!("{e:#}")))])),
        }
    };
    app.connections.codes.with(|all| {
        if let Some(b) = all.get_mut(&id).filter(|b| b.nonce == nonce) {
            b.outcome = Some(outcome);
            b.code.clear();
        }
    });
    // Told last, so an app that reads again on it finds the outcome.
    crate::connection_edit::announce(&app, &person).await;
}

/// Keeps the tokens the code was traded for, unless the sign-in was given up, or the connection's app changed, while
/// the service answered; they are then given back.
async fn finish(app: &Arc<App>, id: &str, person: &str, nonce: &str, state: &State) -> Result<(), Text> {
    let lock = app.connections.secrets_lock(id);
    let held = lock.lock().await;
    let broke = |e: String| Text::with(Key::ConnectionSignInBroke, [("why", e)]);
    let Some(row) = load(app, id).await.map_err(|e| broke(format!("{e:#}")))?.filter(|r| r.owner == person) else { return Err(Key::ConnectionNotFound.into()) };
    let same_app = row.secrets.own_client.as_ref().is_none_or(|(client, _)| *client == state.client_id);
    if !same_app || !app.connections.codes.waits(id, nonce) {
        oauth::revoke(&client_of(app, &row), state).await;
        return Err(Key::ConnectionCodeLate.into());
    }
    let mut secrets = row.secrets.clone();
    secrets.oauth = Some(State { wanted: None, ..state.clone() });
    // A client registered for signing in with codes comes back to no address: a sign-in in the browser finds its own.
    if secrets.own_client.is_none() {
        secrets.redirect = None;
    }
    signed_in(app, &row, &secrets, held).await.map(|_| ()).map_err(Text::Raw)
}
