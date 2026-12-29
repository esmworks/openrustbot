//! Password managers a person connects to their vault, so their bots sign in with the logins kept there without
//! each being copied in (`browser_login` reads them beside the vault's own). What a manager is connected with is
//! sealed like the vault's passwords. Its list (which logins, for which addresses) is kept in memory for a while; a
//! password is read from the manager only when a page of its site asks for one, and never kept.

use crate::App;
use crate::api::{Body, Failure, body};
use crate::password_manager_drivers::{Driver, Entry, Failed, Secret, Setup};
use crate::vault_logins::{self, Opened};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, NewPasswordManager, PasswordManager, PasswordManagerKind, PasswordManagerProblem, Person, VaultLogin};
use serde_json::json;
use sqlx::Row;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The folder of the data folder that keeps each manager's sign-in state, one folder per manager.
const DIR: &str = "password-managers";
/// How long a manager's list of logins is used before it is read again.
const LIST_FOR: Duration = Duration::from_secs(10 * 60);
/// How old a kept list must be before a page it has no login for reads the manager again: a site the person keeps no
/// login for in any manager would otherwise start the manager's program at every sign-in.
const REREAD_AFTER: Duration = Duration::from_secs(60);
const SECRET_MAX: usize = 4000;
const SCOPE_MAX: usize = 200;
/// What a login read from a manager is called among the vault's: this, the manager's row and the manager's own id.
pub const ID_PREFIX: &str = "pm:";

/// The managers' programs and what was read from them lately.
pub struct Managers {
    drivers: tokio::sync::Mutex<HashMap<String, Arc<Driver>>>,
    lists: tokio::sync::Mutex<HashMap<String, (Instant, Vec<Entry>)>>,
    programs: std::sync::Mutex<(PathBuf, PathBuf)>,
    reread_after: std::sync::Mutex<Duration>,
}

impl Default for Managers {
    fn default() -> Self {
        Managers { drivers: Default::default(), lists: Default::default(), programs: std::sync::Mutex::new(("bw".into(), "pass-cli".into())), reread_after: std::sync::Mutex::new(REREAD_AFTER) }
    }
}

impl Managers {
    /// Where the Bitwarden and Proton Pass programs are; their names on the search path unless set here (tests put
    /// stand-ins in their place).
    pub fn use_programs(&self, bitwarden: PathBuf, proton_pass: PathBuf) {
        *self.programs.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (bitwarden, proton_pass);
    }

    /// How old a kept list must be before a page it has no login for reads the manager again (tests make it none).
    pub fn reread_after(&self, after: Duration) {
        *self.reread_after.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = after;
    }

    fn program(&self, kind: PasswordManagerKind) -> PathBuf {
        let p = self.programs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match kind {
            PasswordManagerKind::ProtonPass => p.1.clone(),
            _ => p.0.clone(),
        }
    }

    async fn forget(&self, id: &str) {
        self.drivers.lock().await.remove(id);
        self.lists.lock().await.remove(id);
    }
}

fn kind_str(k: PasswordManagerKind) -> &'static str {
    match k {
        PasswordManagerKind::ProtonPass => "protonPass",
        _ => "bitwarden",
    }
}

pub(crate) fn kind_name(k: PasswordManagerKind) -> &'static str {
    match k {
        PasswordManagerKind::ProtonPass => "Proton Pass",
        _ => "Bitwarden",
    }
}

fn problem_str(p: PasswordManagerProblem) -> &'static str {
    match p {
        PasswordManagerProblem::Auth => "auth",
        PasswordManagerProblem::Scope => "scope",
        PasswordManagerProblem::NoCli => "noCli",
        PasswordManagerProblem::Failed | PasswordManagerProblem::Unknown => "failed",
    }
}

/// What a manager's sealed secret is bound to: its row, owner, kind and server. Moved to another row, or left behind
/// when the row is pointed at another server in the database, it does not open.
fn bound(id: &str, owner: &str, kind: &str, server: Option<&str>) -> Vec<u8> {
    format!("password-manager:{id}:{owner}:{kind}:{}", server.unwrap_or_default()).into_bytes()
}

const COLUMNS: &str = "id, owner, kind, scope, server, secret, count, problem, read_at, created_at";

fn view(r: &sqlx::sqlite::SqliteRow) -> PasswordManager {
    PasswordManager {
        id: r.get("id"),
        kind: serde_json::from_value(json!(r.get::<String, _>("kind"))).unwrap_or_default(),
        scope: r.get("scope"),
        server: r.get("server"),
        count: u32::try_from(r.get::<i64, _>("count")).unwrap_or_default(),
        problem: r.get::<Option<String>, _>("problem").and_then(|p| serde_json::from_value(json!(p)).ok()),
        read_at: r.get("read_at"),
        created_at: r.get("created_at"),
    }
}

fn state_dir(app: &App, id: &str) -> std::io::Result<PathBuf> {
    let dir = app.config.data_dir.join(DIR).join(id);
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

fn remove_dir(app: &App, id: &str) {
    let _ = std::fs::remove_dir_all(app.config.data_dir.join(DIR).join(id));
}

/// Whether the manager is still connected: a read that began before it was removed must not bring it back.
async fn connected(app: &App, id: &str) -> bool {
    matches!(sqlx::query_scalar::<_, i64>("SELECT 1 FROM password_managers WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await, Ok(Some(_)))
}

/// After a read of manager `id`: when it was removed meanwhile, what the read put back (its program, its list, the
/// sign-in state its program wrote again) is taken away once more. Whether it is still connected.
async fn still_connected(app: &App, id: &str) -> bool {
    if connected(app, id).await {
        return true;
    }
    app.managers.forget(id).await;
    remove_dir(app, id);
    false
}

/// The row's program, made once and kept. Made under the lock that keeps it: two reads at once share one program, as
/// its commands share one state folder and must run one at a time.
async fn driver(app: &App, r: &sqlx::sqlite::SqliteRow) -> anyhow::Result<Arc<Driver>> {
    let v = view(r);
    let mut drivers = app.managers.drivers.lock().await;
    if let Some(d) = drivers.get(&v.id) {
        return Ok(d.clone());
    }
    if !connected(app, &v.id).await {
        anyhow::bail!("password manager {} is no longer connected", v.id);
    }
    let owner: String = r.get("owner");
    let sealed: Vec<u8> = r.get("secret");
    let plain = app.secrets.open(&sealed, &bound(&v.id, &owner, kind_str(v.kind), v.server.as_deref())).ok_or_else(|| anyhow::anyhow!("a password manager cannot be opened with this server's secret key"))?;
    let secret: Secret = serde_json::from_str(&plain)?;
    let setup = Setup { kind: v.kind, secret, scope: v.scope.clone(), server: v.server.clone(), state_dir: state_dir(app, &v.id)?, program: app.managers.program(v.kind) };
    let d = Arc::new(Driver::new(setup));
    drivers.insert(v.id, d.clone());
    Ok(d)
}

/// Keeps how the last read went on the row, for its owner to see.
async fn note(app: &App, id: &str, problem: Option<PasswordManagerProblem>, count: Option<usize>) {
    let mut w = app.hub.writer().await;
    let q = match count {
        Some(c) => sqlx::query("UPDATE password_managers SET problem = ?, count = ?, read_at = ? WHERE id = ?").bind(problem.map(problem_str)).bind(i64::try_from(c).unwrap_or_default()),
        None => sqlx::query("UPDATE password_managers SET problem = ?, read_at = ? WHERE id = ?").bind(problem.map(problem_str)),
    };
    if let Err(e) = q.bind(crate::now_ms()).bind(id).execute(&mut *w).await {
        tracing::warn!("cannot note a password manager's read: {e}");
    }
}

/// The row's list of logins: the one read lately, or read now.
async fn entries(app: &App, r: &sqlx::sqlite::SqliteRow, fresh: bool) -> Result<Vec<Entry>, PasswordManagerProblem> {
    let id: String = r.get("id");
    if !fresh && let Some((_, list)) = app.managers.lists.lock().await.get(&id).filter(|(at, _)| at.elapsed() < LIST_FOR) {
        return Ok(list.clone());
    }
    let d = driver(app, r).await.map_err(|e| {
        tracing::error!("{e:#}");
        PasswordManagerProblem::Failed
    })?;
    let read = d.entries().await;
    if !still_connected(app, &id).await {
        return Err(PasswordManagerProblem::Failed);
    }
    match read {
        Ok(list) => {
            app.managers.lists.lock().await.insert(id.clone(), (Instant::now(), list.clone()));
            note(app, &id, None, Some(list.len())).await;
            Ok(list)
        }
        Err(Failed { problem, detail }) => {
            tracing::info!("password manager {id} could not be read ({}): {detail}", problem_str(problem));
            app.managers.lists.lock().await.remove(&id);
            note(app, &id, Some(problem), None).await;
            Err(problem)
        }
    }
}

/// The host an address of a manager's login is for: an https page, or plain http on the person's own machine, as
/// for the vault's own logins.
fn host_of(raw: &str) -> Option<String> {
    let given = if raw.contains("://") { raw.to_owned() } else { format!("https://{raw}") };
    let url = url::Url::parse(&given).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    (url.scheme() == "https" || (url.scheme() == "http" && vault_logins::is_loopback(&host))).then_some(host)
}

/// The site a login is shown for when it fits a page on `page`: the host alone for an exact one, its registrable
/// domain (whose subdomains share it) otherwise. `None` when it does not fit.
fn fits(urls: &[(String, bool)], page: &str, private: bool) -> Option<String> {
    let page = page.trim_end_matches('.').to_ascii_lowercase();
    urls.iter().find_map(|(url, exact)| {
        let host = host_of(url)?;
        if *exact {
            return (host == page).then_some(host);
        }
        let site = vault_logins::site_of(&host, private).ok()?;
        vault_logins::site_has(&site, &page).then_some(site)
    })
}

/// The logins the person's managers hold for a page on `host`, with their passwords, read from the managers now. A
/// manager that cannot be read is left out and its problem kept on its row; one login that cannot be read does not
/// keep the others back. Only the managers `may` lets through are read.
pub async fn for_host(app: &App, owner: &str, host: &str, may: impl Fn(&str) -> bool) -> Vec<Opened> {
    let rows = match sqlx::query(&format!("SELECT {COLUMNS} FROM password_managers WHERE owner = ? ORDER BY created_at")).bind(owner).fetch_all(&app.hub.read).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!("cannot read the password managers: {e}");
            return vec![];
        }
    };
    let private = crate::connections::private_allowed(app, owner);
    let mut out = vec![];
    for r in &rows {
        let id: String = r.get("id");
        if !may(&id) {
            continue;
        }
        let kept_for = app.managers.lists.lock().await.get(&id).map(|(at, _)| at.elapsed()).filter(|age| *age < LIST_FOR);
        let Ok(mut list) = entries(app, r, false).await else { continue };
        let fit = |list: &[Entry]| list.iter().any(|e| fits(&e.urls, host, private).is_some());
        // A login saved in the manager after its list was kept is not in it: a kept list that is not new is read once
        // more before saying none. One read in this call, or a moment ago, is not.
        let floor = *app.managers.reread_after.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !fit(&list) && kept_for.is_some_and(|age| age >= floor) {
            let Ok(fresh) = entries(app, r, true).await else { continue };
            list = fresh;
        }
        let fitting: Vec<(&Entry, String)> = list.iter().filter_map(|e| fits(&e.urls, host, private).map(|s| (e, s))).collect();
        if fitting.is_empty() {
            continue;
        }
        let Ok(d) = driver(app, r).await else { continue };
        let v = view(r);
        for (e, site) in fitting {
            let login = match d.login(&e.reference).await {
                Ok(l) if !l.password.is_empty() => l,
                Ok(_) => continue,
                Err(Failed { problem, detail }) => {
                    tracing::info!("a login of password manager {} could not be read ({}): {detail}", v.id, problem_str(problem));
                    // The kept list named a login the manager no longer gives (moved, deleted): read anew next time.
                    app.managers.lists.lock().await.remove(&v.id);
                    continue;
                }
            };
            let totp = login.totp.as_deref().and_then(|t| crate::totp::parse(t).ok());
            out.push(Opened {
                view: VaultLogin {
                    id: format!("{ID_PREFIX}{}:{}", v.id, e.reference),
                    site,
                    username: login.username,
                    has_totp: totp.is_some(),
                    note: Some(kind_name(v.kind).to_owned()),
                    created_at: v.created_at,
                    last_used_at: None,
                },
                password: login.password,
                totp,
            });
        }
        if !still_connected(app, &v.id).await {
            out.retain(|o| !o.view.id.starts_with(&format!("{ID_PREFIX}{}:", v.id)));
        }
    }
    out
}

/// Whether `url`'s host is reached on the public internet alone. The manager's own program looks the name up itself,
/// past the server's guard that refuses private addresses, so the name is looked up here first: an address that
/// spells no private address but leads to one (a name of the local network) is refused like one that does.
async fn resolves_public(url: &reqwest::Url) -> bool {
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else { return false };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match tokio::net::lookup_host((host, port)).await {
        Ok(addrs) => {
            let addrs: Vec<_> = addrs.collect();
            !addrs.is_empty() && addrs.iter().all(|a| crate::outbound::is_public(a.ip()))
        }
        Err(_) => false,
    }
}

/// The person's password managers whose last read failed, by kind: their logins were not looked at.
pub async fn unreadable(app: &App, owner: &str, may: impl Fn(&str) -> bool) -> Vec<&'static str> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM password_managers WHERE owner = ? AND problem IS NOT NULL ORDER BY created_at"))
        .bind(owner)
        .fetch_all(&app.hub.read)
        .await
        .unwrap_or_default();
    rows.iter().map(view).filter(|m| may(&m.id)).map(|m| kind_name(m.kind)).collect()
}

// ---- The API --------------------------------------------------------------------------------------------------

type AppState = Arc<App>;

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/api/vault/managers", axum::routing::get(list).post(add))
        .route("/api/vault/managers/{manager}", axum::routing::delete(delete))
        .route("/api/vault/managers/{manager}/refresh", axum::routing::post(refresh))
}

fn problem_key(p: PasswordManagerProblem) -> Key {
    match p {
        PasswordManagerProblem::Auth => Key::PasswordManagerAuth,
        PasswordManagerProblem::Scope => Key::PasswordManagerScope,
        PasswordManagerProblem::NoCli => Key::PasswordManagerNoCli,
        PasswordManagerProblem::Failed | PasswordManagerProblem::Unknown => Key::PasswordManagerFailed,
    }
}

fn not_found() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::PasswordManagerNotFound.into())
}

pub(crate) async fn all(app: &App, owner: &str) -> anyhow::Result<Vec<PasswordManager>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM password_managers WHERE owner = ? ORDER BY created_at")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(view).collect())
}

async fn list(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::PasswordManagerList>, Failure> {
    Ok(Json(protocol::PasswordManagerList { managers: all(&app, &me.id).await? }))
}

/// The secret and the checked server and folder of a manager to connect.
fn given(app: &App, owner: &str, new: &NewPasswordManager) -> Result<(Secret, String, Option<String>), Text> {
    let word = |v: &Option<String>| v.as_deref().map(str::trim).filter(|w| !w.is_empty() && w.len() <= SECRET_MAX).map(str::to_owned);
    let scope = new.scope.trim().to_owned();
    if scope.len() > SCOPE_MAX {
        return Err(Key::PasswordManagerScope.into());
    }
    match new.kind {
        // A kind this server does not know (sent by a newer app) has nothing here to read it with.
        PasswordManagerKind::Unknown => Err(Key::PasswordManagerFields.into()),
        PasswordManagerKind::Bitwarden => {
            let (Some(client_id), Some(client_secret)) = (word(&new.client_id), word(&new.client_secret)) else { return Err(Key::PasswordManagerFields.into()) };
            // A master password is kept as typed: spaces at its ends may be part of it.
            let Some(password) = new.password.clone().filter(|p| !p.is_empty() && p.len() <= SECRET_MAX) else { return Err(Key::PasswordManagerFields.into()) };
            if scope.is_empty() {
                return Err(Key::PasswordManagerFolder.into());
            }
            // The server signs in there itself: a person's own manager is pointed into its network only by the owner.
            let server = match word(&new.server) {
                Some(s) => {
                    let url: reqwest::Url = s.parse().map_err(|_| Text::from(Key::PasswordManagerServer))?;
                    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
                        return Err(Key::PasswordManagerServer.into());
                    }
                    crate::outbound::Outbound::check(&url, crate::connections::private_allowed(app, owner)).map_err(|_| Text::from(Key::PasswordManagerServer))?;
                    Some(url.as_str().trim_end_matches('/').to_owned())
                }
                None => None,
            };
            Ok((Secret::Bitwarden { client_id, client_secret, password }, scope, server))
        }
        PasswordManagerKind::ProtonPass => {
            let token = word(&new.token).ok_or(Key::PasswordManagerFields)?;
            Ok((Secret::Token(token), scope, None))
        }
    }
}

/// Connects a manager. It is read once first: details that are refused, or a folder or vault that is not there, are
/// said at once and nothing is kept.
async fn add(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<NewPasswordManager>) -> Result<Json<PasswordManager>, Failure> {
    let new = body(b)?;
    let (secret, scope, server) = given(&app, &me.id, &new).map_err(crate::api::bad)?;
    if let Some(s) = &server
        && !crate::connections::private_allowed(&app, &me.id)
    {
        let public = match s.parse::<reqwest::Url>() {
            Ok(url) => resolves_public(&url).await,
            Err(_) => false,
        };
        if !public {
            return Err(crate::api::bad(Key::PasswordManagerServer));
        }
    }
    let kind = kind_str(new.kind);
    let taken: Option<String> = sqlx::query_scalar("SELECT id FROM password_managers WHERE owner = ? AND kind = ? AND scope = ?").bind(&me.id).bind(kind).bind(&scope).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if taken.is_some() {
        return Err(crate::api::bad(Key::PasswordManagerExists));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let dir = state_dir(&app, &id).map_err(anyhow::Error::from)?;
    let sealed = app.secrets.seal(&serde_json::to_string(&secret).map_err(anyhow::Error::from)?, &bound(&id, &me.id, kind, server.as_deref()));
    let d = Arc::new(Driver::new(Setup { kind: new.kind, secret, scope: scope.clone(), server: server.clone(), state_dir: dir, program: app.managers.program(new.kind) }));
    let list = match d.entries().await {
        Ok(list) => list,
        Err(Failed { problem, detail }) => {
            tracing::info!("a password manager could not be connected ({}): {detail}", problem_str(problem));
            remove_dir(&app, &id);
            return Err(crate::api::bad(problem_key(problem)));
        }
    };
    let now = crate::now_ms();
    {
        let mut w = app.hub.writer().await;
        let done = sqlx::query("INSERT INTO password_managers (id, owner, kind, scope, server, secret, count, read_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(&me.id)
            .bind(kind)
            .bind(&scope)
            .bind(&server)
            .bind(&sealed)
            .bind(i64::try_from(list.len()).unwrap_or_default())
            .bind(now)
            .bind(now)
            .execute(&mut *w)
            .await;
        if let Err(e) = done {
            drop(w);
            remove_dir(&app, &id);
            return Err(anyhow::Error::from(e).into());
        }
    }
    app.managers.drivers.lock().await.insert(id.clone(), d);
    app.managers.lists.lock().await.insert(id.clone(), (Instant::now(), list.clone()));
    Ok(Json(PasswordManager { id, kind: new.kind, scope, server, count: u32::try_from(list.len()).unwrap_or(u32::MAX), problem: None, read_at: Some(now), created_at: now }))
}

/// Reads a manager's list again now, rather than when the kept one runs out.
async fn refresh(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<PasswordManager>, Failure> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM password_managers WHERE id = ? AND owner = ?")).bind(&id).bind(&me.id).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?.ok_or_else(not_found)?;
    let _ = entries(&app, &row, true).await;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM password_managers WHERE id = ?")).bind(&id).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?.ok_or_else(not_found)?;
    Ok(Json(view(&row)))
}

/// Disconnects a manager and removes its sign-in state; the logins in the manager are not touched.
async fn delete(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let done = {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM password_managers WHERE id = ? AND owner = ?").bind(&id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?
    };
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    app.managers.forget(&id).await;
    remove_dir(&app, &id);
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_managers_login_fits_its_site_and_an_exact_one_its_host_alone() {
        let wide = vec![("https://ornek.com/giris".to_owned(), false)];
        assert_eq!(fits(&wide, "app.ornek.com", false).as_deref(), Some("ornek.com"));
        assert_eq!(fits(&wide, "ornek.com.evil.test", false), None);
        let exact = vec![("https://tek.ornek.com".to_owned(), true)];
        assert_eq!(fits(&exact, "tek.ornek.com", false).as_deref(), Some("tek.ornek.com"));
        assert_eq!(fits(&exact, "alt.tek.ornek.com", false), None);
        assert_eq!(fits(&exact, "ornek.com", false), None);
        // Over plain http a password is typed only on the person's own machine.
        assert_eq!(fits(&[("http://ornek.com".to_owned(), false)], "ornek.com", false), None);
        assert_eq!(fits(&[("http://127.0.0.1:8080".to_owned(), false)], "127.0.0.1", true).as_deref(), Some("127.0.0.1"));
        assert_eq!(fits(&[("ornek.com".to_owned(), false)], "ornek.com", false).as_deref(), Some("ornek.com"));
    }

    #[tokio::test]
    async fn a_manager_server_whose_name_leads_to_a_private_address_is_not_public() {
        for private in ["https://localhost", "https://127.0.0.1:8443", "https://[::1]"] {
            assert!(!resolves_public(&private.parse().unwrap()).await, "{private}");
        }
    }
}
