//! The account service: people sign in with a code sent to their email, keep the servers they may use and in
//! which role, invite others, and get short tickets a server checks on its own (see the `ticket` crate).
//!
//! Codes and tokens are kept only as hashes, are single use and expire. A token is `<id>.<secret>`, so the row is
//! found by id and the secret compared by hash.

pub mod mail;
pub mod push;
pub mod signin_limits;

use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use protocol::account::*;
use protocol::{ApiError, ErrorCode};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// A sign-in code lives ten minutes and allows five tries.
pub const CODE_TTL_MS: i64 = 10 * 60_000;
pub const CODE_TRIES: i64 = 5;
/// Codes to one address: one per half minute, five an hour.
pub const CODE_GAP_MS: i64 = 30_000;
pub const CODES_PER_HOUR: i64 = 5;
/// A link token lives a day; an invite a week.
pub const LINK_TTL_MS: i64 = 24 * 3_600_000;
pub const INVITE_TTL_MS: i64 = 7 * 24 * 3_600_000;
/// How often a session's last use is written.
const SEEN_EVERY_MS: i64 = 5 * 60_000;
/// A session not used for this long ends: a lost or sold device does not stay signed in for ever.
pub const SESSION_IDLE_MS: i64 = 180 * 24 * 3_600_000;

/// Unix milliseconds now; tests give their own.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    // The service refuses to start on a clock before 1970; should one be set back that far while it runs, it reads as the
    // epoch, the earliest time a session could have been made at.
    Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64)
}

pub struct Config {
    pub data_dir: PathBuf,
    /// The service's public address; the `iss` of its tickets.
    pub issuer: String,
    pub mailer: Arc<dyn mail::Mailer>,
    pub clock: Clock,
    /// Apple's key for notices; without it the push relay answers that it cannot send.
    pub apns: Option<push::ApnsConfig>,
    /// The header in which the proxy in front of the service writes the caller's address (`signin_limits::place`).
    pub caller_header: axum::http::HeaderName,
}

pub struct App {
    db: SqlitePool,
    signer: ticket::Signer,
    mailer: Arc<dyn mail::Mailer>,
    now: Clock,
    relay: push::Relay,
    codes: signin_limits::Limits,
    caller_header: axum::http::HeaderName,
    pub issuer: String,
}

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn open(config: Config) -> anyhow::Result<Arc<App>> {
    std::fs::create_dir_all(&config.data_dir)?;
    let options = SqliteConnectOptions::new()
        .filename(config.data_dir.join("account.sqlite"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    // One connection: a small service, and writes never meet.
    let db = SqlitePoolOptions::new().max_connections(1).connect_with(options).await?;
    MIGRATOR.run(&db).await?;
    let signer = match sqlx::query_scalar::<_, String>("SELECT secret FROM signing_keys ORDER BY created_at DESC LIMIT 1").fetch_optional(&db).await? {
        Some(secret) => ticket::Signer::from_bytes(&B64.decode(secret)?).map_err(anyhow::Error::msg)?,
        None => {
            let signer = ticket::Signer::generate();
            sqlx::query("INSERT INTO signing_keys (kid, secret, created_at) VALUES (?, ?, ?)")
                .bind(signer.kid())
                .bind(B64.encode(signer.to_bytes()))
                .bind((config.clock)())
                .execute(&db)
                .await?;
            signer
        }
    };
    let relay = push::Relay::new(config.apns)?;
    Ok(Arc::new(App {
        db,
        signer,
        mailer: config.mailer,
        now: config.clock,
        relay,
        codes: signin_limits::Limits::default(),
        caller_header: config.caller_header,
        issuer: config.issuer.trim_end_matches('/').to_owned(),
    }))
}

pub fn router(app: Arc<App>) -> Router {
    let signed_in = Router::new()
        .route("/v1/me", get(me).patch(edit_me))
        .route("/v1/sessions", get(sessions))
        .route("/v1/sessions/{id}", delete(end_session))
        .route("/v1/signout", post(sign_out))
        .route("/v1/servers", get(servers).post(new_server))
        .route("/v1/servers/{server}", delete(delete_server))
        .route("/v1/servers/{server}/link", post(new_link))
        .route("/v1/servers/{server}/members", get(members))
        .route("/v1/servers/{server}/members/{member}", patch(edit_member).delete(remove_member))
        .route("/v1/servers/{server}/invites", get(server_invites).post(invite))
        .route("/v1/servers/{server}/tickets", post(new_ticket))
        .route("/v1/invites", get(my_invites))
        .route("/v1/invites/{invite}", delete(withdraw_invite))
        .route("/v1/invites/{invite}/accept", post(accept_invite))
        .route_layer(middleware::from_fn_with_state(app.clone(), signed_in));
    let host = Router::new()
        .route("/v1/host", put(host_report))
        .route("/v1/host/access", get(host_access))
        .route("/v1/host/push", get(push::status).post(push::push))
        .route("/v1/host/push/devices", put(push::register))
        .route("/v1/host/push/devices/{device}", delete(push::unregister))
        .route("/v1/host/push/activity", post(push::activity))
        .route_layer(middleware::from_fn_with_state(app.clone(), host_auth));
    Router::new()
        .route("/health", get(|| async { Json(serde_json::json!({ "ok": true })) }))
        .route(JWKS_PATH, get(jwks))
        .route("/v1/signin/start", post(start_sign_in))
        .route("/v1/signin/finish", post(finish_sign_in))
        .route("/v1/host/link", post(link))
        .merge(signed_in)
        .merge(host)
        .layer(middleware::map_response(https_only))
        .with_state(app)
}

/// Tells a browser to reach the service over HTTPS only from now on, so a sign-in code or a session token is never
/// sent in the clear to whoever answers a plain-HTTP request first.
async fn https_only(mut response: Response) -> Response {
    response.headers_mut().insert(axum::http::header::STRICT_TRANSPORT_SECURITY, axum::http::HeaderValue::from_static("max-age=31536000"));
    response
}

pub async fn serve(app: Arc<App>, listener: tokio::net::TcpListener, stop: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
    axum::serve(listener, router(app).into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(stop).await?;
    Ok(())
}

// --- errors ---

pub struct Failure(StatusCode, ErrorCode, String);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(ApiError { code: self.1, message: self.2 })).into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(e: E) -> Self {
        let e = e.into();
        tracing::error!("{e:#}");
        Failure(StatusCode::INTERNAL_SERVER_ERROR, ErrorCode::Internal, "Something went wrong on the account service.".into())
    }
}

fn bad(message: impl Into<String>) -> Failure {
    Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message.into())
}

fn forbidden(message: impl Into<String>) -> Failure {
    Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, message.into())
}

fn not_found(what: &str) -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, format!("No such {what}."))
}

fn unauthorized() -> Failure {
    Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, "Sign in again.".into())
}

type Body<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

fn body<T>(b: Body<T>) -> Result<T, Failure> {
    b.map(|Json(v)| v).map_err(|e| bad(e.body_text()))
}

// --- small helpers ---

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn secret() -> String {
    B64.encode(rand::random::<[u8; 32]>())
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether two hashes are the same, in a time that does not tell how much of them matched: a sign-in code has a
/// million values, whose hashes anyone can work out, so a matching prefix would narrow the guesses.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The token's id and secret, when it has the shape of one.
fn split_token(token: &str) -> Option<(&str, &str)> {
    token.split_once('.').filter(|(id, s)| !id.is_empty() && !s.is_empty())
}

fn bearer(req: &Request) -> Option<&str> {
    req.headers().get("authorization")?.to_str().ok()?.strip_prefix("Bearer ")
}

/// An address in lower case, or why it is not one.
fn email(text: &str) -> Result<String, Failure> {
    let e = text.trim().to_lowercase();
    let ok = e.len() <= 254
        && e.split_once('@').is_some_and(|(user, domain)| !user.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'))
        && !e.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok { Ok(e) } else { Err(bad("That is not an email address.")) }
}

fn text(value: &str, what: &str, max: usize) -> Result<String, Failure> {
    let v = value.trim();
    if v.is_empty() || v.chars().count() > max {
        return Err(bad(format!("{what} is 1 to {max} characters.")));
    }
    Ok(v.into())
}

impl App {
    fn now(&self) -> i64 {
        (self.now)()
    }

    async fn send(&self, to: &str, subject: &str, body: String) -> Result<(), Failure> {
        let mail = mail::Mail { to: to.into(), subject: subject.into(), text: body };
        self.mailer.send(&mail).await.map_err(|e| {
            tracing::error!("cannot send mail: {e:#}");
            Failure(StatusCode::BAD_GATEWAY, ErrorCode::Internal, "The email could not be sent; try again later.".into())
        })
    }
}

// --- signing in ---

async fn start_sign_in(State(app): State<Arc<App>>, extensions: axum::http::Extensions, headers: axum::http::HeaderMap, b: Body<StartSignIn>) -> Result<StatusCode, Failure> {
    let address = email(&body(b)?.email)?;
    let now = app.now();
    let row = sqlx::query("SELECT last_sent_at, window_start, sent_in_window FROM signin_codes WHERE email = ?")
        .bind(&address)
        .fetch_optional(&app.db)
        .await?;
    let (mut window_start, mut sent) = (now, 0);
    // What the write below expects to replace; no row read stands for a time no code is sent at.
    let mut read_last = -1;
    if let Some(r) = row {
        let (last, start, count): (i64, i64, i64) = (r.get(0), r.get(1), r.get(2));
        read_last = last;
        if now - last < CODE_GAP_MS {
            return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::BadRequest, "A code was just sent; wait half a minute.".into()));
        }
        if now - start < 3_600_000 {
            if count >= CODES_PER_HOUR {
                return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::BadRequest, "Too many codes for this address; try again in an hour.".into()));
            }
            (window_start, sent) = (start, count);
        }
    }
    let new = account_by_email(&app, &address).await?.is_none();
    let ask = app.codes.take(signin_limits::place(&extensions, &headers, &app.caller_header), new, now);
    if ask == signin_limits::Ask::Refuse {
        tracing::warn!("a sign-in code was refused: too many were asked for from one place");
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::BadRequest, "Too many sign-in codes were asked for; try again in an hour.".into()));
    }
    let code = format!("{:06}", rand::random_range(0..1_000_000u32));
    // Written only over the row as it was read. Requests sent at once all passed the checks above on the same row;
    // the first replaces it, and the others, which would each mail a code and start its tries again, are refused.
    let written = sqlx::query(
        "INSERT INTO signin_codes (email, code_hash, expires_at, attempts, last_sent_at, window_start, sent_in_window)
         VALUES (?, ?, ?, 0, ?, ?, ?)
         ON CONFLICT (email) DO UPDATE SET code_hash = excluded.code_hash, expires_at = excluded.expires_at, attempts = 0,
           last_sent_at = excluded.last_sent_at, window_start = excluded.window_start, sent_in_window = excluded.sent_in_window
         WHERE signin_codes.last_sent_at = ?",
    )
    .bind(&address)
    .bind(hash(&format!("{address}\n{code}")))
    .bind(now + CODE_TTL_MS)
    .bind(now)
    .bind(window_start)
    .bind(sent + 1)
    .bind(read_last)
    .execute(&app.db)
    .await?;
    if written.rows_affected() == 0 {
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::BadRequest, "A code was just sent; wait half a minute.".into()));
    }
    if ask == signin_limits::Ask::NoMail {
        tracing::warn!("a sign-in code for a new address was not mailed: too many new ones were asked for this hour");
        app.codes.as_long_as_a_mail().await;
        return Ok(StatusCode::NO_CONTENT);
    }
    let began = std::time::Instant::now();
    // The same mail whether or not the address has an account: the first sign-in makes one.
    app.send(&address, &format!("{code} is your OpenRustBot code"), format!("Your OpenRustBot sign-in code is {code}.\n\nIt works for ten minutes. If you did not ask for it, you can ignore this email.\n")).await?;
    app.codes.mailed(began.elapsed());
    Ok(StatusCode::NO_CONTENT)
}

async fn finish_sign_in(State(app): State<Arc<App>>, b: Body<FinishSignIn>) -> Result<Json<SignedIn>, Failure> {
    let finish = body(b)?;
    let address = email(&finish.email)?;
    let device = text(&finish.device, "A device's name", 80)?;
    let now = app.now();
    let wrong = || bad("The code is wrong or has expired; ask for a new one.");
    // A try is counted in the same statement that checks the count. Read first and counted after, requests sent at
    // once all read the count before any of them raised it, and each guessed the code for free.
    let code_hash: Option<String> = sqlx::query_scalar(
        "UPDATE signin_codes SET attempts = attempts + 1 WHERE email = ? AND expires_at > ? AND attempts < ? RETURNING code_hash",
    )
    .bind(&address)
    .bind(now)
    .bind(CODE_TRIES)
    .fetch_optional(&app.db)
    .await?;
    let Some(code_hash) = code_hash else { return Err(wrong()) };
    if !same(hash(&format!("{address}\n{}", finish.code.trim())).as_bytes(), code_hash.as_bytes()) {
        return Err(wrong());
    }
    // Used: the code cannot sign in twice, not even by two requests at once; the rate limit's counts stay.
    let used = sqlx::query("UPDATE signin_codes SET expires_at = 0 WHERE email = ? AND code_hash = ? AND expires_at > ?")
        .bind(&address)
        .bind(&code_hash)
        .bind(now)
        .execute(&app.db)
        .await?;
    if used.rows_affected() == 0 {
        return Err(wrong());
    }
    sqlx::query("INSERT INTO accounts (id, email, created_at) VALUES (?, ?, ?) ON CONFLICT (email) DO NOTHING")
        .bind(new_id())
        .bind(&address)
        .bind(now)
        .execute(&app.db)
        .await?;
    let account = account_by_email(&app, &address).await?.ok_or_else(|| anyhow::anyhow!("the account is gone"))?;
    let (session, secret) = (new_id(), secret());
    sqlx::query("INSERT INTO sessions (id, account, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&session)
        .bind(&account.id)
        .bind(hash(&secret))
        .bind(&device)
        .bind(now)
        .bind(now)
        .execute(&app.db)
        .await?;
    Ok(Json(SignedIn { token: format!("{session}.{secret}"), session, account }))
}

async fn account_by_email(app: &App, address: &str) -> anyhow::Result<Option<Account>> {
    let row = sqlx::query("SELECT id, email, name FROM accounts WHERE email = ?").bind(address).fetch_optional(&app.db).await?;
    Ok(row.map(|r| Account { id: r.get(0), email: r.get(1), name: r.get(2) }))
}

/// Who a signed-in request is from.
#[derive(Clone)]
struct Me {
    account: Account,
    session: String,
}

async fn signed_in(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Result<Response, Failure> {
    let (id, secret) = bearer(&req).and_then(split_token).ok_or_else(unauthorized)?;
    let row = sqlx::query(
        "SELECT s.secret_hash, s.last_seen_at, a.id, a.email, a.name FROM sessions s JOIN accounts a ON a.id = s.account
         WHERE s.id = ? AND s.revoked_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(unauthorized)?;
    if row.get::<String, _>(0) != hash(secret) {
        return Err(unauthorized());
    }
    let now = app.now();
    if now - row.get::<i64, _>(1) > SESSION_IDLE_MS {
        // Ended as a sign-out is, so the servers it reached end what they made from it too.
        sqlx::query("UPDATE sessions SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL").bind(now).bind(id).execute(&app.db).await?;
        return Err(unauthorized());
    }
    if now - row.get::<i64, _>(1) > SEEN_EVERY_MS {
        sqlx::query("UPDATE sessions SET last_seen_at = ? WHERE id = ?").bind(now).bind(id).execute(&app.db).await?;
    }
    let me = Me { account: Account { id: row.get(2), email: row.get(3), name: row.get(4) }, session: id.to_owned() };
    req.extensions_mut().insert(me);
    Ok(next.run(req).await)
}

async fn me(Extension(me): Extension<Me>) -> Json<Account> {
    Json(me.account)
}

async fn edit_me(State(app): State<Arc<App>>, Extension(mut me): Extension<Me>, b: Body<EditAccount>) -> Result<Json<Account>, Failure> {
    let name = text(&body(b)?.name, "A name", 80)?;
    sqlx::query("UPDATE accounts SET name = ? WHERE id = ?").bind(&name).bind(&me.account.id).execute(&app.db).await?;
    me.account.name = Some(name);
    Ok(Json(me.account))
}

async fn sessions(State(app): State<Arc<App>>, Extension(me): Extension<Me>) -> Result<Json<DeviceSessions>, Failure> {
    let rows = sqlx::query("SELECT id, device, created_at, last_seen_at FROM sessions WHERE account = ? AND revoked_at IS NULL ORDER BY created_at")
        .bind(&me.account.id)
        .fetch_all(&app.db)
        .await?;
    let sessions = rows
        .iter()
        .map(|r| {
            let id: String = r.get(0);
            DeviceSession { current: id == me.session, id, device: r.get(1), created_at: r.get(2), last_seen_at: r.get(3) }
        })
        .collect();
    Ok(Json(DeviceSessions { sessions }))
}

async fn end_session(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let done = sqlx::query("UPDATE sessions SET revoked_at = ? WHERE id = ? AND account = ? AND revoked_at IS NULL")
        .bind(app.now())
        .bind(&id)
        .bind(&me.account.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(not_found("session"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn sign_out(State(app): State<Arc<App>>, Extension(me): Extension<Me>) -> Result<StatusCode, Failure> {
    sqlx::query("UPDATE sessions SET revoked_at = ? WHERE id = ?").bind(app.now()).bind(&me.session).execute(&app.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- servers ---

/// The caller's membership of a server: its id and role.
async fn membership(app: &App, me: &Me, server: &str) -> Result<(String, Role), Failure> {
    let row = sqlx::query("SELECT id, role FROM members WHERE server = ? AND account = ?").bind(server).bind(&me.account.id).fetch_optional(&app.db).await?;
    row.map(|r| (r.get(0), Role::parse(r.get::<&str, _>(1)))).ok_or_else(|| not_found("server"))
}

/// Admins are made, changed and removed by the owner alone, as the server's own people list has it: otherwise one
/// admin could take the others' access away, or make anyone an admin.
const OWNER_MANAGES_ADMINS: &str = "Only the owner makes, changes or removes an admin.";

async fn manager(app: &App, me: &Me, server: &str) -> Result<Role, Failure> {
    let (_, role) = membership(app, me, server).await?;
    if !matches!(role, Role::Owner | Role::Admin) {
        return Err(forbidden("Only the owner and admins change who may use this server."));
    }
    Ok(role)
}

async fn servers(State(app): State<Arc<App>>, Extension(me): Extension<Me>) -> Result<Json<AccountServers>, Failure> {
    let rows = sqlx::query(
        "SELECT s.id, s.name, s.url, m.role, s.host_hash IS NOT NULL FROM members m JOIN servers s ON s.id = m.server
         WHERE m.account = ? ORDER BY s.created_at",
    )
    .bind(&me.account.id)
    .fetch_all(&app.db)
    .await?;
    let servers = rows
        .iter()
        .map(|r| AccountServer { id: r.get(0), name: r.get(1), url: r.get(2), role: Role::parse(r.get::<&str, _>(3)), linked: r.get(4) })
        .collect();
    Ok(Json(AccountServers { servers }))
}

async fn new_server(State(app): State<Arc<App>>, Extension(me): Extension<Me>, b: Body<NewServer>) -> Result<Json<LinkToken>, Failure> {
    let name = text(&body(b)?.name, "A server's name", 80)?;
    let (id, now) = (new_id(), app.now());
    let mut tx = app.db.begin().await?;
    sqlx::query("INSERT INTO servers (id, name, created_at) VALUES (?, ?, ?)").bind(&id).bind(&name).bind(now).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO members (id, server, account, role, created_at) VALUES (?, ?, ?, 'owner', ?)")
        .bind(new_id())
        .bind(&id)
        .bind(&me.account.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let link = link_token(&mut tx, &id, now).await?;
    tx.commit().await?;
    Ok(Json(link))
}

async fn link_token(tx: &mut sqlx::SqliteConnection, server: &str, now: i64) -> anyhow::Result<LinkToken> {
    let secret = secret();
    sqlx::query("UPDATE servers SET link_hash = ?, link_expires_at = ? WHERE id = ?")
        .bind(hash(&secret))
        .bind(now + LINK_TTL_MS)
        .bind(server)
        .execute(&mut *tx)
        .await?;
    Ok(LinkToken { server: server.into(), token: format!("{server}.{secret}"), expires_at: now + LINK_TTL_MS })
}

async fn new_link(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>) -> Result<Json<LinkToken>, Failure> {
    if membership(&app, &me, &server).await?.1 != Role::Owner {
        return Err(forbidden("Only the owner links the server."));
    }
    let mut conn = app.db.acquire().await?;
    Ok(Json(link_token(&mut conn, &server, app.now()).await?))
}

async fn delete_server(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>) -> Result<StatusCode, Failure> {
    if membership(&app, &me, &server).await?.1 != Role::Owner {
        return Err(forbidden("Only the owner removes the server."));
    }
    sqlx::query("DELETE FROM servers WHERE id = ?").bind(&server).execute(&app.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- the server's own requests ---

async fn link(State(app): State<Arc<App>>, b: Body<LinkServer>) -> Result<Json<Linked>, Failure> {
    let req = body(b)?;
    let refused = || bad("The link token is wrong or has expired; make a new one in the app.");
    let (server, token) = split_token(req.token.trim()).ok_or_else(refused)?;
    let person = text(&req.owner_person, "The owner's id", 64)?;
    let now = app.now();
    let mut tx = app.db.begin().await?;
    let row = sqlx::query("SELECT link_hash, link_expires_at FROM servers WHERE id = ?").bind(server).fetch_optional(&mut *tx).await?.ok_or_else(refused)?;
    let (link_hash, expires): (Option<String>, Option<i64>) = (row.get(0), row.get(1));
    if link_hash.as_deref() != Some(hash(token).as_str()) || expires.is_none_or(|e| e <= now) {
        return Err(refused());
    }
    let secret = secret();
    sqlx::query("UPDATE servers SET link_hash = NULL, link_expires_at = NULL, host_hash = ?, url = ?, epoch = epoch + 1 WHERE id = ?")
        .bind(hash(&secret))
        .bind(req.url.as_deref().map(str::trim).filter(|u| !u.is_empty()))
        .bind(server)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE members SET person = ? WHERE server = ? AND role = 'owner'").bind(&person).bind(server).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(Linked { server: server.into(), secret: format!("{server}.{secret}"), issuer: app.issuer.clone() }))
}

#[derive(Clone)]
struct Host(String);

async fn host_auth(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Result<Response, Failure> {
    let (id, secret) = bearer(&req).and_then(split_token).map(|(i, s)| (i.to_owned(), hash(s))).ok_or_else(unauthorized)?;
    let stored: Option<Option<String>> = sqlx::query_scalar("SELECT host_hash FROM servers WHERE id = ?").bind(&id).fetch_optional(&app.db).await?;
    if stored.flatten() != Some(secret) {
        return Err(unauthorized());
    }
    req.extensions_mut().insert(Host(id));
    Ok(next.run(req).await)
}

async fn host_report(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>, b: Body<HostReport>) -> Result<StatusCode, Failure> {
    let url = body(b)?.url.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty());
    if url.as_ref().is_some_and(|u| u.len() > 300 || !(u.starts_with("https://") || u.starts_with("http://"))) {
        return Err(bad("An address is an http(s) URL."));
    }
    sqlx::query("UPDATE servers SET url = ? WHERE id = ?").bind(url).bind(&server).execute(&app.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn host_access(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>) -> Result<Json<HostAccess>, Failure> {
    let epoch: i64 = sqlx::query_scalar("SELECT epoch FROM servers WHERE id = ?").bind(&server).fetch_one(&app.db).await?;
    let since = app.now() - protocol::account::DEVICE_LEASE_S * 1000;
    let ended_sessions = sqlx::query_scalar(
        "SELECT s.id FROM sessions s JOIN members m ON m.account = s.account
         WHERE m.server = ? AND s.revoked_at IS NOT NULL AND s.revoked_at > ? ORDER BY s.revoked_at",
    )
    .bind(&server)
    .bind(since)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(HostAccess { epoch: epoch as u64, members: member_list(&app, &server).await?, ended_sessions }))
}

// --- members ---

async fn member_list(app: &App, server: &str) -> anyhow::Result<Vec<Member>> {
    let rows = sqlx::query(
        "SELECT m.id, a.id, a.email, a.name, m.role, m.person FROM members m JOIN accounts a ON a.id = m.account
         WHERE m.server = ? ORDER BY m.created_at",
    )
    .bind(server)
    .fetch_all(&app.db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Member { id: r.get(0), account: r.get(1), email: r.get(2), name: r.get(3), role: Role::parse(r.get::<&str, _>(4)), person: r.get(5) })
        .collect())
}

async fn members(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>) -> Result<Json<Members>, Failure> {
    membership(&app, &me, &server).await?;
    Ok(Json(Members { members: member_list(&app, &server).await? }))
}

/// The role a member is given: never owner, and never one this version does not know.
fn grantable(role: Role) -> Result<&'static str, Failure> {
    match role {
        Role::Admin | Role::Member => Ok(role.as_str()),
        _ => Err(bad("A role given is admin or member.")),
    }
}

async fn target(app: &App, server: &str, member: &str) -> Result<(String, Role), Failure> {
    let row = sqlx::query("SELECT account, role FROM members WHERE id = ? AND server = ?").bind(member).bind(server).fetch_optional(&app.db).await?;
    row.map(|r| (r.get(0), Role::parse(r.get::<&str, _>(1)))).ok_or_else(|| not_found("member"))
}

async fn edit_member(
    State(app): State<Arc<App>>,
    Extension(me): Extension<Me>,
    Path((server, member)): Path<(String, String)>,
    b: Body<EditMember>,
) -> Result<StatusCode, Failure> {
    let given = body(b)?.role;
    let role = grantable(given)?;
    let my_role = manager(&app, &me, &server).await?;
    let now = target(&app, &server, &member).await?.1;
    if now == Role::Owner {
        return Err(forbidden("Nobody changes the owner's role."));
    }
    if (now == Role::Admin || given == Role::Admin) && my_role != Role::Owner {
        return Err(forbidden(OWNER_MANAGES_ADMINS));
    }
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE members SET role = ? WHERE id = ?").bind(role).bind(&member).execute(&mut *tx).await?;
    sqlx::query("UPDATE servers SET epoch = epoch + 1 WHERE id = ?").bind(&server).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_member(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path((server, member)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let (mine, _) = membership(&app, &me, &server).await?;
    let (_, role) = target(&app, &server, &member).await?;
    if role == Role::Owner {
        return Err(forbidden("Nobody removes the owner."));
    }
    // Anyone may leave; removing someone else is for the owner and admins, and an admin for the owner alone.
    if mine != member && manager(&app, &me, &server).await? != Role::Owner && role == Role::Admin {
        return Err(forbidden(OWNER_MANAGES_ADMINS));
    }
    let mut tx = app.db.begin().await?;
    sqlx::query("DELETE FROM members WHERE id = ?").bind(&member).execute(&mut *tx).await?;
    sqlx::query("UPDATE servers SET epoch = epoch + 1 WHERE id = ?").bind(&server).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- invites ---

fn invite_from(r: &sqlx::sqlite::SqliteRow) -> Invite {
    Invite { id: r.get(0), server: r.get(1), server_name: r.get(2), email: r.get(3), role: Role::parse(r.get::<&str, _>(4)), expires_at: r.get(5) }
}

const INVITE_COLUMNS: &str = "i.id, i.server, s.name, i.email, i.role, i.expires_at";

async fn invite(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>, b: Body<NewInvite>) -> Result<Json<Invite>, Failure> {
    let new = body(b)?;
    let address = email(&new.email)?;
    let role = grantable(new.role)?;
    let my_role = manager(&app, &me, &server).await?;
    if new.role == Role::Admin && my_role != Role::Owner {
        return Err(forbidden(OWNER_MANAGES_ADMINS));
    }
    // Naming the server's person the invite is for hands that person's data over, so only the owner may.
    let person = new.person.as_deref().map(str::trim).filter(|p| !p.is_empty());
    if person.is_some() && my_role != Role::Owner {
        return Err(forbidden("Only the owner says which of the server's people an invite is for."));
    }
    let member: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM members m JOIN accounts a ON a.id = m.account WHERE m.server = ? AND a.email = ?)")
        .bind(&server)
        .bind(&address)
        .fetch_one(&app.db)
        .await?;
    if member {
        return Err(bad("That address may use this server already."));
    }
    let (id, now) = (new_id(), app.now());
    sqlx::query("INSERT INTO invites (id, server, email, role, person, invited_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&server)
        .bind(&address)
        .bind(role)
        .bind(person)
        .bind(&me.account.id)
        .bind(now)
        .bind(now + INVITE_TTL_MS)
        .execute(&app.db)
        .await?;
    let row = sqlx::query(&format!("SELECT {INVITE_COLUMNS} FROM invites i JOIN servers s ON s.id = i.server WHERE i.id = ?")).bind(&id).fetch_one(&app.db).await?;
    let invite = invite_from(&row);
    let who = me.account.name.clone().unwrap_or_else(|| me.account.email.clone());
    app.send(
        &address,
        &format!("{who} invited you to {}", invite.server_name),
        format!(
            "{who} invited you to use the OpenRustBot server {}.\n\nSign in to OpenRustBot with this address ({address}) to accept. The invite works for a week.\n",
            invite.server_name
        ),
    )
    .await?;
    Ok(Json(invite))
}

async fn server_invites(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>) -> Result<Json<Invites>, Failure> {
    manager(&app, &me, &server).await?;
    let rows = sqlx::query(&format!(
        "SELECT {INVITE_COLUMNS} FROM invites i JOIN servers s ON s.id = i.server WHERE i.server = ? AND i.accepted_at IS NULL AND i.expires_at > ? ORDER BY i.created_at"
    ))
    .bind(&server)
    .bind(app.now())
    .fetch_all(&app.db)
    .await?;
    Ok(Json(Invites { invites: rows.iter().map(invite_from).collect() }))
}

async fn my_invites(State(app): State<Arc<App>>, Extension(me): Extension<Me>) -> Result<Json<Invites>, Failure> {
    let rows = sqlx::query(&format!(
        "SELECT {INVITE_COLUMNS} FROM invites i JOIN servers s ON s.id = i.server WHERE i.email = ? AND i.accepted_at IS NULL AND i.expires_at > ? ORDER BY i.created_at"
    ))
    .bind(&me.account.email)
    .bind(app.now())
    .fetch_all(&app.db)
    .await?;
    Ok(Json(Invites { invites: rows.iter().map(invite_from).collect() }))
}

async fn withdraw_invite(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let server: String = sqlx::query_scalar("SELECT server FROM invites WHERE id = ? AND accepted_at IS NULL")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(|| not_found("invite"))?;
    manager(&app, &me, &server).await.map_err(|_| not_found("invite"))?;
    sqlx::query("DELETE FROM invites WHERE id = ?").bind(&id).execute(&app.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn accept_invite(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(id): Path<String>) -> Result<Json<AccountServer>, Failure> {
    let now = app.now();
    let mut tx = app.db.begin().await?;
    // Only for the address it was sent to: the sign-in proved the account holds it.
    let row = sqlx::query("SELECT server, role, person FROM invites WHERE id = ? AND email = ? AND accepted_at IS NULL AND expires_at > ?")
        .bind(&id)
        .bind(&me.account.email)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| not_found("invite"))?;
    let (server, role, person): (String, String, Option<String>) = (row.get(0), row.get(1), row.get(2));
    let added = sqlx::query("INSERT INTO members (id, server, account, role, person, created_at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (server, account) DO NOTHING")
        .bind(new_id())
        .bind(&server)
        .bind(&me.account.id)
        .bind(&role)
        .bind(&person)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE invites SET accepted_at = ? WHERE id = ?").bind(now).bind(&id).execute(&mut *tx).await?;
    if added.rows_affected() > 0 {
        sqlx::query("UPDATE servers SET epoch = epoch + 1 WHERE id = ?").bind(&server).execute(&mut *tx).await?;
    }
    let r = sqlx::query("SELECT s.id, s.name, s.url, m.role, s.host_hash IS NOT NULL FROM members m JOIN servers s ON s.id = m.server WHERE m.server = ? AND m.account = ?")
        .bind(&server)
        .bind(&me.account.id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(AccountServer { id: r.get(0), name: r.get(1), url: r.get(2), role: Role::parse(r.get::<&str, _>(3)), linked: r.get(4) }))
}

// --- tickets ---

async fn new_ticket(State(app): State<Arc<App>>, Extension(me): Extension<Me>, Path(server): Path<String>) -> Result<Json<Ticket>, Failure> {
    let row = sqlx::query(
        "SELECT m.id, m.role, m.person, s.epoch, s.host_hash IS NOT NULL FROM members m JOIN servers s ON s.id = m.server
         WHERE m.server = ? AND m.account = ?",
    )
    .bind(&server)
    .bind(&me.account.id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(|| not_found("server"))?;
    if !row.get::<bool, _>(4) {
        return Err(bad("The server is not linked yet."));
    }
    let now = app.now() / 1000;
    let claims = TicketClaims {
        iss: app.issuer.clone(),
        aud: server,
        sub: me.account.id.clone(),
        kind: TicketKind::Client,
        sid: me.session.clone(),
        jti: new_id(),
        iat: now,
        exp: now + TICKET_TTL_S,
        role: Role::parse(row.get::<&str, _>(1)),
        mid: row.get(0),
        epoch: row.get::<i64, _>(3) as u64,
        name: me.account.name.clone(),
        person: row.get(2),
        cnf: None,
        hkey: None,
    };
    Ok(Json(Ticket { token: app.signer.sign(&claims), expires_at: claims.exp * 1000 }))
}

async fn jwks(State(app): State<Arc<App>>) -> Json<ticket::Jwks> {
    Json(ticket::Jwks { keys: vec![app.signer.jwk()] })
}
