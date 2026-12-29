//! A person's sign-ins to websites, beside their API keys (`vault`). A bot never reads one: the browser's sign-in
//! tools (`browser_login`) type the password and the authenticator's code into a page of the login's own site.
//!
//! A login is kept for a site, a registrable domain like `example.com` whose subdomains share it; a host with no
//! registrable domain (an address of the person's own network) is matched alone. The password and the authenticator
//! secret are sealed apart, each bound to the row, so neither opens in another row or in the other's place.

use crate::api::Failure;
use crate::App;
use anyhow::Context;
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, NewVaultLogin, Person, VaultLogin};
use sqlx::Row;

const USERNAME_MAX: usize = 500;
const PASSWORD_MAX: usize = 500;
const NOTE_MAX: usize = 500;

/// A login opened for use.
pub struct Opened {
    pub view: VaultLogin,
    pub password: String,
    pub totp: Option<crate::totp::Secret>,
}

fn bound(field: &str, id: &str, owner: &str, site: &str) -> Vec<u8> {
    format!("vault-login:{field}:{id}:{owner}:{site}").into_bytes()
}

const COLUMNS: &str = "id, owner, site, username, secret, totp, note, created_at, last_used_at";

fn view(r: &sqlx::sqlite::SqliteRow) -> VaultLogin {
    VaultLogin {
        id: r.get("id"),
        site: r.get("site"),
        username: r.get("username"),
        has_totp: r.get::<Option<Vec<u8>>, _>("totp").is_some(),
        note: r.get("note"),
        created_at: r.get("created_at"),
        last_used_at: r.get("last_used_at"),
    }
}

fn is_ip(host: &str) -> bool {
    host.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok()
}

/// Whether `host` is on the person's own machine, where a page is let sign in without https.
pub fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The site a login is kept for, from an address or a host: its registrable domain, or the host itself when it has
/// none. A public suffix (`co.uk`, `github.io`) is no site; an address of the person's own network only for the
/// server's owner.
pub fn site_of(given: &str, private_allowed: bool) -> Result<String, &'static str> {
    let given = given.trim();
    let with_scheme = if given.contains("://") { given.to_owned() } else { format!("https://{given}") };
    let url = url::Url::parse(&with_scheme).map_err(|_| "not an address or a site")?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("not a website's address");
    }
    let host = url.host_str().ok_or("not an address or a site")?.to_ascii_lowercase();
    let host = host.trim_end_matches('.').to_owned();
    if is_ip(&host) || !host.contains('.') {
        return if private_allowed { Ok(host) } else { Err("an address of a private network") };
    }
    let suffix = psl::suffix(host.as_bytes());
    if suffix.is_some_and(|s| s.is_known() && s.as_bytes() == host.as_bytes()) {
        return Err("a public suffix, not a site");
    }
    match psl::domain(host.as_bytes()) {
        Some(d) if d.suffix().is_known() => Ok(String::from_utf8_lossy(d.as_bytes()).into_owned()),
        _ if private_allowed => Ok(host),
        _ => Err("not a site on the internet"),
    }
}

/// Whether a page on `host` belongs to `site`.
pub fn site_has(site: &str, host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == site || (!is_ip(site) && host.ends_with(&format!(".{site}")))
}

/// The sites the person keeps a login for, and the server: a copy of one of them is where a bot would be led to type it.
pub async fn sites(app: &App, owner: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT DISTINCT site FROM vault_logins WHERE owner IN (?, 'server')").bind(owner).fetch_all(&app.hub.read).await?)
}

/// The person's logins for a page on `host`, the most particular site first.
pub async fn for_host(app: &App, owner: &str, host: &str) -> anyhow::Result<Vec<VaultLogin>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_logins WHERE owner = ?")).bind(owner).fetch_all(&app.hub.read).await?;
    let mut found: Vec<VaultLogin> = rows.iter().map(view).filter(|l| site_has(&l.site, host)).collect();
    found.sort_by(|a, b| b.site.len().cmp(&a.site.len()).then(a.username.cmp(&b.username)));
    Ok(found)
}

/// A login with its secrets, to be typed.
pub async fn open(app: &App, owner: &str, id: &str) -> anyhow::Result<Opened> {
    let r = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_logins WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&app.hub.read).await?.context("the login is gone")?;
    let v = view(&r);
    let sealed: Vec<u8> = r.get("secret");
    let password = app.secrets.open(&sealed, &bound("password", &v.id, owner, &v.site)).context("a login cannot be opened with this server's secret key")?;
    let totp = match r.get::<Option<Vec<u8>>, _>("totp") {
        Some(sealed) => {
            let text = app.secrets.open(&sealed, &bound("totp", &v.id, owner, &v.site)).context("an authenticator secret cannot be opened with this server's secret key")?;
            Some(crate::totp::parse(&text).map_err(|e| anyhow::anyhow!("the authenticator secret kept is unusable: {e}"))?)
        }
        None => None,
    };
    Ok(Opened { view: v, password, totp })
}

pub async fn used(app: &App, id: &str) {
    let mut w = app.hub.writer().await;
    if let Err(e) = sqlx::query("UPDATE vault_logins SET last_used_at = ? WHERE id = ?").bind(crate::now_ms()).bind(id).execute(&mut *w).await {
        tracing::warn!("cannot note a login's use: {e}");
    }
}

/// Keeps a login, in place of the one for the same site and username: what is left out goes on as it was, and the
/// note too unless `with_note` (the person's form gives it whole; a bot's tool never does).
pub async fn put(app: &App, owner: &str, new: &NewVaultLogin, with_note: bool) -> Result<VaultLogin, Text> {
    keep(app, owner, crate::connections::private_allowed(app, owner), new, with_note, None).await
}

/// `put` in place of the login `wrong` of the same site, whose username may be what was wrong: it takes the new name,
/// unless another login of the site has that name already, which then takes the password.
pub async fn correct(app: &App, owner: &str, new: &NewVaultLogin, wrong: &str) -> Result<VaultLogin, Text> {
    keep(app, owner, crate::connections::private_allowed(app, owner), new, false, Some(wrong)).await
}

/// `put` into the server's vault; `private` lets it be for a host of a private network.
pub async fn put_for_server(app: &App, private: bool, new: &NewVaultLogin) -> Result<VaultLogin, Text> {
    keep(app, crate::vault_access::SERVER, private, new, true, None).await
}

async fn keep(app: &App, owner: &str, private: bool, new: &NewVaultLogin, with_note: bool, wrong: Option<&str>) -> Result<VaultLogin, Text> {
    let site = site_of(&new.site, private).map_err(|why| Text::with(Key::VaultLoginSite, [("why", why.to_owned())]))?;
    let username = new.username.trim();
    if username.is_empty() || username.chars().count() > USERNAME_MAX || username.chars().any(char::is_control) {
        return Err(Key::VaultLoginUsername.into());
    }
    let password = new.password.as_deref().filter(|p| !p.is_empty());
    if password.is_some_and(|p| p.trim().is_empty() || p.chars().count() > PASSWORD_MAX || p.chars().any(char::is_control)) {
        return Err(Key::VaultLoginPassword.into());
    }
    let totp = match new.totp.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(crate::totp::kept(&crate::totp::parse(t).map_err(|why| Text::with(Key::VaultLoginTotp, [("why", why.to_owned())]))?)),
        None => None,
    };
    let note = new.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(NOTE_MAX).collect::<String>());
    let kept = sqlx::query("SELECT id FROM vault_logins WHERE owner = ? AND site = ? AND (username = ? OR id = ?) ORDER BY username = ? DESC LIMIT 1")
        .bind(owner)
        .bind(&site)
        .bind(username)
        .bind(wrong)
        .bind(username)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(|e| internal(e.into()))?
        .map(|r| r.get::<String, _>("id"));
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    let done = async {
        let id = match kept {
            Some(id) => {
                if let Some(p) = password {
                    sqlx::query("UPDATE vault_logins SET username = ?, secret = ? WHERE id = ?").bind(username).bind(app.secrets.seal(p, &bound("password", &id, owner, &site))).bind(&id).execute(&mut *w).await?;
                }
                if let Some(t) = &totp {
                    sqlx::query("UPDATE vault_logins SET totp = ? WHERE id = ?").bind(app.secrets.seal(t, &bound("totp", &id, owner, &site))).bind(&id).execute(&mut *w).await?;
                } else if new.remove_totp {
                    sqlx::query("UPDATE vault_logins SET totp = NULL WHERE id = ?").bind(&id).execute(&mut *w).await?;
                }
                if with_note {
                    sqlx::query("UPDATE vault_logins SET note = ? WHERE id = ?").bind(&note).bind(&id).execute(&mut *w).await?;
                }
                id
            }
            None => {
                let Some(p) = password else { return Ok(None) };
                let id = uuid::Uuid::now_v7().to_string();
                sqlx::query("INSERT INTO vault_logins (id, owner, site, username, secret, totp, note, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                    .bind(&id)
                    .bind(owner)
                    .bind(&site)
                    .bind(username)
                    .bind(app.secrets.seal(p, &bound("password", &id, owner, &site)))
                    .bind(totp.as_ref().map(|t| app.secrets.seal(t, &bound("totp", &id, owner, &site))))
                    .bind(&note)
                    .bind(now)
                    .execute(&mut *w)
                    .await?;
                id
            }
        };
        let r = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_logins WHERE id = ?")).bind(&id).fetch_one(&mut *w).await?;
        anyhow::Ok(Some(view(&r)))
    }
    .await;
    match done {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err(Key::VaultLoginPassword.into()),
        Err(e) => Err(internal(e)),
    }
}

fn internal(e: anyhow::Error) -> Text {
    tracing::error!("cannot keep a login: {e:#}");
    Key::Internal.into()
}

// ---- The API --------------------------------------------------------------------------------------------------

pub async fn list(app: &App, me: &Person) -> Result<protocol::VaultLogins, Failure> {
    Ok(protocol::VaultLogins { logins: of(app, &me.id).await? })
}

/// The logins in `owner`'s vault: a person's, or the server's.
pub(crate) async fn of(app: &App, owner: &str) -> anyhow::Result<Vec<VaultLogin>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_logins WHERE owner = ? ORDER BY site, username")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(view).collect())
}

pub async fn add(app: &App, me: &Person, new: NewVaultLogin) -> Result<VaultLogin, Failure> {
    put(app, &me.id, &new, true).await.map_err(crate::api::bad)
}

pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    let done = sqlx::query("DELETE FROM vault_logins WHERE id = ? AND owner = ?").bind(id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::VaultLoginNotFound.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_is_kept_for_the_registrable_domain_and_its_subdomains_share_it() {
        assert_eq!(site_of("https://accounts.example.com/sign-in?x=1", false).unwrap(), "example.com");
        assert_eq!(site_of("www.example.co.uk", false).unwrap(), "example.co.uk");
        assert_eq!(site_of("Ada.GitHub.io", false).unwrap(), "ada.github.io");
        assert!(site_of("github.io", false).is_err() && site_of("co.uk", false).is_err());
        assert!(site_of("ftp://example.com", false).is_err());
        assert!(site_of("http://127.0.0.1:8080/login", false).is_err());
        assert_eq!(site_of("http://127.0.0.1:8080/login", true).unwrap(), "127.0.0.1");
        assert_eq!(site_of("localhost", true).unwrap(), "localhost");

        assert!(site_has("example.com", "example.com") && site_has("example.com", "accounts.example.com"));
        assert!(!site_has("example.com", "badexample.com") && !site_has("example.com", "example.com.evil.test"));
        assert!(!site_has("1.0.0.1", "127.1.0.0.1"));
        assert!(is_loopback("localhost") && is_loopback("127.0.0.1") && is_loopback("[::1]") && !is_loopback("example.com"));
    }
}
