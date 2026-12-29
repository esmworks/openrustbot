//! Signing a connection in through the service's own page, and what is done when the service says that a sign-in it
//! takes lacks a permission.

pub mod code;

use super::{Row, client_of, known, load, mine, private_allowed, read_tools, redirect_url, refuse, refuse_named, refuse_why, save_secrets};
use crate::App;
use crate::api::Failure;
use crate::connection_catalog::entry;
use crate::connection_edit::announce;
use crate::mcp_client::{self, Remote};
use crate::oauth;
use anyhow::Context;
use i18n::Key;
use protocol::{ByCode, ConnectionAuth, ConnectionStatus, Person};
use std::collections::HashMap;
use std::sync::Arc;

/// How long a sign-in that was started may be finished.
const SIGN_IN_FOR_MS: i64 = 15 * 60 * 1000;
/// How long after a sign-in that asks for more was begun another one asks for the same: a person whose browser did not
/// open presses again. Past it the provider may be one that blocks the wider sign-in without coming back to say so.
const AGAIN_FOR_MS: i64 = 2 * 60 * 1000;

/// Said when the service does not know the app's registration any more.
const AGAIN: &str = " — it does not know this app any more. Start the sign-in again: the app registers itself anew.";

/// A sign-in the person has started in the browser.
pub(super) struct Pending {
    connection: String,
    person: String,
    verifier: String,
    redirect: String,
    /// The scopes asked for when they are more than the connection's own; kept as its own once the sign-in is made.
    scope: Option<String>,
    /// Whether it went out with the client kept from an earlier sign-in rather than one registered for it.
    kept_client: bool,
    /// When the first sign-in that asked for them was begun.
    asked_at: i64,
    created_at: i64,
}

/// Finds where the connection's service signs in and the client to sign in as, for a sign-in that comes back to
/// `redirect`, or for one with a code.
async fn find(app: &App, row: &Row, redirect: Option<&str>) -> anyhow::Result<oauth::State> {
    let client = &client_of(app, row);
    let private_allowed = private_allowed(app, &row.owner);
    let secrets = &row.secrets;
    let url: reqwest::Url = row.url.parse().context("the server's address is invalid")?;
    // The server's 401 names its metadata and the scopes it wants.
    let (metadata, scope) = if crate::here_tools::all_here(row.catalog.as_deref()) {
        (None, None)
    } else {
        match mcp_client::initialize(client, &Remote { url: url.clone(), authorization: None, headers: secrets.headers.clone(), private_allowed }).await {
            Err(mcp_client::Failure::Unauthorized { resource_metadata, scope, .. }) => (resource_metadata, scope),
            _ => (None, None),
        }
    };
    // A catalog service's app is made at its provider, whose site is the one its help points to.
    let provider = row.catalog.as_deref().and_then(entry).and_then(|e| e.client.as_ref()).and_then(|c| c.help.parse::<reqwest::Url>().ok()).and_then(|u| u.host_str().map(str::to_owned));
    let own = secrets.own_client.as_ref().map(|(id, secret)| oauth::OwnClient { id: id.clone(), secret: secret.clone(), provider });
    let known = known(app, row.catalog.as_deref());
    let asked = oauth::Asked { resource_metadata: metadata.as_deref(), scope: scope.as_deref() };
    oauth::prepare(client, &url, private_allowed, asked, &known, own.as_ref(), redirect).await
}

/// Starts a sign-in: the address the person opens in the browser.
pub async fn sign_in(app: &Arc<App>, me: &Person, id: &str) -> Result<protocol::SignInUrl, Failure> {
    let row = mine(app, me, id).await?;
    if row.auth != ConnectionAuth::Oauth {
        return Err(refuse(Key::ConnectionNotOauth));
    }
    // The service would refuse it only after the person signed in there, as the app was given without its secret.
    if row.by_code() == ByCode::Only {
        return Err(refuse_named(Key::ConnectionNeedsCode, &row.name));
    }
    code::give_up(app, &row.id);
    let redirect = redirect_url(app, row.catalog.as_deref());
    let secrets = &row.secrets;
    // What the service refused for wanting more is asked for with this sign-in, and not with every one after: a provider
    // that blocks the whole sign-in for it would otherwise never let the person back in.
    let had = secrets.oauth.clone().unwrap_or_default();
    // A client registered for this redirect address is used again; anything else is found anew. A signed-out
    // connection whose last sign-in went out with it and never came back gets a new one: a service that lost its
    // registrations says so on its own page, where no one but the person sees it.
    let left = row.status == ConnectionStatus::SignedOut
        && app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().any(|p| p.connection == row.id && p.kept_client);
    let kept = secrets.oauth.as_ref().filter(|_| secrets.redirect.as_deref() == Some(redirect.as_str()));
    let reuse = kept.filter(|_| !left);
    let mut new_client = reuse.is_none();
    let state = match reuse {
        Some(s) => s.clone(),
        None => {
            match (find(app, &row, Some(&redirect)).await, kept) {
                (Ok(found), _) => found,
                // Not registered anew: the client it has may still be good, and the person only closed the page.
                (Err(_), Some(kept)) => {
                    new_client = false;
                    kept.clone()
                }
                (Err(e), None) => return Err(refuse_why(Key::ConnectionSignInFailed, &row.mask(&format!("{e:#}")))),
            }
        }
    };
    let (verifier, challenge) = oauth::pkce();
    let nonce = oauth::random_token();
    let now = crate::now_ms();
    let (widened, asked_at) = {
        let pending = app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        asks_for(&state, &had, pending.values().find(|p| p.connection == row.id), now)
    };
    let asked = oauth::State { scope: widened.clone().or(state.scope.clone()), ..state.clone() };
    let url = oauth::sign_in_url(&asked, &redirect, &nonce, &challenge)?;
    {
        // Written over the secrets as they are now: tokens renewed while the client was found stay.
        let lock = app.connections.secrets_lock(&row.id);
        let _held = lock.lock().await;
        let mut secrets = load(app, &row.id).await?.context("the connection is gone")?.secrets;
        if new_client || secrets.oauth.is_none() {
            secrets.oauth = Some(state);
        }
        if let Some(kept) = secrets.oauth.as_mut() {
            kept.wanted = None;
        }
        secrets.redirect = Some(redirect.clone());
        save_secrets(app, &row, &secrets).await?;
    }
    let mut pending = app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Only the newest sign-in of a connection may finish; old and expired ones go.
    pending.retain(|_, p| p.connection != row.id && now - p.created_at < SIGN_IN_FOR_MS);
    pending.insert(nonce, Pending { connection: row.id.clone(), person: me.id.clone(), verifier, redirect, scope: widened, kept_client: !new_client, asked_at, created_at: now });
    Ok(protocol::SignInUrl { url })
}

/// The browser comes back from a sign-in. Returns the connection's name, or what went wrong.
pub async fn finish_sign_in(app: &Arc<App>, query: &HashMap<String, String>) -> Result<String, String> {
    let nonce = query.get("state").cloned().unwrap_or_default();
    let pending = app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&nonce);
    let Some(p) = pending.filter(|p| crate::now_ms() - p.created_at < SIGN_IN_FOR_MS) else {
        return Err("This sign-in is not valid any more. Start it again from the app.".into());
    };
    if let Some(e) = query.get("error") {
        let anew = oauth::unknown_client(e)
            && client_refused(app, &p).await.unwrap_or_else(|e| {
                tracing::warn!(connection = p.connection, "cannot forget the sign-in's client: {e:#}");
                false
            });
        let why = query.get("error_description").unwrap_or(e);
        return Err(format!("The service did not sign you in: {why}{}", if anew { AGAIN } else { "" }));
    }
    let code = query.get("code").cloned().unwrap_or_default();
    // Read and written under the connection's lock, so a renewal running meanwhile does not undo the new tokens.
    let lock = app.connections.secrets_lock(&p.connection);
    let held = lock.lock().await;
    let row = match load(app, &p.connection).await {
        Ok(Some(r)) if r.owner == p.person => r,
        _ => return Err("The connection is gone.".into()),
    };
    let mut secrets = row.secrets.clone();
    let Some(state) = secrets.oauth.as_mut() else { return Err("The connection has no sign-in under way.".into()) };
    let client = &client_of(app, &row);
    if let Err(e) = oauth::exchange(client, state, &code, &p.verifier, &p.redirect).await {
        let anew = e.downcast_ref::<oauth::ClientGone>().is_some() && forget_at_sign_in(app, &row, &mut secrets).await.map_err(|e| format!("{e:#}"))?;
        return Err(row.mask(&format!("{e:#}{}", if anew { AGAIN } else { "" })));
    }
    if p.scope.is_some() {
        state.scope = p.scope;
    }
    signed_in(app, &row, &secrets, held).await
}

/// Keeps a sign-in just made and reads the connection's tools with it. Returns the connection's name, or what went
/// wrong. `held` is the connection's lock, under which `secrets` were read.
async fn signed_in(app: &Arc<App>, row: &Row, secrets: &super::Secrets, held: tokio::sync::MutexGuard<'_, ()>) -> Result<String, String> {
    save_secrets(app, row, secrets).await.map_err(|e| format!("{e:#}"))?;
    crate::connection_edit::opened(app, &row.id).await.map_err(|e| format!("{e:#}"))?;
    drop(held);
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.id);
    let read = read_tools(app, &row.id).await;
    // The status changed either way: connected, or the reason the tools could not be read.
    announce(app, &row.owner).await;
    if let Err(e) = read {
        return Err(format!("Signed in, but the tools cannot be read: {e:#}"));
    }
    // A server that refuses the new token is kept in the row, not returned: the page says what the app will show.
    match load(app, &row.id).await {
        Ok(Some(now)) if now.status == ConnectionStatus::Connected => {}
        Ok(Some(now)) => return Err(format!("Signed in, but the tools cannot be read: {}", now.error.as_deref().unwrap_or("the service refused."))),
        Ok(None) => return Err("The connection is gone.".into()),
        Err(e) => return Err(format!("{e:#}")),
    }
    crate::connection_requests::changed(app, &row.owner).await;
    Ok(row.name.clone())
}

/// The service sent the browser back saying it does not know the client the sign-in `p` went out with. Whether the next
/// one gets another.
async fn client_refused(app: &App, p: &Pending) -> anyhow::Result<bool> {
    let lock = app.connections.secrets_lock(&p.connection);
    let _held = lock.lock().await;
    let Some(row) = load(app, &p.connection).await?.filter(|r| r.owner == p.person) else { return Ok(false) };
    forget_at_sign_in(app, &row, &mut row.secrets.clone()).await
}

/// [`forget_client`] after a sign-in the service refused, unless the connection works: a service may refuse only what
/// this sign-in asked for more, and a new registration would take the place of the tokens in use. Once the client is
/// gone for good, renewing them tells.
async fn forget_at_sign_in(app: &App, row: &Row, secrets: &mut super::Secrets) -> anyhow::Result<bool> {
    if row.status == ConnectionStatus::Connected {
        return Ok(false);
    }
    forget_client(app, row, secrets).await
}

/// Has the next sign-in find its client anew, as the service does not know this one any more. The rest stays: the
/// scopes the next sign-in asks for are read from it. False for a client the person gave: that one is theirs to put
/// right, and no other is found for it. Called under the connection's lock.
pub(super) async fn forget_client(app: &App, row: &Row, secrets: &mut super::Secrets) -> anyhow::Result<bool> {
    if secrets.own_client.is_some() {
        return Ok(false);
    }
    secrets.redirect = None;
    save_secrets(app, row, secrets).await?;
    Ok(true)
}

/// The scopes in `have` and those in `more`, each once.
fn joined(have: Option<&str>, more: &str) -> String {
    let mut all: Vec<&str> = have.unwrap_or_default().split_whitespace().collect();
    for scope in more.split_whitespace() {
        if !all.contains(&scope) {
            all.push(scope);
        }
    }
    all.join(" ")
}

/// The scopes a sign-in with `state` asks for when they are more than its own, and since when they are asked for: those
/// the service wanted of the connection as it was, `had`, and those of the sign-in `before` it when that was begun just
/// now. A sign-in that named none got the server's usual ones, which naming only the new would lose, so those it was
/// given are named.
fn asks_for(state: &oauth::State, had: &oauth::State, before: Option<&Pending>, now: i64) -> (Option<String>, i64) {
    let again = before.filter(|p| p.scope.is_some() && now - p.asked_at < AGAIN_FOR_MS);
    let more: Vec<&str> = [again.and_then(|p| p.scope.as_deref()), had.wanted.as_deref()].into_iter().flatten().collect();
    if more.is_empty() {
        return (None, now);
    }
    let own = state.scope.as_deref().or(had.scope.as_deref()).or(had.granted.as_deref());
    let asked_at = again.filter(|_| had.wanted.is_none()).map_or(now, |p| p.asked_at);
    (Some(joined(own, &more.join(" "))), asked_at)
}

/// Keeps the scopes the service wants for the connection's next sign-in. Whether there is one the sign-in it has did not
/// ask for.
pub(super) async fn want(app: &App, id: &str, scope: Option<&str>) -> anyhow::Result<bool> {
    let lock = app.connections.secrets_lock(id);
    let _held = lock.lock().await;
    let row = load(app, id).await?.context("the connection is gone")?;
    let mut secrets = row.secrets.clone();
    let (Some(state), Some(scope)) = (secrets.oauth.as_mut(), scope) else { return Ok(false) };
    let asked: Vec<&str> = state.scope.as_deref().unwrap_or_default().split_whitespace().collect();
    let new: Vec<&str> = scope.split_whitespace().filter(|s| !asked.contains(s)).collect();
    if new.is_empty() {
        return Ok(false);
    }
    let wanted = joined(state.wanted.as_deref(), &new.join(" "));
    if state.wanted.as_deref() != Some(wanted.as_str()) {
        state.wanted = Some(wanted);
        save_secrets(app, &row, &secrets).await?;
    }
    Ok(true)
}

/// What the bot is told when the service refused one call for a permission the connection lacks. The connection stays
/// as it is: the service took the sign-in, so the rest of its tools work, and signing it out would take them from every
/// bot for one call.
/// `more` is whether the next sign-in asks for something new.
pub(super) fn lacking(row: &Row, more: bool) -> String {
    let name = &row.name;
    let mend = match row.auth {
        ConnectionAuth::Oauth if more => "If the person wants it done from here, they sign in to it again in Settings › Connections, which asks for that permission too.",
        ConnectionAuth::Oauth => {
            "Its sign-in did not get that permission. Signing in again in Settings › Connections helps only if the person allows it there and the service lets this app have it; else they do this step in the service itself."
        }
        _ => "The person can give the connection a token that has it, in Settings › Connections.",
    };
    format!("{name} refused this call: it needs a permission the connection does not have. The connection still works for its other tools. {mend}")
}

#[cfg(test)]
mod tests {
    use super::{AGAIN_FOR_MS, Pending, asks_for, joined};
    use crate::oauth::State;

    fn scope(s: &str) -> Option<String> {
        Some(s.to_owned())
    }

    #[test]
    fn a_sign_in_that_named_no_scopes_keeps_what_it_was_given_when_it_asks_for_more() {
        let had = State { granted: scope("mail.read"), ..Default::default() };
        assert_eq!(asks_for(&had, &had, None, 5).0, None);
        let had = State { wanted: scope("mail.send"), ..had };
        assert_eq!(asks_for(&had, &had, None, 5), (scope("mail.read mail.send"), 5));
        // What the service names as the client is registered anew is asked for too.
        let anew = State { scope: scope("mail.read profile"), ..Default::default() };
        assert_eq!(asks_for(&anew, &had, None, 5).0, scope("mail.read profile mail.send"));
    }

    #[test]
    fn a_sign_in_pressed_again_asks_for_the_same_but_not_for_good() {
        let state = State { scope: scope("mail.read"), ..Default::default() };
        let before = Pending {
            connection: "c".into(),
            kept_client: true,
            person: "p".into(),
            verifier: String::new(),
            redirect: String::new(),
            scope: scope("mail.read mail.send"),
            asked_at: 10,
            created_at: 10,
        };
        // It counts from the first press, or pressing on would never end it.
        assert_eq!(asks_for(&state, &state, Some(&before), 20), (scope("mail.read mail.send"), 10));
        assert_eq!(asks_for(&state, &state, Some(&before), 10 + AGAIN_FOR_MS).0, None);
    }

    #[test]
    fn a_scope_is_asked_for_once() {
        assert_eq!(joined(Some("mail.read mail.send"), "mail.send files.read"), "mail.read mail.send files.read");
        assert_eq!(joined(None, "files.read"), "files.read");
    }
}
