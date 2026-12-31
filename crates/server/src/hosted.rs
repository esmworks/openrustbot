//! The openrustbot.com account. A server links to it with an install code its owner made there: it chooses its own id,
//! makes an Ed25519 key, signs the code with it and gets a machine token back. People come with tickets the account
//! signs for this server. The account tells a server that someone's access changed only by raising an access counter
//! (`epoch`), which the server reads with a ticket of its own, so every session made from a ticket signed before the
//! counter rose is ended, and its device comes back with a new ticket if it still may.

use crate::access::{Caller, Kind, Link, LinkState, SEAL_BOUND, access_changed, fetch_keys, forget_link, new_session};
use crate::api::Failure;
use crate::{App, new_id, now_ms};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ed25519_dalek::{Signer as _, SigningKey};
use i18n::{Key, Text};
use protocol::account::{EditMember, HostInviteMade, HostInvites, NewInvite, Role, TICKET_REFRESH_S, TicketClaims};
use protocol::{DeviceToken, ErrorCode, LinkStatus, ServerMsg, TicketDevice};
use serde::Deserialize;
use sqlx::Row;
use std::sync::Arc;
use std::time::Instant;

/// The account service of openrustbot.com, which also signs its tickets (`iss`).
pub const DEFAULT_SERVICE: &str = "https://api.openrustbot.com";

/// What the account service answers on a refusal: `{"error":"<code>"}`.
#[derive(Deserialize)]
struct Refusal {
    error: String,
}

/// An install code as the account shows it, `XXXXX-XXXXX-XXXXX-XXXXX`, dashes optional. A link token of the server's
/// own account service is 43 base64url characters, so the two are never mistaken for each other.
pub fn is_install_code(text: &str) -> bool {
    let groups: Vec<&str> = text.trim().split('-').collect();
    let joined: String = groups.concat();
    let shaped = groups.len() == 1 || (groups.len() == 4 && groups.iter().all(|g| g.len() == 5));
    shaped && joined.len() == 20 && joined.chars().all(|c| c.is_ascii_alphanumeric())
}

/// What the server signs to redeem a code: `leafbot-claim:<id>:<code>`, the code in capitals without spaces or dashes.
pub fn claim_message(host_id: &str, code: &str) -> String {
    let code: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_uppercase();
    format!("leafbot-claim:{host_id}:{code}")
}

/// The Ed25519 public key as the account keeps it: raw, base64url.
pub fn public_key(key: &SigningKey) -> String {
    B64.encode(key.verifying_key().to_bytes())
}

fn bad(message: impl Into<Text>) -> Failure {
    Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message.into())
}

fn forbidden(message: impl Into<Text>) -> Failure {
    Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, message.into())
}

fn unauthorized(message: impl Into<Text>) -> Failure {
    Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, message.into())
}

/// The id this server has on openrustbot.com, made the first time and kept after an unlink.
async fn host_id(app: &App) -> anyhow::Result<String> {
    let kept: Option<String> = sqlx::query_scalar("SELECT host_id FROM host_identity").fetch_optional(&app.hub.read).await?;
    if let Some(id) = kept {
        return Ok(id);
    }
    let id = new_id();
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO host_identity (id, host_id) VALUES (1, ?) ON CONFLICT (id) DO NOTHING").bind(&id).execute(&mut *w).await?;
    Ok(sqlx::query_scalar("SELECT host_id FROM host_identity").fetch_one(&mut *w).await?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claimed {
    host_id: String,
    machine_token: String,
    /// The account user who made the code, who becomes the server's owner.
    owner_id: String,
}

/// Links the server with an install code: a new key each time, so a key from before an unlink is worth nothing.
pub async fn link(app: &App, service: &str, code: &str) -> Result<LinkStatus, Failure> {
    // Read first: once the code is redeemed it is spent, and on a server linked before the account already holds the
    // new key, so nothing after the claim may fail for want of the keys.
    let (jwks, text) = fetch_keys(app, service).await.map_err(|e| bad(Text::with(Key::AccountServiceKeys, [("why", e.to_string())])))?;
    let id = host_id(app).await?;
    let key = SigningKey::from_bytes(&rand::random::<[u8; 32]>());
    let signature = key.sign(claim_message(&id, code).as_bytes());
    let request = serde_json::json!({
        "code": code.trim(),
        "hostId": id,
        "publicKey": public_key(&key),
        "signature": B64.encode(signature.to_bytes()),
        "desktop": app.config.local,
    });
    let response = app
        .http
        .post(format!("{service}/v1/host/claim"))
        .json(&request)
        .send()
        .await
        .map_err(|e| bad(Text::with(Key::AccountServiceUnreachable, [("why", e.to_string())])))?;
    let status = response.status();
    if !status.is_success() {
        let code = response.json::<Refusal>().await.map(|r| r.error).unwrap_or_default();
        return Err(bad(match (status.as_u16(), code.as_str()) {
            (409, _) | (_, "host_taken") => Key::InstallCodeOtherOwner,
            (429, _) => Key::AccountServiceBusy,
            (400 | 404, _) => Key::InstallCodeRefused,
            _ => Key::AccountServiceRefused,
        }));
    }
    let claimed: Claimed = response.json().await.map_err(|e| bad(Text::with(Key::AccountServiceAnswer, [("why", e.to_string())])))?;
    if claimed.host_id != id {
        return Err(bad(Text::with(Key::AccountServiceAnswer, [("why", "it named another server".to_owned())])));
    }
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
        sqlx::query(
            "INSERT INTO account_link (id, kind, service, issuer, server, secret, host_key, jwks, linked_at) VALUES (1, 'openrustbot', ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(service)
        .bind(service)
        .bind(&id)
        .bind(app.secrets.seal(&claimed.machine_token, SEAL_BOUND))
        .bind(app.secrets.seal(&B64.encode(key.to_bytes()), SEAL_BOUND))
        .bind(&text)
        .bind(now_ms())
        .execute(&mut *tx)
        .await
        .map_err(anyhow::Error::from)?;
        // The account's owner is the server's owner.
        sqlx::query("UPDATE people SET account = NULL WHERE account = ? AND id != ?")
            .bind(&claimed.owner_id)
            .bind(&app.owner.id)
            .execute(&mut *tx)
            .await
            .map_err(anyhow::Error::from)?;
        sqlx::query("UPDATE people SET account = ?, removed_at = NULL WHERE id = ?")
            .bind(&claimed.owner_id)
            .bind(&app.owner.id)
            .execute(&mut *tx)
            .await
            .map_err(anyhow::Error::from)?;
        tx.commit().await.map_err(anyhow::Error::from)?;
    }
    let verifier = Arc::new(ticket::Verifier::new(service, &id, &jwks));
    *app.link.lock().await = LinkState {
        link: Some(Link {
            kind: Kind::Openrustbot,
            service: service.to_owned(),
            issuer: service.to_owned(),
            server: id,
            secret: claimed.machine_token,
            host_key: Some(key),
            verifier,
            keys_read: Some(Instant::now()),
            reported: None,
        }),
        checked_at: None,
        error: None,
    };
    if let Err(e) = poll(app).await {
        tracing::warn!("reading the access counter after linking failed: {e:#}");
    }
    Ok(crate::access::status(app).await)
}

#[derive(Deserialize)]
struct HostTicket {
    /// The ticket itself, which the server shows the relay to say hello as itself.
    #[serde(default)]
    ticket: String,
    epoch: u64,
}

/// Takes a ticket for the server itself, which carries the access counter, and ends what an older counter let in.
/// A refusal of the token means the account no longer knows the server, so the link goes; the server keeps its id.
pub async fn poll(app: &App) -> anyhow::Result<()> {
    host_ticket(app).await.map(|_| ())
}

/// [`poll`], and the ticket it took: `None` when the server is not linked or the link just went.
pub(crate) async fn host_ticket(app: &App) -> anyhow::Result<Option<String>> {
    let (service, token, keys_old) = {
        let state = app.link.lock().await;
        let Some(link) = &state.link else { return Ok(None) };
        (link.service.clone(), link.secret.clone(), link.keys_read.is_none_or(|t| t.elapsed() > crate::access::JWKS_EVERY))
    };
    let result = app.http.post(format!("{service}/v1/host/ticket")).bearer_auth(&token).json(&desktop_mark(app)).send().await;
    let response = match result {
        Ok(r) => r,
        Err(e) => {
            app.link.lock().await.error = Some(format!("The account service cannot be reached: {e}"));
            return Err(e.into());
        }
    };
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        // Only the service's own refusal unlinks: something in front of it may answer 401 while it is down.
        if response.json::<Refusal>().await.is_ok_and(|r| r.error == "unauthorized") {
            tracing::warn!("openrustbot.com no longer knows this server; unlinking");
            forget_link(app).await?;
            app.link.lock().await.error = Some("openrustbot.com no longer knows this server; link it again with a new install code.".into());
            return Ok(None);
        }
        app.link.lock().await.error = Some("The account service answered 401 in a way it does not; is something in front of it?".into());
        anyhow::bail!("unexpected 401 from the account service");
    }
    let host: HostTicket = match response.error_for_status() {
        Ok(r) => r.json().await?,
        Err(e) => {
            app.link.lock().await.error = Some(format!("The account service answered: {e}"));
            return Err(e.into());
        }
    };
    sync_epoch(app, host.epoch).await?;
    {
        let mut state = app.link.lock().await;
        state.checked_at = Some(now_ms());
        state.error = None;
    }
    if keys_old {
        crate::access::read_keys(app, crate::access::JWKS_RETRY).await;
    }
    Ok(Some(host.ticket))
}

/// What the server says of itself with each host ticket. The desktop app's own server says it is one, every time, so
/// the account marks it even when it was linked before the account kept the mark: the account's page then tells its
/// owner that the app links it again, instead of offering to delete it.
fn desktop_mark(app: &App) -> serde_json::Value {
    if app.config.local { serde_json::json!({ "desktop": true }) } else { serde_json::json!({}) }
}

/// Takes a higher access counter: the sessions made from tickets signed before it end. Whether it rose.
async fn sync_epoch(app: &App, epoch: u64) -> anyhow::Result<bool> {
    let epoch = epoch as i64;
    let ended = {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await?;
        let rose = sqlx::query("UPDATE account_link SET epoch = ? WHERE epoch < ?").bind(epoch).bind(epoch).execute(&mut *tx).await?.rows_affected();
        if rose == 0 {
            return Ok(false);
        }
        let ended = sqlx::query("UPDATE device_sessions SET ended_at = ? WHERE ended_at IS NULL AND epoch IS NOT NULL AND epoch < ?")
            .bind(now_ms())
            .bind(epoch)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        tx.commit().await?;
        ended
    };
    if ended > 0 {
        access_changed(app);
    }
    Ok(true)
}

/// Trades an openrustbot.com ticket for a session. The ticket must be for the key this server holds now and from the
/// access counter it knows or a later one; the person is the one the account names, made on first sight. The session
/// lasts as long as a connection may go without a fresh ticket.
pub async fn exchange(app: &App, claims: TicketClaims, given: &TicketDevice) -> Result<DeviceToken, Failure> {
    let person = admit(app, &claims).await?;
    let session = new_session(app, &person, &given.device, Some(&claims.sid), Some(now_ms() + TICKET_REFRESH_S * 1000), Some(claims.epoch as i64)).await?;
    access_changed(app);
    Ok(session)
}

/// Extends the session a connection through the relay holds, with a fresh ticket for the same person, so the
/// connection keeps its token. False when the session is gone or someone else's: then a new one is made.
pub(crate) async fn renew(app: &App, claims: &TicketClaims, token: &str) -> Result<bool, Failure> {
    let person = admit(app, claims).await?;
    let Some(caller) = crate::access::by_token(app, token).await? else { return Ok(false) };
    let Some(session) = caller.session.filter(|_| caller.person.id == person) else { return Ok(false) };
    let mut w = app.hub.writer().await;
    let done = sqlx::query("UPDATE device_sessions SET expires_at = ?, epoch = ? WHERE id = ? AND ended_at IS NULL")
        .bind(now_ms() + TICKET_REFRESH_S * 1000)
        .bind(claims.epoch as i64)
        .bind(&session)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?
        .rows_affected();
    Ok(done == 1)
}

/// The person a ticket lets in, after the checks every openrustbot.com ticket passes.
async fn admit(app: &App, claims: &TicketClaims) -> Result<String, Failure> {
    let own = {
        let state = app.link.lock().await;
        state.link.as_ref().and_then(|l| l.host_key.as_ref()).map(public_key)
    };
    if own.is_none() || claims.hkey != own {
        return Err(unauthorized(Key::TicketOtherKey));
    }
    if claims.cnf.is_none() {
        return Err(unauthorized(Key::TicketNoDeviceKey));
    }
    let known: i64 = sqlx::query_scalar("SELECT epoch FROM account_link").fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?.unwrap_or(0);
    if (claims.epoch as i64) < known {
        return Err(unauthorized(Key::TicketRevoked));
    }
    sync_epoch(app, claims.epoch).await?;
    person_for(app, claims).await
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        _ => "member",
    }
}

/// The person a ticket is for: whoever has the account already; the owner for the account the server was claimed by;
/// the person the invite named, when they have no account yet; or someone new. Their role is the one the ticket gives.
/// Ownership changes only by linking the server again, never by a role in a ticket: an owner account that is no longer
/// the owner there, or another account that became it, is refused, so a transfer on the account cannot hand the owner's
/// bots and chats to someone else here.
async fn person_for(app: &App, claims: &TicketClaims) -> Result<String, Failure> {
    let _one = crate::guests::COMING.lock().await;
    let coming = crate::guests::coming(app, claims).await?;
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
    let owner = &app.owner.id;
    let known: Option<(String, String)> =
        sqlx::query_as("SELECT id, role FROM people WHERE account = ?").bind(&claims.sub).fetch_optional(&mut *tx).await.map_err(anyhow::Error::from)?;
    let is_owner = known.as_ref().is_some_and(|(_, r)| r == "owner");
    if is_owner != (claims.role == Role::Owner) && (known.is_some() || claims.role == Role::Owner) {
        let free: bool = sqlx::query_scalar("SELECT account IS NULL FROM people WHERE id = ?").bind(owner).fetch_one(&mut *tx).await.map_err(anyhow::Error::from)?;
        // Only the first visit of the claiming account when the owner has none yet, which the claim normally sets.
        if known.is_some() || !free {
            return Err(forbidden(Key::OwnershipByRelink));
        }
    }
    // Whether the list of people reads differently for those who have it open.
    let mut moved = false;
    // The guest the invite was made for, when who comes is known here already.
    let mut settles: Option<String> = None;
    let person = if claims.role == Role::Owner {
        sqlx::query("UPDATE people SET account = ?, member = ?, removed_at = NULL WHERE id = ?")
            .bind(&claims.sub)
            .bind(&claims.mid)
            .bind(owner)
            .execute(&mut *tx)
            .await
            .map_err(anyhow::Error::from)?;
        owner.clone()
    } else {
        let role = role_text(claims.role);
        if let Some((id, _)) = known {
            moved = sqlx::query_scalar("SELECT role != ? OR removed_at IS NOT NULL FROM people WHERE id = ?")
                .bind(role)
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?;
            moved |= coming.back;
            // A new membership says anew whether they are here for a bot or for the server.
            sqlx::query("UPDATE people SET guest = CASE WHEN ? THEN ? ELSE guest END, email = CASE WHEN ? THEN ? ELSE email END WHERE id = ?")
                .bind(coming.back)
                .bind(coming.for_bot)
                .bind(coming.waiting.is_some() || coming.back && coming.email.is_some())
                .bind(&coming.email)
                .bind(&id)
                .execute(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?;
            settles = coming.waiting.clone();
            sqlx::query("UPDATE people SET role = ?, member = ?, removed_at = NULL WHERE id = ?")
                .bind(role)
                .bind(&claims.mid)
                .bind(&id)
                .execute(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?;
            id
        } else {
            moved = true;
            // The person an invite named, unless they were taken off since: an invite made before cannot bring them back.
            let mut bound = None;
            if let Some(p) = claims.person.as_deref() {
                let done = sqlx::query(
                    // A guest was named after their address; they come with their own name.
                    "UPDATE people SET name = CASE WHEN guest = 1 THEN COALESCE(?, name) ELSE name END, account = ?, member = ?, role = ?
                     WHERE id = ? AND account IS NULL AND role != 'owner' AND removed_at IS NULL",
                )
                .bind(claims.name.as_deref().map(str::trim).filter(|n| !n.is_empty()))
                .bind(&claims.sub)
                .bind(&claims.mid)
                .bind(role)
                .bind(p)
                .execute(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?
                .rows_affected();
                if done == 1 {
                    bound = Some(p.to_owned());
                }
            }
            match bound {
                Some(id) => id,
                None => {
                    let id = new_id();
                    let name = claims.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Someone".to_owned());
                    sqlx::query("INSERT INTO people (id, name, created_at, role, account, member, guest, email) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                        .bind(&id)
                        .bind(name)
                        .bind(now_ms())
                        .bind(role)
                        .bind(&claims.sub)
                        .bind(&claims.mid)
                        // An invite to a bot that was taken back since lets nobody in as a member.
                        .bind(coming.for_bot)
                        .bind(&coming.email)
                        .execute(&mut *tx)
                        .await
                        .map_err(anyhow::Error::from)?;
                    id
                }
            }
        }
    };
    tx.commit().await.map_err(anyhow::Error::from)?;
    drop(w);
    if coming.back || coming.for_bot {
        app.hub.reload_managers().await?;
    }
    if let Some(invited) = settles {
        crate::guests::settle(app, &invited, &person).await?;
        moved = true;
    }
    if moved {
        app.hub.publish(ServerMsg::PeopleChanged);
    }
    Ok(person)
}

/// The service and machine token of an openrustbot.com link, for the owner or an admin.
async fn host_call(app: &App, caller: &Caller) -> Result<(String, String), Failure> {
    if !matches!(caller.role, Role::Owner | Role::Admin) {
        return Err(forbidden(Key::ManagersOnlyPeople));
    }
    let state = app.link.lock().await;
    match &state.link {
        Some(l) if l.kind == Kind::Openrustbot => Ok((l.service.clone(), l.secret.clone())),
        _ => Err(bad(Key::NotLinkedOpenrustbot)),
    }
}

/// What the account service said when it refused a call made for the server's people.
async fn refused(response: reqwest::Response) -> Failure {
    let status = response.status();
    let code = response.json::<Refusal>().await.map(|r| r.error).unwrap_or_default();
    let key = match code.as_str() {
        "already_member" => Key::InviteAlreadyMember,
        "mail_unavailable" | "mail_failed" => Key::InviteMailFailed,
        "not_found" => Key::InviteGone,
        _ if status == StatusCode::TOO_MANY_REQUESTS => Key::AccountServiceBusy,
        _ => return bad(Text::with(Key::AccountServiceSaid, [("why", if code.is_empty() { status.to_string() } else { code })])),
    };
    bad(key)
}

fn unreachable(e: reqwest::Error) -> Failure {
    bad(Text::with(Key::AccountServiceUnreachable, [("why", e.to_string())]))
}

/// The invites the account keeps for the server.
pub async fn invites(app: &App, caller: &Caller) -> Result<HostInvites, Failure> {
    let (service, token) = host_call(app, caller).await?;
    let response = app.http.get(format!("{service}/v1/host/invites")).bearer_auth(&token).send().await.map_err(unreachable)?;
    if !response.status().is_success() {
        return Err(refused(response).await);
    }
    response.json().await.map_err(|e| bad(Text::with(Key::AccountServiceAnswer, [("why", e.to_string())])))
}

/// Invites someone by address: someone new, or someone already here, who then comes in with their account as the same
/// person and keeps their role here. Only the owner brings in an admin.
pub async fn invite(app: &App, caller: &Caller, given: &NewInvite, lang: Option<&str>) -> Result<HostInviteMade, Failure> {
    let (service, token) = host_call(app, caller).await?;
    let mut role = given.role;
    if let Some(p) = &given.person {
        let row = sqlx::query("SELECT role, account FROM people WHERE id = ? AND removed_at IS NULL")
            .bind(p)
            .fetch_optional(&app.hub.read)
            .await
            .map_err(anyhow::Error::from)?
            .ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchPerson.into()))?;
        let (here, account): (String, Option<String>) = (row.get(0), row.get(1));
        if here == "owner" {
            return Err(bad(Key::OwnerNotInvited));
        }
        // An invite would be accepted and then lead to someone new, leaving this person outside.
        if account.is_some() {
            return Err(bad(Key::PersonAlreadyLinked));
        }
        role = Role::parse(&here);
    }
    if !matches!(role, Role::Admin | Role::Member) {
        return Err(bad(Key::InviteRole));
    }
    if role == Role::Admin && caller.role != Role::Owner {
        return Err(forbidden(Key::OwnerManagesAdmins));
    }
    let mut body = serde_json::json!({ "email": given.email.trim(), "role": role_text(role) });
    if let Some(fields) = body.as_object_mut() {
        if let Some(p) = &given.person {
            fields.insert("person".into(), p.clone().into());
        }
        if let Some(l) = lang.filter(|l| matches!(*l, "en" | "tr")) {
            fields.insert("lang".into(), l.into());
        }
    }
    let response = app.http.post(format!("{service}/v1/host/invites")).bearer_auth(&token).json(&body).send().await.map_err(unreachable)?;
    if !response.status().is_success() {
        return Err(refused(response).await);
    }
    response.json().await.map_err(|e| bad(Text::with(Key::AccountServiceAnswer, [("why", e.to_string())])))
}

pub async fn revoke_invite(app: &App, caller: &Caller, id: &str) -> Result<(), Failure> {
    let (service, token) = host_call(app, caller).await?;
    // The id goes into the account service's address, called with the owner's token: one with `/` or `..`
    // (`..%2Fmembers%2F…`) would reach another of its addresses, such as taking a member off.
    if !invite_id(id) {
        return Err(bad(Key::InviteGone));
    }
    let response = app.http.delete(format!("{service}/v1/host/invites/{id}")).bearer_auth(&token).send().await.map_err(unreachable)?;
    if !response.status().is_success() {
        return Err(refused(response).await);
    }
    Ok(())
}

/// Takes back the invites the account keeps for `person` on this server.
async fn revoke_invites_of(app: &App, caller: &Caller, person: &str) -> Result<(), Failure> {
    let kept = invites(app, caller).await?;
    for invite in kept.invites.iter().filter(|i| i.person.as_deref() == Some(person)) {
        revoke_invite(app, caller, &invite.id).await?;
    }
    Ok(())
}

/// Whether `id` can be an invite's id: letters, digits, `-` and `_` only, so it stays one part of an address.
fn invite_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// An account's id as one part of the account service's address, called with the owner's token: escaped, so a `/`
/// in it reaches no other address, and never `.` or `..`, which an address takes as a step up.
fn segment(account: &str) -> Result<String, Failure> {
    if account.is_empty() || account == "." || account == ".." {
        return Err(bad(Key::PersonHasNoAccount));
    }
    const KEPT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');
    Ok(percent_encoding::utf8_percent_encode(account, KEPT).to_string())
}

/// The account of someone the owner or an admin may change: not the owner, and not an admin unless the owner asks.
async fn changeable(app: &App, caller: &Caller, person: &str) -> Result<String, Failure> {
    managed(app, caller, person).await?.ok_or_else(|| bad(Key::PersonHasNoAccount))
}

/// The account of someone the caller may change, or none for someone with no account, such as a person brought from
/// a backup of the earlier app.
async fn managed(app: &App, caller: &Caller, person: &str) -> Result<Option<String>, Failure> {
    if !matches!(caller.role, Role::Owner | Role::Admin) {
        return Err(forbidden(Key::ManagersOnlyPeople));
    }
    let row = sqlx::query("SELECT role, account FROM people WHERE id = ? AND removed_at IS NULL")
        .bind(person)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchPerson.into()))?;
    let (role, account): (String, Option<String>) = (row.get(0), row.get(1));
    if role == "owner" {
        return Err(forbidden(Key::OwnerStaysOwner));
    }
    if role == "admin" && caller.role != Role::Owner {
        return Err(forbidden(Key::OwnerManagesAdmins));
    }
    Ok(account)
}

/// Changes someone's role on the account first, as their next ticket brings it, then here.
pub async fn set_role(app: &App, caller: &Caller, person: &str, given: &EditMember) -> Result<(), Failure> {
    let (service, token) = host_call(app, caller).await?;
    if !matches!(given.role, Role::Admin | Role::Member) {
        return Err(bad(Key::InviteRole));
    }
    if given.role == Role::Admin && caller.role != Role::Owner {
        return Err(forbidden(Key::OwnerManagesAdmins));
    }
    let account = changeable(app, caller, person).await?;
    let response = app
        .http
        .patch(format!("{service}/v1/host/members/{}", segment(&account)?))
        .bearer_auth(&token)
        .json(&serde_json::json!({ "role": role_text(given.role) }))
        .send()
        .await
        .map_err(unreachable)?;
    if !response.status().is_success() {
        return Err(refused(response).await);
    }
    {
        let mut w = app.hub.writer().await;
        // Whoever is given a role on the server is no longer there for one bot.
        sqlx::query("UPDATE people SET role = ?, guest = 0 WHERE id = ?").bind(role_text(given.role)).bind(person).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    }
    app.hub.reload_managers().await?;
    app.hub.publish(ServerMsg::PeopleChanged);
    // The account raised its counter when the role is another one there: the person's sessions end now rather than at the
    // next read. A guest made a member was one there already, so their app goes by `PeopleChanged` instead.
    app.access_wake.notify_one();
    Ok(())
}

/// Takes someone off the server on the account, then signs them out here; what is theirs stays. Someone with no
/// account is only on this server, so the account is not asked.
pub async fn remove(app: &App, caller: &Caller, person: &str) -> Result<(), Failure> {
    let account = managed(app, caller, person).await?;
    // An invite made for them before is taken back too, so it cannot bring them in again.
    if host_call(app, caller).await.is_ok() {
        revoke_invites_of(app, caller, person).await?;
    }
    if let Some(account) = account {
        let (service, token) = host_call(app, caller).await?;
        let response = app.http.delete(format!("{service}/v1/host/members/{}", segment(&account)?)).bearer_auth(&token).send().await.map_err(unreachable)?;
        if !response.status().is_success() && response.status() != StatusCode::NOT_FOUND {
            return Err(refused(response).await);
        }
    }
    {
        let now = now_ms();
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
        sqlx::query("UPDATE people SET removed_at = ? WHERE id = ?").bind(now).bind(person).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        sqlx::query("UPDATE device_sessions SET ended_at = ? WHERE person = ? AND ended_at IS NULL")
            .bind(now)
            .bind(person)
            .execute(&mut *tx)
            .await
            .map_err(anyhow::Error::from)?;
        tx.commit().await.map_err(anyhow::Error::from)?;
    }
    access_changed(app);
    app.hub.publish(ServerMsg::PeopleChanged);
    app.access_wake.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn an_invite_id_stays_one_part_of_an_address() {
        assert!(invite_id("0192f3a1-7c1e-7b2a-9d4e-1f2a3b4c5d6e"));
        assert!(invite_id("abc_DEF-123"));
        for id in ["", "../members/acc", "a/b", "a%2Fb", "a?b", "a#b", ".."] {
            assert!(!invite_id(id), "{id}");
        }
    }

    use super::*;

    #[test]
    fn an_account_id_stays_one_part_of_an_address() {
        assert_eq!(segment("acc-123_x.y").ok().as_deref(), Some("acc-123_x.y"));
        assert_eq!(segment("../invites/x").ok().as_deref(), Some("..%2Finvites%2Fx"));
        assert!(segment("..").is_err() && segment(".").is_err() && segment("").is_err());
    }

    #[test]
    fn install_codes_are_told_from_link_tokens() {
        assert!(is_install_code("ABCDE-FGHJK-MNPQR-STUVW"));
        assert!(is_install_code(" abcdefghjkmnpqrstuvw "));
        assert!(!is_install_code("ABCDE-FGHJK-MNPQR"));
        assert!(!is_install_code("ABCDEF-GHJK-MNPQR-STUVW"));
        assert!(!is_install_code(&B64.encode([7u8; 32])), "a link token of the server's own account service");
    }

    #[test]
    fn the_claim_signs_the_code_as_the_account_reads_it() {
        assert_eq!(claim_message("host-12345", "abcde-fghjk mnpqr-stuvw"), "leafbot-claim:host-12345:ABCDEFGHJKMNPQRSTUVW");
    }
}
