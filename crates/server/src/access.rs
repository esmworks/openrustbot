//! Who reaches the server: the owner with the access key, a device paired with a QR code, and the people of the
//! linked account, who come with a ticket the account service signed. Also the link itself, and the member list the
//! server reads from its own account service, since in this version nothing tells it of a change. A link to the
//! openrustbot.com account works its own way (`hosted`).

use crate::api::Failure;
use i18n::{Key, Text};
use crate::access_keys::Via;
use crate::{App, new_id, now_ms};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use protocol::account::{DEVICE_LEASE_S, HostAccess, HostReport, JWKS_PATH, LinkServer, Linked, PAIR_TTL_S, PairCode, Role};
use protocol::{DeviceToken, ErrorCode, LinkAccount, LinkStatus, PairDevice, Person, PersonInfo, ServerMsg, ServerSession, TicketDevice};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A session's last use is written at most this often.
const SEEN_EVERY_MS: i64 = 5 * 60_000;
/// Keys for an unknown `kid` are fetched again at most this often, so bad tickets cannot make the server hammer
/// the account service.
pub(crate) const JWKS_RETRY: Duration = Duration::from_secs(60);
/// The keys are read again this often anyway, so a replaced key is known before it is needed.
pub(crate) const JWKS_EVERY: Duration = Duration::from_secs(3600);
pub(crate) const SEAL_BOUND: &[u8] = b"account-link";

/// Who a request comes from.
#[derive(Clone, Debug)]
pub struct Caller {
    pub person: Person,
    pub role: Role,
    /// The device session; none for the access key.
    pub session: Option<String>,
    /// What they showed to get in.
    pub via: Via,
    /// When the session's lease ends, for a session made from a ticket.
    pub expires_at: Option<i64>,
}

/// Which account service a link is to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The server's own account service (`apps/account`), which lists the members.
    Own,
    /// The openrustbot.com account, which tells of access changes only by its counter (`hosted`).
    Openrustbot,
}

/// The link while the server has one.
pub struct Link {
    pub kind: Kind,
    pub service: String,
    pub issuer: String,
    pub server: String,
    /// The bearer token for the service's host routes.
    pub(crate) secret: String,
    /// The Ed25519 key the server registered; openrustbot.com links only.
    pub(crate) host_key: Option<ed25519_dalek::SigningKey>,
    pub(crate) verifier: Arc<ticket::Verifier>,
    pub(crate) keys_read: Option<Instant>,
    pub(crate) reported: Option<String>,
}

/// What the server knows of its link; kept in [`App`].
#[derive(Default)]
pub struct LinkState {
    pub link: Option<Link>,
    pub checked_at: Option<i64>,
    pub error: Option<String>,
}

fn denied(status: axum::http::StatusCode, code: ErrorCode, message: impl Into<Text>) -> Failure {
    Failure(status, code, message.into())
}

fn bad(message: impl Into<Text>) -> Failure {
    denied(axum::http::StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message)
}

fn unauthorized(message: impl Into<Text>) -> Failure {
    denied(axum::http::StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, message)
}

fn forbidden(message: impl Into<Text>) -> Failure {
    denied(axum::http::StatusCode::FORBIDDEN, ErrorCode::Forbidden, message)
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn new_secret() -> String {
    B64.encode(rand::random::<[u8; 32]>())
}

fn role_of(text: &str) -> Role {
    Role::parse(text)
}

/// The owner, for the access key or the key of programs on this machine. Read each time, so a changed name shows at once.
pub async fn owner(app: &App, via: Via) -> anyhow::Result<Caller> {
    let person = app.hub.person(&app.owner.id).await?.unwrap_or_else(|| app.owner.clone());
    app.hub.note_role(&person.id, Role::Owner);
    Ok(Caller { person, role: Role::Owner, session: None, via, expires_at: None })
}

/// The person a device token `<session>.<secret>` belongs to, while the session is open and the person is still on
/// the server.
pub async fn by_token(app: &App, token: &str) -> anyhow::Result<Option<Caller>> {
    let Some((id, secret)) = token.split_once('.') else { return Ok(None) };
    let now = now_ms();
    let row = sqlx::query(
        "SELECT d.secret_hash, d.last_seen_at, p.id, p.name, p.role, d.expires_at, p.guest FROM device_sessions d JOIN people p ON p.id = d.person
         WHERE d.id = ? AND d.ended_at IS NULL AND (d.expires_at IS NULL OR d.expires_at > ?) AND p.removed_at IS NULL",
    )
    .bind(id)
    .bind(now)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(row) = row else { return Ok(None) };
    if !crate::api::same(hash(secret).as_bytes(), row.get::<&str, _>(0).as_bytes()) {
        return Ok(None);
    }
    if now - row.get::<i64, _>(1) > SEEN_EVERY_MS {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE device_sessions SET last_seen_at = ? WHERE id = ?").bind(now).bind(id).execute(&mut *w).await?;
    }
    let role = role_of(row.get(4));
    app.hub.note_role(row.get(2), role);
    app.hub.note_guest(row.get(2), role == Role::Member && row.get(6));
    Ok(Some(Caller {
        person: Person { id: row.get(2), name: row.get(3) },
        role,
        session: Some(id.to_owned()),
        via: Via::Session,
        expires_at: row.get(5),
    }))
}

/// Whether a caller found earlier may still be served; open WebSockets ask when access changes.
pub async fn still_valid(app: &App, caller: &Caller) -> anyhow::Result<bool> {
    if let Via::AccessKey(changes) = caller.via {
        return Ok(app.keys.stands(changes) && !crate::second_factor::on(app, &caller.person.id).await?);
    }
    let Some(session) = &caller.session else { return Ok(true) };
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM device_sessions d JOIN people p ON p.id = d.person
         WHERE d.id = ? AND d.ended_at IS NULL AND (d.expires_at IS NULL OR d.expires_at > ?) AND p.removed_at IS NULL)",
    )
    .bind(session)
    .bind(now_ms())
    .fetch_one(&app.hub.read)
    .await?;
    Ok(open)
}

/// Tells open WebSockets to check whether they may stay.
pub(crate) fn access_changed(app: &App) {
    app.access_changed.send_modify(|n| *n += 1);
}

pub(crate) async fn new_session(app: &App, person: &str, device: &str, sid: Option<&str>, expires_at: Option<i64>, epoch: Option<i64>) -> Result<DeviceToken, Failure> {
    let device = device.trim();
    if device.is_empty() || device.chars().count() > 100 {
        return Err(bad(Key::DeviceName));
    }
    let (id, secret, now) = (new_id(), new_secret(), now_ms());
    {
        let mut w = app.hub.writer().await;
        sqlx::query(
            "INSERT INTO device_sessions (id, person, secret_hash, device, sid, created_at, expires_at, last_seen_at, epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(person)
        .bind(hash(&secret))
        .bind(device)
        .bind(sid)
        .bind(now)
        .bind(expires_at)
        .bind(now)
        .bind(epoch)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    }
    let me = app.hub.person(person).await?.ok_or_else(|| unauthorized(Key::NoSuchPerson))?;
    Ok(DeviceToken { token: format!("{id}.{secret}"), session: id, me, expires_at })
}

/// The person's device sessions.
pub async fn sessions(app: &App, caller: &Caller) -> anyhow::Result<Vec<ServerSession>> {
    let rows = sqlx::query(
        "SELECT id, device, created_at, last_seen_at, expires_at FROM device_sessions
         WHERE person = ? AND ended_at IS NULL AND (expires_at IS NULL OR expires_at > ?) ORDER BY created_at",
    )
    .bind(&caller.person.id)
    .bind(now_ms())
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .iter()
        .map(|r| ServerSession {
            id: r.get(0),
            device: r.get(1),
            created_at: r.get(2),
            last_seen_at: r.get(3),
            expires_at: r.get(4),
            current: caller.session.as_deref() == Some(r.get::<&str, _>(0)),
        })
        .collect())
}

/// Ends one of the person's device sessions.
pub async fn end_session(app: &App, caller: &Caller, id: &str) -> Result<(), Failure> {
    let done = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE device_sessions SET ended_at = ? WHERE id = ? AND person = ? AND ended_at IS NULL")
            .bind(now_ms())
            .bind(id)
            .bind(&caller.person.id)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?
            .rows_affected()
    };
    if done == 0 {
        return Err(denied(axum::http::StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSession));
    }
    access_changed(app);
    Ok(())
}

/// Everyone on the server who has not been removed.
pub async fn people(app: &App) -> anyhow::Result<Vec<PersonInfo>> {
    let rows = sqlx::query("SELECT id, name, role, account IS NOT NULL, guest = 1 AND role = 'member' FROM people WHERE removed_at IS NULL ORDER BY created_at").fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(|r| PersonInfo { id: r.get(0), name: r.get(1), role: role_of(r.get(2)), linked: Some(r.get(3)), guest: r.get(4) }).collect())
}

/// The address a phone is given: `--public-url`, else the first extra host name on the port the server listens on.
pub fn public_url(app: &App) -> Option<String> {
    if let Some(url) = &app.config.public_url {
        return Some(url.trim_end_matches('/').to_owned());
    }
    let host = app.config.extra_hosts.first()?;
    let port = app.port.get().copied().unwrap_or(app.config.listen.port());
    Some(format!("http://{host}:{port}"))
}

/// A code for the QR code: the device that reads it gets a session of the caller's own.
pub async fn pair_code(app: &App, caller: &Caller) -> Result<PairCode, Failure> {
    let Some(url) = public_url(app) else {
        return Err(bad(Key::NoPublicAddress));
    };
    let (code, now) = (new_secret(), now_ms());
    {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM pair_codes WHERE expires_at < ?").bind(now - 86_400_000).execute(&mut *w).await.map_err(anyhow::Error::from)?;
        // A session that came through the account is tied to it by its account session and access counter; the code,
        // and the device paired with it, keep those ties, so the account ends that device with the session.
        sqlx::query(
            "INSERT INTO pair_codes (hash, person, expires_at, sid, epoch)
             SELECT ?, ?, ?, d.sid, d.epoch FROM (SELECT 1) LEFT JOIN device_sessions d ON d.id = ?",
        )
            .bind(hash(&code))
            .bind(&caller.person.id)
            .bind(now + PAIR_TTL_S * 1000)
            .bind(&caller.session)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    let server = app.link.lock().await.link.as_ref().map(|l| l.server.clone());
    Ok(PairCode { url, server, code })
}

/// Trades a code from the QR code for a device session; a code works once, for two minutes.
pub async fn pair(app: &App, given: &PairDevice) -> Result<DeviceToken, Failure> {
    let now = now_ms();
    let paired: Option<(String, Option<String>, Option<i64>)> = {
        let mut w = app.hub.writer().await;
        sqlx::query_as(
            "UPDATE pair_codes SET used_at = ? WHERE hash = ? AND used_at IS NULL AND expires_at > ?
             AND person IN (SELECT id FROM people WHERE removed_at IS NULL) RETURNING person, sid, epoch",
        )
        .bind(now)
        .bind(hash(given.code.trim()))
        .bind(now)
        .fetch_optional(&mut *w)
        .await
        .map_err(anyhow::Error::from)?
    };
    let Some((person, sid, epoch)) = paired else {
        return Err(unauthorized(Key::PairCodeRefused));
    };
    let session = new_session(app, &person, &given.device, sid.as_deref(), None, epoch).await?;
    crate::second_factor::device_added(app, &session.me, &given.device, "device.paired").await;
    Ok(session)
}

/// Trades a ticket from the account service for a device session, which lasts until the lease ends.
pub async fn exchange(app: &App, given: &TicketDevice) -> Result<DeviceToken, Failure> {
    let claims = verify(app, &given.ticket).await?;
    if app.link.lock().await.link.as_ref().is_some_and(|l| l.kind == Kind::Openrustbot) {
        return crate::hosted::exchange(app, claims, given).await;
    }
    // A ticket written after the last list the server read: read it now, so a new member gets in at once.
    let epoch: Option<i64> = sqlx::query_scalar("SELECT epoch FROM account_link").fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if epoch.is_some_and(|e| (claims.epoch as i64) > e)
        && let Err(e) = poll(app).await
    {
        tracing::warn!("reading the member list for a new ticket failed: {e:#}");
    }
    // The membership the ticket names must be in the list the server has now: a member removed since the ticket
    // was signed does not get in.
    let person: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE account = ? AND member = ? AND removed_at IS NULL")
        .bind(&claims.sub)
        .bind(&claims.mid)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let Some(person) = person else {
        return Err(forbidden(Key::NotInvited));
    };
    new_session(app, &person, &given.device, Some(&claims.sid), Some(now_ms() + DEVICE_LEASE_S * 1000), None).await
}

pub(crate) async fn verify(app: &App, token: &str) -> Result<protocol::account::TicketClaims, Failure> {
    let verifier = {
        let state = app.link.lock().await;
        let Some(link) = &state.link else { return Err(bad(Key::NotLinked)) };
        link.verifier.clone()
    };
    let now = now_ms() / 1000;
    let claims = match verifier.verify(token, now) {
        Ok(c) => c,
        Err(ticket::Refused::UnknownKey) => {
            // Whether this request read the keys or waited for one that was reading them, they are as new as they
            // can be now.
            read_keys(app, JWKS_RETRY).await;
            verifier.verify(token, now).map_err(|e| unauthorized(Text::Raw(e.to_string())))?
        }
        Err(e) => return Err(unauthorized(Text::Raw(e.to_string()))),
    };
    spend(app, &claims, now).await?;
    Ok(claims)
}

/// Writes a ticket down as used until it expires. The verifier remembers the tickets it took only while the server
/// runs, so one shown again within its minute after a restart is refused here.
async fn spend(app: &App, claims: &protocol::account::TicketClaims, now: i64) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    sqlx::query("DELETE FROM used_tickets WHERE expires_at <= ?")
        .bind(now - protocol::account::TICKET_SKEW_S)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    let wrote = sqlx::query("INSERT INTO used_tickets (jti, expires_at) VALUES (?, ?) ON CONFLICT DO NOTHING")
        .bind(&claims.jti)
        .bind(claims.exp)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    if wrote.rows_affected() == 0 {
        return Err(unauthorized(Text::Raw(ticket::Refused::Reused.to_string())));
    }
    Ok(())
}

/// One read of the service's keys at a time: a request that meets a new key while another reads them waits for that
/// read, instead of being turned away because the keys were "just read".
static READING_KEYS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Reads the service's keys again unless they were read within `not_within`; whether it did.
pub(crate) async fn read_keys(app: &App, not_within: Duration) -> bool {
    let _one_at_a_time = READING_KEYS.lock().await;
    let (service, verifier) = {
        let mut state = app.link.lock().await;
        let Some(link) = state.link.as_mut() else { return false };
        if link.keys_read.is_some_and(|t| t.elapsed() < not_within) {
            return false;
        }
        link.keys_read = Some(Instant::now());
        (link.service.clone(), link.verifier.clone())
    };
    match fetch_keys(app, &service).await {
        Ok((jwks, text)) => {
            verifier.set_keys(&jwks);
            let mut w = app.hub.writer().await;
            let _ = sqlx::query("UPDATE account_link SET jwks = ?").bind(text).execute(&mut *w).await;
            true
        }
        Err(e) => {
            tracing::warn!("reading the account service's keys failed: {e:#}");
            false
        }
    }
}

pub(crate) async fn fetch_keys(app: &App, service: &str) -> anyhow::Result<(ticket::Jwks, String)> {
    let text = app.http.get(format!("{service}{JWKS_PATH}")).send().await?.error_for_status()?.text().await?;
    Ok((serde_json::from_str(&text)?, text))
}

/// Reads the link from the database when the server starts. A link it cannot read (the secret key changed or went
/// missing) does not stop the server: it starts unlinked and says why, and linking it again replaces that link.
pub async fn load(app: &App) -> anyhow::Result<()> {
    let row = sqlx::query("SELECT service, issuer, server, secret, jwks, kind, host_key FROM account_link").fetch_optional(&app.hub.read).await?;
    let Some(row) = row else { return Ok(()) };
    match read_link(app, &row) {
        Ok(link) => app.link.lock().await.link = Some(link),
        Err(e) => {
            tracing::error!("the account link cannot be read, so the server starts unlinked: {e:#}");
            app.link.lock().await.error = Some(format!("The account link cannot be read ({e:#}); link the server again."));
        }
    }
    Ok(())
}

fn read_link(app: &App, row: &sqlx::sqlite::SqliteRow) -> anyhow::Result<Link> {
    let secret = app.secrets.open(row.get::<&[u8], _>(3), SEAL_BOUND).ok_or_else(|| anyhow::anyhow!("the account link's secret cannot be read"))?;
    let jwks: ticket::Jwks = serde_json::from_str(row.get(4))?;
    let (issuer, server): (String, String) = (row.get(1), row.get(2));
    let kind = if row.get::<&str, _>(5) == "openrustbot" { Kind::Openrustbot } else { Kind::Own };
    let host_key = match row.get::<Option<&[u8]>, _>(6) {
        Some(sealed) => {
            let text = app.secrets.open(sealed, SEAL_BOUND).ok_or_else(|| anyhow::anyhow!("the server's openrustbot.com key cannot be read"))?;
            let bytes: [u8; 32] = B64.decode(text)?.try_into().map_err(|_| anyhow::anyhow!("the server's openrustbot.com key is not 32 bytes"))?;
            Some(ed25519_dalek::SigningKey::from_bytes(&bytes))
        }
        None => None,
    };
    let verifier = Arc::new(ticket::Verifier::new(&issuer, &server, &jwks));
    Ok(Link { kind, service: row.get(0), issuer, server, secret, host_key, verifier, keys_read: None, reported: None })
}

pub async fn status(app: &App) -> LinkStatus {
    let state = app.link.lock().await;
    LinkStatus {
        linked: state.link.is_some(),
        service: state.link.as_ref().map(|l| l.service.clone()),
        server: state.link.as_ref().map(|l| l.server.clone()),
        url: public_url(app),
        checked_at: state.checked_at,
        error: state.error.clone(),
    }
}

/// Links the server with the token its owner got from the account service, then reads the member list.
pub async fn link(app: &App, caller: &Caller, given: &LinkAccount) -> Result<LinkStatus, Failure> {
    if caller.role != Role::Owner {
        return Err(forbidden(Key::OwnerOnlyLink));
    }
    let code = crate::hosted::is_install_code(&given.token);
    let given_service = given.service.trim().trim_end_matches('/');
    // An install code is from openrustbot.com unless another of its account services is named.
    let service = if given_service.is_empty() && code { crate::hosted::DEFAULT_SERVICE.to_owned() } else { given_service.to_owned() };
    if !(service.starts_with("https://") || service.starts_with("http://")) {
        return Err(bad(Key::AccountServiceAddress));
    }
    if app.link.lock().await.link.is_some() {
        return Err(bad(Key::LinkedAlready));
    }
    // A link the server could not read when it started is in the way of the new one; linking again replaces it, as
    // unlinking would.
    let unreadable: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM account_link)").fetch_one(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if unreadable {
        forget_link(app).await?;
    }
    if code {
        return crate::hosted::link(app, &service, &given.token).await;
    }
    let request = LinkServer { token: given.token.trim().to_owned(), url: public_url(app), owner_person: app.owner.id.clone() };
    let response = app.http.post(format!("{service}/v1/host/link")).json(&request).send().await.map_err(|e| bad(Text::with(Key::AccountServiceUnreachable, [("why", e.to_string())])))?;
    if !response.status().is_success() {
        let why = response.json::<protocol::ApiError>().await.map(|e| Text::Raw(e.message)).unwrap_or(Key::AccountServiceRefused.into());
        return Err(bad(why));
    }
    let linked: Linked = response.json().await.map_err(|e| bad(Text::with(Key::AccountServiceAnswer, [("why", e.to_string())])))?;
    let (jwks, text) = fetch_keys(app, &service).await.map_err(|e| bad(Text::with(Key::AccountServiceKeys, [("why", e.to_string())])))?;
    {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO account_link (id, service, issuer, server, secret, jwks, linked_at) VALUES (1, ?, ?, ?, ?, ?, ?)")
            .bind(&service)
            .bind(&linked.issuer)
            .bind(&linked.server)
            .bind(app.secrets.seal(&linked.secret, SEAL_BOUND))
            .bind(&text)
            .bind(now_ms())
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    let verifier = Arc::new(ticket::Verifier::new(&linked.issuer, &linked.server, &jwks));
    *app.link.lock().await = LinkState {
        link: Some(Link {
            kind: Kind::Own,
            service,
            issuer: linked.issuer,
            server: linked.server,
            secret: linked.secret,
            host_key: None,
            verifier,
            keys_read: Some(Instant::now()),
            reported: public_url(app),
        }),
        checked_at: None,
        error: None,
    };
    if let Err(e) = poll(app).await {
        tracing::warn!("reading the member list after linking failed: {e:#}");
    }
    Ok(status(app).await)
}

/// Unlinks the server: everyone who came through the account is signed out, the owner keeps the access key and
/// the paired devices.
pub async fn unlink(app: &App, caller: &Caller) -> Result<(), Failure> {
    if caller.role != Role::Owner {
        return Err(forbidden(Key::OwnerOnlyUnlink));
    }
    forget_link(app).await?;
    Ok(())
}

pub(crate) async fn forget_link(app: &App) -> anyhow::Result<()> {
    let now = now_ms();
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await?;
        sqlx::query("DELETE FROM account_link").execute(&mut *tx).await?;
        sqlx::query("UPDATE people SET removed_at = ? WHERE account IS NOT NULL AND role != 'owner' AND removed_at IS NULL").bind(now).execute(&mut *tx).await?;
        sqlx::query(
            "UPDATE device_sessions SET ended_at = ? WHERE ended_at IS NULL
             AND (sid IS NOT NULL OR person IN (SELECT id FROM people WHERE removed_at IS NOT NULL))",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    app.link.lock().await.link = None;
    app.hub.reload_managers().await?;
    access_changed(app);
    app.hub.publish(ServerMsg::PeopleChanged);
    Ok(())
}

/// Reads the member list from the account service and applies it. A refusal means the service no longer knows
/// this server, so the link goes; when the service cannot be reached the last list stays in force.
pub async fn poll(app: &App) -> anyhow::Result<()> {
    let (service, secret, keys_old) = {
        let state = app.link.lock().await;
        let Some(link) = &state.link else { return Ok(()) };
        if link.kind == Kind::Openrustbot {
            drop(state);
            return crate::hosted::poll(app).await;
        }
        (link.service.clone(), link.secret.clone(), link.keys_read.is_none_or(|t| t.elapsed() > JWKS_EVERY))
    };
    // The secret is the whole key the service gave, `<server>.<secret>`.
    let bearer = secret;
    let result = app.http.get(format!("{service}/v1/host/access")).bearer_auth(&bearer).send().await;
    let response = match result {
        Ok(r) => r,
        Err(e) => {
            app.link.lock().await.error = Some(format!("The account service cannot be reached: {e}"));
            return Err(e.into());
        }
    };
    // Only the service's own refusal unlinks: a proxy in front of it may answer 401 or 404 while it is down, and
    // unlinking then would sign everyone out until the owner links the server again.
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let refusal = response.json::<protocol::ApiError>().await;
        if refusal.is_ok_and(|e| e.code == ErrorCode::Unauthorized) {
            tracing::warn!("the account service no longer knows this server; unlinking");
            forget_link(app).await?;
            app.link.lock().await.error = Some("The account service no longer knows this server; link it again.".into());
            return Ok(());
        }
        app.link.lock().await.error = Some("The account service answered 401 in a way it does not; is something in front of it?".into());
        anyhow::bail!("unexpected 401 from the account service");
    }
    let access: HostAccess = match response.error_for_status() {
        Ok(r) => r.json().await?,
        Err(e) => {
            app.link.lock().await.error = Some(format!("The account service answered: {e}"));
            return Err(e.into());
        }
    };
    match apply(app, &service, &access).await? {
        // The link went, or was made anew, while the list was read: it was a list of a link that is gone.
        None => return Ok(()),
        Some(true) => {
            app.hub.reload_managers().await?;
            access_changed(app);
            app.hub.publish(ServerMsg::PeopleChanged);
        }
        Some(false) => {}
    }
    {
        let mut state = app.link.lock().await;
        state.checked_at = Some(now_ms());
        state.error = None;
    }
    if keys_old {
        read_keys(app, JWKS_RETRY).await;
    }
    report_url(app, &service, &bearer).await;
    Ok(())
}

/// Tells the account service where phones reach the server, when that changed.
async fn report_url(app: &App, service: &str, bearer: &str) {
    let url = public_url(app);
    {
        let state = app.link.lock().await;
        if state.link.as_ref().is_none_or(|l| l.reported == url) {
            return;
        }
    }
    let sent = app.http.put(format!("{service}/v1/host")).bearer_auth(bearer).json(&HostReport { url: url.clone() }).send().await;
    if sent.is_ok_and(|r| r.status().is_success())
        && let Some(link) = app.link.lock().await.link.as_mut()
    {
        link.reported = url;
    }
}

/// Makes the people match the member list read from `service`; whether anyone's access changed, or none when the
/// server is no longer linked to `service`, and nothing was applied.
async fn apply(app: &App, service: &str, access: &HostAccess) -> anyhow::Result<Option<bool>> {
    let now = now_ms();
    let owner = &app.owner.id;
    let mut changed = 0u64;
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    // Asked in the same transaction as the changes, so an unlink cannot fall between the two.
    let linked: Option<String> = sqlx::query_scalar("SELECT service FROM account_link").fetch_optional(&mut *tx).await?;
    if linked.as_deref() != Some(service) {
        return Ok(None);
    }
    for m in &access.members {
        let role = match m.role {
            Role::Owner => "owner",
            Role::Admin => "admin",
            _ => "member",
        };
        if m.role == Role::Owner {
            // The account's owner is the server's owner, whichever person the list names.
            sqlx::query("UPDATE people SET account = NULL WHERE account = ? AND id != ?").bind(&m.account).bind(owner).execute(&mut *tx).await?;
            sqlx::query("UPDATE people SET account = ?, member = ?, email = ?, removed_at = NULL WHERE id = ?")
                .bind(&m.account)
                .bind(&m.id)
                .bind(&m.email)
                .bind(owner)
                .execute(&mut *tx)
                .await?;
            continue;
        }
        let known: Option<(String, String)> = sqlx::query_as("SELECT id, role FROM people WHERE account = ?").bind(&m.account).fetch_optional(&mut *tx).await?;
        if let Some((id, was)) = known {
            // The server's owner stays owner, whatever the list calls them; the rest of what it says is taken.
            let role = if was == "owner" { "owner" } else { role };
            let r = sqlx::query(
                "UPDATE people SET role = ?, member = ?, email = ?, removed_at = NULL
                 WHERE id = ? AND (role != ? OR member IS NOT ? OR email IS NOT ? OR removed_at IS NOT NULL)",
            )
            .bind(role)
            .bind(&m.id)
            .bind(&m.email)
            .bind(&id)
            .bind(role)
            .bind(&m.id)
            .bind(&m.email)
            .execute(&mut *tx)
            .await?;
            changed += r.rows_affected();
            if was == "owner" && m.role != Role::Owner {
                tracing::warn!(person = id, "the account service lists the server's owner as {role}; the owner stays owner");
            }
            continue;
        }
        // The person the owner named in the invite, only when that person has no account yet and is not the owner;
        // anyone else is a new person.
        let mut bound = 0;
        if let Some(p) = m.person.as_deref() {
            bound = sqlx::query(
                "UPDATE people SET account = ?, member = ?, email = ?, role = ?, removed_at = NULL
                 WHERE id = ? AND account IS NULL AND role != 'owner'",
            )
            .bind(&m.account)
            .bind(&m.id)
            .bind(&m.email)
            .bind(role)
            .bind(p)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        if bound == 0 {
            let name = m.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| m.email.split('@').next().unwrap_or("Someone").to_owned());
            sqlx::query("INSERT INTO people (id, name, created_at, role, account, member, email) VALUES (?, ?, ?, ?, ?, ?, ?)")
                .bind(new_id())
                .bind(name)
                .bind(now)
                .bind(role)
                .bind(&m.account)
                .bind(&m.id)
                .bind(&m.email)
                .execute(&mut *tx)
                .await?;
        }
        changed += 1;
    }
    let accounts = serde_json::to_string(&access.members.iter().map(|m| &m.account).collect::<Vec<_>>())?;
    changed += sqlx::query(
        "UPDATE people SET removed_at = ? WHERE account IS NOT NULL AND role != 'owner' AND removed_at IS NULL
         AND account NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(now)
    .bind(&accounts)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    changed += sqlx::query("UPDATE device_sessions SET ended_at = ? WHERE ended_at IS NULL AND person IN (SELECT id FROM people WHERE removed_at IS NOT NULL)")
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    changed += sqlx::query("UPDATE device_sessions SET ended_at = ? WHERE ended_at IS NULL AND sid IN (SELECT value FROM json_each(?))")
        .bind(now)
        .bind(serde_json::to_string(&access.ended_sessions)?)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    sqlx::query("UPDATE account_link SET epoch = ?").bind(access.epoch as i64).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(changed > 0))
}

/// Reads the member list every `access_poll`, and at once when woken.
pub fn spawn_poller(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        loop {
            tokio::select! {
                done = poll(&app) => {
                    if let Err(e) = done {
                        tracing::debug!("reading the member list failed: {e:#}");
                    }
                }
                _ = stopping.wait_for(|s| *s) => return,
            }
            tokio::select! {
                _ = tokio::time::sleep(app.config.access_poll) => {}
                _ = app.access_wake.notified() => {}
                _ = stopping.wait_for(|s| *s) => return,
            }
        }
    })
}
