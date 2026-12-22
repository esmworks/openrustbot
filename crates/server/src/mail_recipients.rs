//! The addresses a person's bots may mail from the person's own Gmail or Outlook without a card, as the person lists them once in
//! the settings: whole addresses (`saadet@example.com`) or every address of one domain (`@example.com`, not its
//! subdomains).
//!
//! A card stands between a bot and sending mail because mail or a page the bot read can hold words written to make it
//! send. A routine's run has nobody to answer that card, so its mail could never go. The list lets it go to the
//! people the owner named, and only to them: words that steer the bot still reach no one else, as a mail with any
//! other recipient asks first.

use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::Json;
use axum::extract::State;
use i18n::{Key, Text};
use lettre::message::Mailbox;
use protocol::{MailSettings, Person};
use std::sync::Arc;

/// The most entries a bot keeps.
pub const MAX: usize = 50;

/// The person's list.
pub async fn of(app: &App, person: &str) -> anyhow::Result<Vec<String>> {
    let kept: Option<String> = sqlx::query_scalar("SELECT mail_recipients FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    Ok(kept.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default())
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<MailSettings>, Failure> {
    Ok(Json(MailSettings { recipients: of(&app, &me.id).await? }))
}

/// Keeps the person's whole list, and notes the change with the others of who may do what.
pub async fn put(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, b: Body<MailSettings>) -> Result<Json<MailSettings>, Failure> {
    let recipients = clean(&body(b)?.recipients).map_err(bad)?;
    keep(&app, &me.id, &recipients).await?;
    crate::access_log::record(&app, Some(&me), "mail.recipients", "mail", None, &["recipients".into()]).await;
    Ok(Json(MailSettings { recipients }))
}

async fn keep(app: &App, person: &str, recipients: &[String]) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE people SET mail_recipients = ? WHERE id = ?").bind(serde_json::to_string(recipients)?).bind(person).execute(&mut *w).await?;
    Ok(())
}

/// The list as kept: each entry checked, written in lower case, each once. An empty line is dropped.
pub fn clean(written: &[String]) -> Result<Vec<String>, Text> {
    let mut out: Vec<String> = Vec::new();
    for w in written {
        let entry = w.trim().to_lowercase();
        if entry.is_empty() {
            continue;
        }
        // `*` is a letter an address may hold, but written here it would be taken for "any": it is refused.
        let fine = !entry.contains('*') && match entry.strip_prefix('@') {
            Some(domain) => is_domain(domain),
            None => entry.parse::<lettre::Address>().is_ok_and(|a| is_domain(a.domain())),
        };
        if !fine {
            return Err(Text::with(Key::MailRecipientBad, [("entry", w.trim().chars().take(200).collect())]));
        }
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    if out.len() > MAX {
        return Err(Key::MailRecipientTooMany.into());
    }
    Ok(out)
}

/// A domain with a dot, of letters, digits and hyphens: no bare `@`, no `@com`, no address literal.
fn is_domain(domain: &str) -> bool {
    domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// Whether the list names `address`, itself or its domain.
pub fn covers(list: &[String], address: &lettre::Address) -> bool {
    let whole = AsRef::<str>::as_ref(address).to_lowercase();
    let domain = format!("@{}", address.domain().to_lowercase());
    list.iter().any(|e| *e == whole || *e == domain)
}

/// Whether the list names every one of `recipients`, and there is at least one.
pub fn covers_all(list: &[String], recipients: &[Mailbox]) -> bool {
    !recipients.is_empty() && recipients.iter().all(|m| covers(list, &m.email))
}

/// The recipients a header names (`To`, `Cc`, `Bcc` of a draft); none when it cannot be read, so a mail whose
/// recipients are not known is not let through.
pub fn read_header(value: &str) -> Option<Vec<Mailbox>> {
    value.parse::<lettre::message::Mailboxes>().ok().map(|m| m.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> Vec<String> {
        clean(&entries.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>()).unwrap()
    }

    fn mailbox(s: &str) -> Mailbox {
        s.parse().unwrap()
    }

    #[test]
    fn entries_are_kept_in_lower_case_once() {
        assert_eq!(list(&[" @Example.com ", "Ada@Example.com", "@example.com", ""]), ["@example.com", "ada@example.com"]);
    }

    #[test]
    fn a_bare_domain_or_a_wildcard_is_refused() {
        for bad in ["@", "@com", "*@example.com", "@*.example.com", "example.com", "@-example.com", "ada@[127.0.0.1]", "@exa mple.com"] {
            assert!(clean(&[bad.to_owned()]).is_err(), "{bad}");
        }
        assert!(clean(&vec!["@example.com".to_owned(); 1].into_iter().chain((0..MAX).map(|i| format!("a{i}@example.com"))).collect::<Vec<_>>()).is_err());
    }

    #[test]
    fn a_domain_covers_its_own_addresses_and_not_its_subdomains_or_lookalikes() {
        let l = list(&["@example.com", "ada@other.org"]);
        assert!(covers_all(&l, &[mailbox("Saadet <Saadet@EXAMPLE.com>"), mailbox("ada@other.org")]));
        for other in ["eve@mail.example.com", "eve@example.com.evil.net", "eve@notexample.com", "bob@other.org"] {
            assert!(!covers_all(&l, &[mailbox("ada@other.org"), mailbox(other)]), "{other}");
        }
        assert!(!covers_all(&l, &[]), "a mail to nobody is not let through");
    }

    #[test]
    fn a_header_that_cannot_be_read_names_no_one() {
        assert_eq!(read_header("Ada <ada@example.com>, bob@example.com").unwrap().len(), 2);
        assert!(read_header("not an address").is_none());
    }
}
