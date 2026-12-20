//! Sign-ins from a passwords file a browser or a password manager exported (CSV), into the person's vault. Each line
//! is held to what a sign-in typed in the app is held to (`vault_logins::put`), and a line the vault already has is
//! left as it is there. The first call keeps nothing: it says what would come in and what not, and why.

use crate::api::Failure;
use crate::vault_logins;
use crate::App;
use i18n::Key;
use protocol::{NewVaultLogin, Person, VaultImport, VaultImportAdd, VaultImportReason, VaultImportResult, VaultImportSkip};
use sqlx::Row;
use std::collections::HashSet;

/// The most a file may hold; a larger one is refused rather than read in part.
const FILE_MAX: usize = 1024 * 1024;
const ROWS_MAX: usize = 5000;
const FIELD_MAX: usize = 500;

/// RFC 4180 rows: fields split by commas, a field in double quotes may hold commas, line breaks and doubled quotes. A
/// byte order mark and the line endings of any system are taken in stride; blank rows are dropped. Each row comes
/// with the file's line it starts on, counting from 1, so the person is pointed at the line they see in the file
/// whatever blank lines and line breaks in quotes come before it.
fn rows(text: &str) -> Vec<(u32, Vec<String>)> {
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut rows, mut row, mut field, mut quoted) = (vec![], vec![], String::new(), false);
    let (mut line, mut start) = (1u32, 1u32);
    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            match ch {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => {
                    // A line break kept in the field still starts a line of the file.
                    if ch == '\n' || (ch == '\r' && chars.peek() != Some(&'\n')) {
                        line = line.saturating_add(1);
                    }
                    field.push(ch);
                }
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\n' | '\r' => {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push((start, std::mem::take(&mut row)));
                line = line.saturating_add(1);
                start = line;
            }
            _ => field.push(ch),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push((start, row));
    }
    rows.retain(|(_, r)| r.iter().any(|f| !f.trim().is_empty()));
    rows
}

/// The names each column goes by in the files browsers and password managers write, tried in order; compared without
/// case, spaces, dashes or underscores.
const URL: &[&str] = &["url", "loginuri", "website", "loginurl", "origin", "originurl", "hostname", "uri"];
const USERNAME: &[&str] = &["username", "loginusername", "user", "login", "email", "emailaddress", "loginemail"];
const PASSWORD: &[&str] = &["password", "loginpassword", "pass"];
const TOTP: &[&str] = &["totp", "otpauth", "logintotp", "otp", "onetimepassword", "authenticator", "twofactorsecret"];
const KIND: &[&str] = &["type", "itemtype"];

fn norm(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').flat_map(char::to_lowercase).collect()
}

/// A sign-in read from the file, before the vault's own checks.
struct Read {
    line: u32,
    url: String,
    username: String,
    password: String,
    totp: Option<String>,
}

enum File {
    Logins(Vec<Read>, Vec<VaultImportSkip>),
    /// No column holds an address, or none a password.
    Unknown,
    TooMany,
}

fn read(text: &str) -> File {
    let rows = rows(text);
    let head: Vec<String> = rows.first().map(|(_, r)| r.iter().map(|h| norm(h)).collect()).unwrap_or_default();
    let find = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let (url, username, password, totp, kind) = (find(URL), find(USERNAME), find(PASSWORD), find(TOTP), find(KIND));
    // Some exports keep both: the username, and the address it was made with.
    let email = head.iter().position(|h| h == "email");
    let (Some(url), Some(password)) = (url, password) else { return File::Unknown };
    let body = rows.get(1..).unwrap_or_default();
    if body.len() > ROWS_MAX {
        return File::TooMany;
    }
    let (mut logins, mut skipped) = (vec![], vec![]);
    for (line, r) in body {
        let line = *line;
        let cell = |j: Option<usize>| j.and_then(|j| r.get(j)).map(|v| v.trim().to_owned()).unwrap_or_default();
        let site = cell(Some(url));
        let mut name = cell(username);
        if name.is_empty() {
            name = cell(email);
        }
        let skip = |reason| VaultImportSkip { line, site: site.clone(), username: name.clone(), reason };
        let k = cell(kind).to_lowercase();
        // Some managers call a site's login a "password" item.
        if !k.is_empty() && k != "login" && k != "password" {
            skipped.push(skip(VaultImportReason::NotLogin));
            continue;
        }
        let pass = r.get(password).cloned().unwrap_or_default();
        if pass.is_empty() {
            skipped.push(skip(VaultImportReason::NoPassword));
            continue;
        }
        let totp = Some(cell(totp)).filter(|t| !t.is_empty());
        logins.push(Read { line, url: site, username: name, password: pass, totp });
    }
    File::Logins(logins, skipped)
}

pub async fn run(app: &App, me: &Person, input: VaultImport) -> Result<VaultImportResult, Failure> {
    if input.csv.len() > FILE_MAX {
        return Err(crate::api::bad(Key::VaultImportTooMany));
    }
    let (logins, mut skipped) = match read(&input.csv) {
        File::Logins(l, s) => (l, s),
        File::Unknown => return Err(crate::api::bad(Key::VaultImportUnknown)),
        File::TooMany => return Err(crate::api::bad(Key::VaultImportTooMany)),
    };
    let private = crate::connections::private_allowed(app, &me.id);
    let have: HashSet<(String, String)> = sqlx::query("SELECT site, username FROM vault_logins WHERE owner = ?")
        .bind(&me.id)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .iter()
        .map(|r| (r.get("site"), r.get("username")))
        .collect();
    let (mut seen, mut add, mut keep, mut totp_dropped) = (HashSet::new(), vec![], vec![], 0);
    for l in logins {
        let site = vault_logins::site_of(&l.url, private).ok();
        let mut skip = |reason| skipped.push(VaultImportSkip { line: l.line, site: site.clone().unwrap_or_else(|| l.url.clone()), username: l.username.clone(), reason });
        let given = if l.url.contains("://") { l.url.clone() } else { format!("https://{}", l.url) };
        let https = url::Url::parse(&given).is_ok_and(|u| u.scheme() == "https" || u.host_str().is_some_and(vault_logins::is_loopback));
        let Some(site) = site.clone() else {
            skip(VaultImportReason::NoSite);
            continue;
        };
        let pair = (site.clone(), l.username.clone());
        if !https {
            skip(VaultImportReason::NotHttps);
        } else if l.username.is_empty() {
            skip(VaultImportReason::NoUsername);
        } else if [&l.username, &l.password].iter().any(|v| v.chars().count() > FIELD_MAX || v.chars().any(char::is_control)) {
            skip(VaultImportReason::TooLong);
        } else if seen.contains(&pair) {
            skip(VaultImportReason::Duplicate);
        } else if have.contains(&pair) {
            skip(VaultImportReason::Exists);
        } else {
            seen.insert(pair);
            let given = l.totp.is_some();
            let totp = l.totp.filter(|t| crate::totp::parse(t).is_ok());
            if totp.is_none() && given {
                totp_dropped += 1;
            }
            add.push(VaultImportAdd { line: l.line, site: site.clone(), username: l.username.clone(), has_totp: totp.is_some() });
            keep.push(NewVaultLogin { site, username: l.username, password: Some(l.password), totp, ..Default::default() });
        }
    }
    skipped.sort_by_key(|s| s.line);
    let mut saved = 0;
    if input.apply {
        for new in &keep {
            match vault_logins::put(app, &me.id, new, true).await {
                Ok(_) => saved += 1,
                Err(e) => tracing::warn!("an imported sign-in for {} was not kept: {e:?}", new.site),
            }
        }
    }
    Ok(VaultImportResult { add, skipped, totp_dropped, saved })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_field_keeps_its_commas_quotes_and_line_breaks() {
        let got = rows("\u{feff}name,url\r\n\"a, \"\"b\"\"\nc\",x\n\n,\nlast,y");
        let fields: Vec<_> = got.iter().map(|(_, r)| r.clone()).collect();
        assert_eq!(fields, vec![vec!["name", "url"], vec!["a, \"b\"\nc", "x"], vec!["last", "y"]]);
        // Each row is told by the line it starts on: past a line break in quotes and the blank and empty lines.
        assert_eq!(got.iter().map(|(l, _)| *l).collect::<Vec<_>>(), [1, 2, 6]);
    }

    #[test]
    fn the_columns_of_a_browser_or_a_password_manager_are_found_by_their_names() {
        // Chrome's export, and a manager's with an item type and an authenticator.
        let File::Logins(l, s) = read("name,url,username,password,note\ngh,https://github.com/login,ada,pw1,\n") else { panic!() };
        assert!(s.is_empty());
        assert_eq!((l[0].url.as_str(), l[0].username.as_str(), l[0].password.as_str()), ("https://github.com/login", "ada", "pw1"));
        let File::Logins(l, s) = read("Type,Login URI,Login Username,Login Password,Login TOTP\nlogin,x.com,ada,pw,JBSWY3DPEHPK3PXP\ncard,,,,\nlogin,y.com,ada,,\n") else { panic!() };
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].totp.as_deref(), Some("JBSWY3DPEHPK3PXP"));
        assert_eq!(s.iter().map(|s| (s.line, s.reason)).collect::<Vec<_>>(), [(3, VaultImportReason::NotLogin), (4, VaultImportReason::NoPassword)]);
        assert!(matches!(read("title,notes\na,b\n"), File::Unknown));
        // A manager whose logins are "password" items.
        let File::Logins(l, s) = read("type,url,username,password\npassword,z.com,ada,pw\nnote,,,\n") else { panic!() };
        assert_eq!((l.len(), s.len()), (1, 1));
    }

    #[test]
    fn a_line_left_out_is_named_by_the_line_it_is_on_in_the_file() {
        // A login with notes on three lines, a blank line, then a card.
        let File::Logins(l, s) = read("type,url,username,password,notes
login,x.com,ada,pw,\"one\r\ntwo\nthree\"\n\ncard,,,,\n") else { panic!() };
        assert_eq!(l.iter().map(|l| l.line).collect::<Vec<_>>(), [2]);
        assert_eq!(s.iter().map(|s| (s.line, s.reason)).collect::<Vec<_>>(), [(6, VaultImportReason::NotLogin)]);
    }
}
