//! A person's contact details in the vault: what `browser_fill_contact` types into a form (a delivery address, a
//! sign-up) on a site the person agreed to. The parts, the agreed sites and the note are sealed, each bound to the row,
//! so a copy of the database alone shows none of them and none opens in another row.

use crate::api::Failure;
use crate::App;
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ContactDetails, ContactParts, ErrorCode, NewContactDetails, Person};
use sqlx::Row;

const LABEL_MAX: usize = 100;
const NOTE_MAX: usize = 500;
const NAME_MAX: usize = 200;
const EMAIL_MAX: usize = 320;
const PHONE_MAX: usize = 50;
const LINE_MAX: usize = 300;
const PLACE_MAX: usize = 100;
/// How many addresses, and numbers, a record keeps.
const MANY_MAX: usize = 10;

fn bound(field: &str, id: &str, owner: &str) -> Vec<u8> {
    format!("contact:{field}:{id}:{owner}").into_bytes()
}

const COLUMNS: &str = "id, owner, label, secret, sites, note, typeof(note) AS note_kind, created_at, last_used_at";

/// A row opened: a part that does not open for this row shows empty, and no site is taken as agreed to.
fn view(app: &App, r: &sqlx::sqlite::SqliteRow) -> ContactDetails {
    let (id, owner): (String, String) = (r.get("id"), r.get("owner"));
    let parts = app.secrets.open(&r.get::<Vec<u8>, _>("secret"), &bound("parts", &id, &owner)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let sites = r
        .get::<Option<Vec<u8>>, _>("sites")
        .and_then(|s| app.secrets.open(&s, &bound("sites", &id, &owner)))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // A note an older server kept in plain text reads as it is, until `seal_plain_notes` seals it.
    let note = match r.get::<Option<String>, _>("note_kind").as_deref() {
        Some("blob") => r.get::<Option<Vec<u8>>, _>("note").and_then(|n| app.secrets.open(&n, &bound("note", &id, &owner))),
        Some("text") => r.get::<Option<String>, _>("note"),
        _ => None,
    };
    ContactDetails { id, label: r.get("label"), parts, note, sites, created_at: r.get("created_at"), last_used_at: r.get("last_used_at") }
}

/// Seals the notes an older server kept in plain text: the note says when a record is used, often with details as
/// private as the parts (a door code), and a copy of the database alone should not show it.
pub async fn seal_plain_notes(app: std::sync::Arc<App>) {
    let plain: Vec<(String, String, String)> = match sqlx::query_as("SELECT id, owner, note FROM contact_details WHERE typeof(note) = 'text'").fetch_all(&app.hub.read).await {
        Ok(rows) => rows,
        Err(e) => return tracing::warn!("cannot read the contact notes to seal: {e:#}"),
    };
    for (id, owner, note) in plain {
        let sealed = app.secrets.seal(&note, &bound("note", &id, &owner));
        let mut w = app.hub.writer().await;
        // Only if still the plain note: one saved meanwhile is sealed already.
        if let Err(e) = sqlx::query("UPDATE contact_details SET note = ? WHERE id = ? AND typeof(note) = 'text'").bind(sealed).bind(&id).execute(&mut *w).await {
            tracing::warn!("cannot seal a contact note: {e:#}");
        }
    }
}

/// What a record is called to the person and the bot: its label, else the name in it.
pub fn name_of(c: &ContactDetails) -> String {
    if !c.label.is_empty() {
        return c.label.clone();
    }
    let name = [c.parts.given_name.as_str(), c.parts.family_name.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ");
    if name.is_empty() { c.parts.emails.first().cloned().unwrap_or_default() } else { name }
}

/// The parts trimmed, each list without blanks and repeats; `None` when one is too long or not what it should be.
fn clean(given: &ContactParts) -> Option<ContactParts> {
    let one = |v: &str, max: usize| {
        let v = v.trim();
        (v.chars().count() <= max && !v.chars().any(char::is_control)).then(|| v.to_owned())
    };
    let many = |list: &[String], max: usize, fold: fn(&str) -> String, fits: fn(&str) -> bool| {
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![];
        for v in list.iter().map(|v| v.trim()).filter(|v| !v.is_empty()) {
            if v.chars().count() > max || v.chars().any(char::is_control) || !fits(v) {
                return None;
            }
            if seen.insert(fold(v)) {
                out.push(v.to_owned());
            }
        }
        (out.len() <= MANY_MAX).then_some(out)
    };
    Some(ContactParts {
        given_name: one(&given.given_name, NAME_MAX)?,
        family_name: one(&given.family_name, NAME_MAX)?,
        emails: many(&given.emails, EMAIL_MAX, str::to_lowercase, |e| e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !e.contains(char::is_whitespace)))?,
        phones: many(&given.phones, PHONE_MAX, |p| p.chars().filter(char::is_ascii_digit).collect(), |p| p.chars().any(|c| c.is_ascii_digit()))?,
        organization: one(&given.organization, NAME_MAX)?,
        address1: one(&given.address1, LINE_MAX)?,
        address2: one(&given.address2, LINE_MAX)?,
        city: one(&given.city, PLACE_MAX)?,
        region: one(&given.region, PLACE_MAX)?,
        postal_code: one(&given.postal_code, PLACE_MAX)?,
        country: one(&given.country, PLACE_MAX)?,
    })
}

fn is_empty(p: &ContactParts) -> bool {
    p == &ContactParts::default()
}

async fn row(app: &App, owner: &str, id: &str) -> anyhow::Result<Option<ContactDetails>> {
    let r = sqlx::query(&format!("SELECT {COLUMNS} FROM contact_details WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&app.hub.read).await?;
    Ok(r.map(|r| view(app, &r)))
}

/// [`row`] read on the writer: a change worked out from it and written before the writer is let go meets no other
/// change in between, so an "always" given on a site and a site the person removed never write over each other.
async fn row_on(app: &App, w: &mut sqlx::SqliteConnection, owner: &str, id: &str) -> anyhow::Result<Option<ContactDetails>> {
    let r = sqlx::query(&format!("SELECT {COLUMNS} FROM contact_details WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&mut *w).await?;
    Ok(r.map(|r| view(app, &r)))
}

/// The person's records, oldest first, opened for the server's own use.
pub async fn of(app: &App, owner: &str) -> anyhow::Result<Vec<ContactDetails>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM contact_details WHERE owner = ? ORDER BY created_at")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(|r| view(app, r)).collect())
}

async fn put(app: &App, owner: &str, new: &NewContactDetails) -> Result<ContactDetails, Text> {
    let label = new.label.trim();
    if label.chars().count() > LABEL_MAX || label.chars().any(char::is_control) {
        return Err(Key::ContactLabel.into());
    }
    let parts = clean(&new.parts).ok_or(Key::ContactPart)?;
    if is_empty(&parts) {
        return Err(Key::ContactEmpty.into());
    }
    let note = new.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(NOTE_MAX).collect::<String>());
    let mut w = app.hub.writer().await;
    let before = match &new.id {
        Some(id) => match row_on(app, &mut w, owner, id).await {
            Ok(Some(c)) => Some(c),
            Ok(None) => return Err(Key::ContactNotFound.into()),
            Err(e) => return Err(internal(e)),
        },
        None => None,
    };
    let id = before.as_ref().map_or_else(|| uuid::Uuid::now_v7().to_string(), |c| c.id.clone());
    let sites: Vec<String> = before.as_ref().map(|c| c.sites.iter().filter(|s| !new.forget_sites.contains(s)).cloned().collect()).unwrap_or_default();
    let secret = app.secrets.seal(&serde_json::to_string(&parts).unwrap_or_default(), &bound("parts", &id, owner));
    let sealed_sites = app.secrets.seal(&serde_json::to_string(&sites).unwrap_or_default(), &bound("sites", &id, owner));
    let note = note.map(|n| app.secrets.seal(&n, &bound("note", &id, owner)));
    let now = crate::now_ms();
    let done = match before {
        Some(_) => sqlx::query("UPDATE contact_details SET label = ?, secret = ?, sites = ?, note = ? WHERE id = ? AND owner = ?")
            .bind(label)
            .bind(secret)
            .bind(sealed_sites)
            .bind(&note)
            .bind(&id)
            .bind(owner)
            .execute(&mut *w)
            .await,
        None => sqlx::query("INSERT INTO contact_details (id, owner, label, secret, sites, note, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(owner)
            .bind(label)
            .bind(secret)
            .bind(sealed_sites)
            .bind(&note)
            .bind(now)
            .execute(&mut *w)
            .await,
    };
    drop(w);
    done.map_err(|e| internal(e.into()))?;
    row(app, owner, &id).await.map_err(internal)?.ok_or_else(|| internal(anyhow::anyhow!("the record is gone")))
}

fn internal(e: anyhow::Error) -> Text {
    tracing::error!("cannot keep contact details: {e:#}");
    Key::Internal.into()
}

/// Lets a record be filled on `site` from now on without asking.
pub async fn allow_site(app: &App, owner: &str, id: &str, site: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    let Some(c) = row_on(app, &mut w, owner, id).await? else { return Ok(()) };
    let mut sites = c.sites;
    if !sites.iter().any(|s| s == site) {
        sites.push(site.to_owned());
        sites.sort();
    }
    let sealed = app.secrets.seal(&serde_json::to_string(&sites)?, &bound("sites", id, owner));
    sqlx::query("UPDATE contact_details SET sites = ? WHERE id = ? AND owner = ?").bind(sealed).bind(id).bind(owner).execute(&mut *w).await?;
    Ok(())
}

pub async fn used(app: &App, id: &str) {
    let mut w = app.hub.writer().await;
    if let Err(e) = sqlx::query("UPDATE contact_details SET last_used_at = ? WHERE id = ?").bind(crate::now_ms()).bind(id).execute(&mut *w).await {
        tracing::warn!("cannot note a use of contact details: {e}");
    }
}

// ---- The API --------------------------------------------------------------------------------------------------

pub async fn list(app: &App, me: &Person) -> Result<protocol::ContactList, Failure> {
    Ok(protocol::ContactList { contacts: of(app, &me.id).await? })
}

pub async fn save(app: &App, me: &Person, new: NewContactDetails) -> Result<ContactDetails, Failure> {
    put(app, &me.id, &new).await.map_err(crate::api::bad)
}

pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    let done = sqlx::query("DELETE FROM contact_details WHERE id = ? AND owner = ?").bind(id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::ContactNotFound.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_drop_blanks_and_repeats_and_a_wrong_part_is_refused() {
        let given = ContactParts {
            given_name: " Ada ".into(),
            emails: vec!["ada@example.com".into(), " ".into(), "ADA@example.com".into(), "work@example.org".into()],
            phones: vec!["+90 555 000 00 00".into(), "+905550000000".into()],
            ..Default::default()
        };
        let got = clean(&given).unwrap();
        assert_eq!(got.given_name, "Ada");
        assert_eq!(got.emails, ["ada@example.com", "work@example.org"]);
        assert_eq!(got.phones, ["+90 555 000 00 00"]);
        assert!(clean(&ContactParts { emails: vec!["not an address".into()], ..Default::default() }).is_none());
        assert!(clean(&ContactParts { phones: vec!["call me".into()], ..Default::default() }).is_none());
        assert!(is_empty(&clean(&ContactParts { city: "  ".into(), ..Default::default() }).unwrap()));
    }

    #[test]
    fn a_record_goes_by_its_label_else_its_name_else_its_email() {
        let mut c = ContactDetails { parts: ContactParts { given_name: "Ada".into(), family_name: "Lovelace".into(), emails: vec!["ada@example.com".into()], ..Default::default() }, ..Default::default() };
        assert_eq!(name_of(&c), "Ada Lovelace");
        c.label = "Ev".into();
        assert_eq!(name_of(&c), "Ev");
        c.label.clear();
        c.parts.given_name.clear();
        c.parts.family_name.clear();
        assert_eq!(name_of(&c), "ada@example.com");
    }
}
