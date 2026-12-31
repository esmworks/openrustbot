//! Someone invited to one bot: its owner writes an address on the bot's page, and whoever accepts the invite talks with
//! that bot and has nothing else on the server. A full member would also make bots of their own on the server's
//! subscriptions and see what is open to everyone, which is more than sharing one bot with a colleague asks for.
//!
//! The account service knows members and admins only, so a guest is a member there and this server keeps that they came
//! for a bot (`people.guest`). The invite names a person made here beforehand, with the bot shared with them already,
//! so whoever accepts it is that person. What a guest may change is a list ([`may`]): a route added later is closed to
//! them until someone puts it there. What they may read is each person's own already, but for the few places that tell
//! of others ([`people_for`], `Hub::shows`).

use crate::access::Caller;
use crate::api::{AppState, Body, Failure, bad, body, own_bot, who_is};
use crate::{App, hosted, new_id};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use i18n::{Key, Text};
use protocol::account::{NewInvite, Role, TicketClaims};
use protocol::{ErrorCode, InviteGuest, PersonInfo, ServerMsg, ShareLevel};
use std::collections::HashSet;

/// The longest address taken, as mail itself allows.
const EMAIL_MAX: usize = 254;

/// One invite at a time, so an address sent twice at once does not make two people.
static INVITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The routes a guest may change something through: talking with the bot, and their own tasks, reminders,
/// profile, devices and notices.
const OPEN: &[(&str, &[Method])] = &[
    ("/api/chats/{chat}/messages", &[Method::POST]),
    ("/api/chats/{chat}/stop", &[Method::POST]),
    ("/api/chats/{chat}/background/{work}/stop", &[Method::POST]),
    ("/api/chats/{chat}/continue", &[Method::POST]),
    ("/api/chats/{chat}/fresh", &[Method::POST]),
    ("/api/chats/{chat}/next", &[Method::POST]),
    ("/api/chats/{chat}/typing", &[Method::POST]),
    ("/api/chats/{chat}/read", &[Method::PUT]),
    ("/api/chats/{chat}/pin", &[Method::PUT]),
    ("/api/chats/{chat}/activity", &[Method::PUT]),
    ("/api/chats/{chat}", &[Method::PATCH, Method::DELETE]),
    ("/api/messages/{message}", &[Method::DELETE]),
    ("/api/messages/{message}/reaction", &[Method::PUT]),
    ("/api/messages/{message}/rewind", &[Method::POST]),
    ("/api/messages/{message}/now", &[Method::POST]),
    ("/api/messages/{message}/fork", &[Method::POST]),
    ("/api/bots/{bot}/chats", &[Method::POST, Method::DELETE]),
    // The folders are each person's own, of what their own chats with the bot hold.
    ("/api/bots/{bot}/library/folders", &[Method::POST]),
    ("/api/threads/{id}/stop", &[Method::POST]),
    ("/api/cards/{card}/answer", &[Method::POST]),
    ("/api/cards/{card}/skip", &[Method::POST]),
    ("/api/files", &[Method::POST]),
    // What stands on their own Today and Tasks pages.
    ("/api/tasks", &[Method::POST]),
    ("/api/tasks/{task}", &[Method::PATCH, Method::DELETE]),
    ("/api/tasks/{task}/comments", &[Method::POST]),
    ("/api/promises/{id}/done", &[Method::POST]),
    ("/api/loose-ends/{id}/done", &[Method::POST]),
    ("/api/loose-ends/{id}/later", &[Method::POST]),
    ("/api/followups/{id}", &[Method::DELETE]),
    ("/api/memory-flags/{id}/answer", &[Method::POST]),
    ("/api/memory-flags/{id}/dismiss", &[Method::POST]),
    ("/api/transcribe", &[Method::POST]),
    ("/api/speech", &[Method::POST]),
    ("/api/places", &[Method::PUT]),
    ("/api/profile", &[Method::PUT]),
    ("/api/profile/photo", &[Method::PUT]),
    ("/api/push/device", &[Method::PUT]),
    ("/api/push/devices/{device}", &[Method::PATCH, Method::DELETE]),
    ("/api/push/mutes/{bot}", &[Method::PUT, Method::DELETE]),
    ("/api/push/away", &[Method::PUT]),
    ("/api/push/choices", &[Method::PUT]),
    ("/api/push/computer", &[Method::POST]),
    ("/api/push/test", &[Method::POST]),
    ("/api/sessions/{session}", &[Method::DELETE]),
    // The app tells of its own crash and would try again until it is taken.
    ("/api/problems/crashes", &[Method::POST]),
];

/// The WebSockets a guest may open: the live feed and a voice call with the bot. A socket is asked for with a GET but may
/// do more than read, as the ones that lend a computer or work a bot's screen.
const SOCKETS: &[&str] = &[protocol::WS_PATH, "/api/chats/{chat}/call"];

/// Whether a guest's request goes on: `path` is the route as it is written, none when it is not known, and `socket` says
/// that it asks for a WebSocket.
pub(crate) fn may(method: &Method, path: Option<&str>, socket: bool) -> bool {
    if socket {
        return path.is_some_and(|path| SOCKETS.contains(&path));
    }
    if matches!(*method, Method::GET | Method::HEAD) {
        return true;
    }
    path.is_some_and(|path| OPEN.iter().any(|(open, methods)| *open == path && methods.contains(method)))
}

/// What a guest is told where they may not go.
pub(crate) fn only_talks() -> Failure {
    Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::GuestOnlyTalks.into())
}

/// The people `person` is told of: everyone on the server, or, for a guest, themselves and whose bots they talk with.
pub(crate) async fn people_for(app: &App, person: &str) -> anyhow::Result<Vec<PersonInfo>> {
    let mut people = crate::access::people(app).await?;
    if app.hub.is_guest(person) {
        let owners: HashSet<String> = app.hub.bots(person).await?.into_iter().filter_map(|b| b.owner).collect();
        people.retain(|p| p.id == person || owners.contains(&p.id));
    }
    Ok(people)
}

/// The address as it is compared: mail servers take no notice of its letters' case.
fn address(given: &str) -> Option<String> {
    let email = given.trim().to_lowercase();
    let (name, host) = email.split_once('@')?;
    let whole = !name.is_empty() && !host.is_empty() && !host.contains('@') && email.len() <= EMAIL_MAX && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    whole.then_some(email)
}

/// `POST /api/bots/{bot}/guests`: shares the bot with whoever has the address, to talk with. Someone here already just
/// gets the bot; anyone else is sent an invite, and once more when they are asked for again on the same bot.
async fn invite(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    headers: HeaderMap,
    b: Body<InviteGuest>,
) -> Result<Json<protocol::Bot>, Failure> {
    let me = &caller.person;
    let email = address(&body(b)?.email).ok_or_else(|| bad(Key::GuestEmail))?;
    let found = own_bot(&app, me, &bot).await?;
    if found.assistant {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::AssistantPrivate.into()));
    }
    let _one = INVITING.lock().await;
    // Asked first: it refuses those who may not invite, and a server that is not linked, before anything is made.
    let waiting = hosted::invites(&app, &caller).await?.invites;
    let known: Option<(String, bool)> = sqlx::query_as("SELECT id, account IS NOT NULL FROM people WHERE email = ? AND removed_at IS NULL ORDER BY account IS NULL LIMIT 1")
        .bind(&email)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let shared = |person: &str| found.shares.iter().any(|s| s.person.as_deref() == Some(person));
    let person = match known {
        Some((id, _)) if id == me.id => return Err(bad(Key::BotYours)),
        Some((id, true)) => id,
        Some((id, false)) => {
            let sent: Vec<_> = waiting.iter().filter(|i| i.person.as_deref() == Some(id.as_str())).collect();
            if shared(&id) || sent.is_empty() || sent.iter().any(|i| i.undelivered) {
                for old in sent {
                    hosted::revoke_invite(&app, &caller, &old.id).await?;
                }
                send_again(&app, &caller, &email, &id, &headers).await?;
            }
            id
        }
        None => {
            let name = email.split('@').next().unwrap_or(&email);
            // Someone invited before and taken back is the same person: they may have accepted that invite meanwhile.
            let before = app.hub.dropped_guest(&email).await?;
            if let Some(id) = &before {
                close(&app, id).await?;
            }
            let again = before.is_some();
            let id = before.unwrap_or_else(new_id);
            app.hub.add_guest(&id, name, &email).await?;
            let sent = if again { send_again(&app, &caller, &email, &id, &headers).await } else { send(&app, &caller, &email, &id, &headers).await };
            if let Err(e) = sent {
                app.hub.drop_guest(&id).await?;
                return Err(e);
            }
            id
        }
    };
    // Read again: the list may have changed while the account service answered.
    let mut shares = named(&own_bot(&app, me, &bot).await?);
    let updated = if shares.iter().any(|(p, _)| *p == person) {
        own_bot(&app, me, &bot).await?
    } else {
        shares.push((person.clone(), ShareLevel::Talk));
        let updated = app.hub.set_shares(&bot, &shares).await?;
        crate::access_log::record(&app, Some(&who_is(me)), "bot.sharing", &bot, Some(&updated.name), &[format!("{person}:talk")]).await;
        updated
    };
    app.hub.publish(ServerMsg::PeopleChanged);
    Ok(Json(updated))
}

/// Sends the invite in the language its sender reads the app in.
async fn send(app: &App, caller: &Caller, email: &str, person: &str, headers: &HeaderMap) -> Result<(), Failure> {
    let lang = headers.get(header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()).map(|v| if v.trim_start().starts_with("tr") { "tr" } else { "en" });
    let new = NewInvite { email: email.to_owned(), role: Role::Member, person: Some(person.to_owned()) };
    hosted::invite(app, caller, &new, lang).await?;
    crate::access_log::record(app, Some(&who_is(&caller.person)), "person.invited", person, None, &[]).await;
    Ok(())
}

/// The same for someone invited before. Whoever accepted that invite and has not opened the app since needs no other:
/// the account says so, and what is shared with them waits here.
async fn send_again(app: &App, caller: &Caller, email: &str, person: &str, headers: &HeaderMap) -> Result<(), Failure> {
    match send(app, caller, email, person, headers).await {
        Err(Failure(_, _, Text::Key(Key::InviteAlreadyMember, _))) => Ok(()),
        sent => sent,
    }
}

/// Who a bot is shared with, as the hub keeps it.
fn named(bot: &protocol::Bot) -> Vec<(String, ShareLevel)> {
    bot.shares.iter().map(|s| (s.person.clone().unwrap_or_else(|| "*".into()), s.level)).collect()
}

/// One ticket at a time, so two of someone who returns do not close and open the same shares across each other.
pub(crate) static COMING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What a ticket says of how its person came, read before they are let in.
#[derive(Default)]
pub(crate) struct Coming {
    /// Someone known here under their account, with another membership than the one they had: they were taken off, here
    /// or on the account's own page, and accepted a new invite since. The membership tells it and not `removed_at`,
    /// as the account does not say who was taken off there, and linking the server anew takes everyone off for a while.
    pub back: bool,
    /// The invite they came with was for a bot. One that names somebody no longer here counts as one: only invites to a
    /// bot are taken back with their person, and too little is put right with "Make member".
    pub for_bot: bool,
    /// The person the invite was made for, while what waits for them is not handed over yet.
    pub waiting: Option<String>,
    /// The address the invite went to.
    pub email: Option<String>,
}

/// Reads how the person of a ticket came, and closes what was open to someone who returns for a bot alone. Closed
/// before they are let in: when it fails halfway they are still outside, and the next ticket does it again.
pub(crate) async fn coming(app: &App, claims: &TicketClaims) -> anyhow::Result<Coming> {
    if claims.role == Role::Owner {
        return Ok(Coming::default());
    }
    let mut out = Coming::default();
    if let Some(named) = claims.person.as_deref() {
        let row: Option<(bool, bool, Option<String>)> =
            sqlx::query_as("SELECT guest = 1, account IS NULL AND removed_at IS NULL, email FROM people WHERE id = ?").bind(named).fetch_optional(&app.hub.read).await?;
        (out.for_bot, out.waiting, out.email) = match row {
            None => (true, None, None),
            Some((true, waits, email)) => (true, waits.then(|| named.to_owned()), email),
            Some((false, ..)) => (false, None, None),
        };
    }
    let known: Option<(String, bool)> = sqlx::query_as(
        "SELECT id, member IS NOT ? AND (member IS NOT NULL OR removed_at IS NOT NULL) FROM people WHERE account = ? AND role != 'owner'",
    )
    .bind(&claims.mid)
    .bind(&claims.sub)
    .fetch_optional(&app.hub.read)
    .await?;
    if let Some((person, back)) = known {
        out.back = back;
        if back && out.for_bot {
            close(app, &person).await?;
        }
    }
    Ok(out)
}

/// Closes what was open to someone: their group chats, spaces and shares go. The bots they had stay as they are but do
/// not wake on their own; their routines and reminders stopped when they were taken off and would start again unseen.
async fn close(app: &App, person: &str) -> anyhow::Result<()> {
    app.hub.leave_all(person).await?;
    let own: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE owner = ? AND paused_at IS NULL").bind(person).fetch_all(&app.hub.read).await?;
    for bot in own {
        app.hub.update_bot(&bot, &protocol::UpdateBot { paused: Some(true), ..Default::default() }).await?;
    }
    for bot in shared_with(app, person).await? {
        let Some((_, found)) = app.hub.bot(&bot).await? else { continue };
        let left: Vec<_> = named(&found).into_iter().filter(|(p, _)| p != person).collect();
        app.hub.set_shares(&bot, &left).await?;
    }
    Ok(())
}

/// An invite accepted by someone this server knew under their account already: what waited for the invited person is
/// theirs. The invited person goes last, so a handing over that failed halfway is done again with the next ticket.
pub(crate) async fn settle(app: &App, invited: &str, person: &str) -> anyhow::Result<()> {
    for bot in shared_with(app, invited).await? {
        let Some((_, found)) = app.hub.bot(&bot).await? else { continue };
        let mut shares = named(&found);
        let has = shares.iter().any(|(p, _)| p == person);
        shares.retain(|(p, _)| p != invited);
        if !has {
            shares.push((person.to_owned(), ShareLevel::Talk));
        }
        app.hub.set_shares(&bot, &shares).await?;
    }
    app.hub.drop_guest(invited).await
}

async fn shared_with(app: &App, person: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT bot FROM bot_shares WHERE person = ?").bind(person).fetch_all(&app.hub.read).await?)
}

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route("/api/bots/{bot}/guests", axum::routing::post(invite))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guest_changes_only_what_is_listed() {
        assert!(may(&Method::POST, Some("/api/chats/{chat}/messages"), false));
        assert!(may(&Method::GET, Some("/api/settings"), false), "reading is each person's own");
        for (method, path) in [
            (Method::POST, "/api/bots"),
            (Method::PATCH, "/api/bots/{bot}"),
            (Method::PUT, "/api/bots/{bot}/shares"),
            (Method::POST, "/api/bots/{bot}/guests"),
            (Method::PUT, "/api/chats/{chat}/messages"),
            (Method::POST, "/api/chats/{chat}/goal"),
            (Method::POST, "/api/a/route/added/later"),
        ] {
            assert!(!may(&method, Some(path), false), "{method} {path}");
        }
        assert!(!may(&Method::POST, None, false));
        assert!(may(&Method::GET, Some(protocol::WS_PATH), true) && may(&Method::GET, Some(&protocol::call_path("{chat}")), true));
        for path in [protocol::computer::THIS_MAC_PATH, protocol::computer::ENGINE_PATH, protocol::computer::EGRESS_PATH] {
            assert!(!may(&Method::GET, Some(path), true), "{path}");
        }
    }

    #[test]
    fn an_address_is_one_whole_word_with_an_at() {
        assert_eq!(address(" Kivanc@Example.com ").as_deref(), Some("kivanc@example.com"));
        for wrong in ["", "kivanc", "@example.com", "kivanc@", "a@b@c", "a b@example.com"] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }
}
