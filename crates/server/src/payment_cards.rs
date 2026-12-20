//! A person's payment cards in the vault: what `browser_fill_card` types into a checkout page on a site the person
//! agreed to. The number, security code, name on the card, agreed sites and note are sealed, each bound to the row, so a
//! copy of the database alone shows none of them and none opens in another row.

use crate::App;
use crate::api::Failure;
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{CardBrand, CardProblem, CardProblemReason, ErrorCode, NewPaymentCard, PaymentCard, Person};
use serde::{Deserialize, Serialize};
use sqlx::Row;

const LABEL_MAX: usize = 100;
const NOTE_MAX: usize = 500;
const HOLDER_MAX: usize = 100;

pub(crate) fn bound(field: &str, id: &str, owner: &str) -> Vec<u8> {
    format!("payment-card:{field}:{id}:{owner}").into_bytes()
}

/// A card's sealed values; the server alone opens them, to type them into a checkout page.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Secret {
    pub number: String,
    #[serde(default)]
    pub cvc: Option<String>,
    #[serde(default)]
    pub holder: Option<String>,
}

/// A card opened for the server's own use: what shows of it, and what is typed.
pub struct Open {
    pub card: PaymentCard,
    pub secret: Secret,
}

const COLUMNS: &str = "id, owner, label, brand, last4, exp_month, exp_year, secret, has_cvc, sites, note, typeof(note) AS note_kind, problem, created_at, last_used_at";

fn brand_name(b: CardBrand) -> &'static str {
    match b {
        CardBrand::Visa => "visa",
        CardBrand::Mastercard => "mastercard",
        CardBrand::Amex => "amex",
        CardBrand::Troy => "troy",
        CardBrand::Discover => "discover",
        CardBrand::Other => "other",
    }
}

/// A row opened. A card whose values do not open for this row has none: it shows, and is never typed.
fn view(app: &App, r: &sqlx::sqlite::SqliteRow) -> Open {
    let (id, owner): (String, String) = (r.get("id"), r.get("owner"));
    let secret: Secret = app.secrets.open(&r.get::<Vec<u8>, _>("secret"), &bound("secret", &id, &owner)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let sites = r
        .get::<Option<Vec<u8>>, _>("sites")
        .and_then(|s| app.secrets.open(&s, &bound("sites", &id, &owner)))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let brand = serde_json::from_value(serde_json::Value::String(r.get("brand"))).unwrap_or_default();
    let note = crate::vault_notes::open(app, r, &bound("note", &id, &owner));
    let card = PaymentCard {
        id,
        label: r.get("label"),
        brand,
        last4: r.get("last4"),
        exp_month: r.get::<i64, _>("exp_month").try_into().unwrap_or_default(),
        exp_year: r.get::<i64, _>("exp_year").try_into().unwrap_or_default(),
        has_cvc: r.get("has_cvc"),
        holder: secret.holder.clone(),
        note,
        sites,
        problem: r.get::<Option<String>, _>("problem").and_then(|p| serde_json::from_str(&p).ok()),
        created_at: r.get("created_at"),
        last_used_at: r.get("last_used_at"),
    };
    Open { card, secret }
}

/// The digits of a card number as typed, spaces and dashes aside; `None` when it is not a card's number (13 to 19
/// digits passing the Luhn check).
pub fn number_of(given: &str) -> Option<String> {
    let digits: String = given.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    if !(13..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = u32::from(b - b'0');
            if i % 2 == 1 {
                let twice = d * 2;
                if twice > 9 { twice - 9 } else { twice }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10).then_some(digits)
}

/// The card's network, by the start of its number.
pub fn brand_of(number: &str) -> CardBrand {
    let lead = |n: usize| number.get(..n).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    match () {
        _ if number.starts_with('4') => CardBrand::Visa,
        _ if (51..=55).contains(&lead(2)) || (2221..=2720).contains(&lead(4)) => CardBrand::Mastercard,
        _ if matches!(lead(2), 34 | 37) => CardBrand::Amex,
        _ if lead(4) == 9792 => CardBrand::Troy,
        _ if lead(4) == 6011 || lead(2) == 65 || (644..=649).contains(&lead(3)) => CardBrand::Discover,
        _ => CardBrand::Other,
    }
}

/// A card as the bot and the person see it: its name, network and last four digits.
pub fn name_of(c: &PaymentCard) -> String {
    let brand = match c.brand {
        CardBrand::Visa => "Visa",
        CardBrand::Mastercard => "Mastercard",
        CardBrand::Amex => "American Express",
        CardBrand::Troy => "Troy",
        CardBrand::Discover => "Discover",
        CardBrand::Other => "Card",
    };
    if c.label.is_empty() { format!("{brand} •••• {}", c.last4) } else { format!("{} · {brand} •••• {}", c.label, c.last4) }
}

/// Whether the card's last month is over, in the server's year and month.
pub fn expired(c: &PaymentCard, (year, month): (u32, u32)) -> bool {
    c.exp_year < year || (c.exp_year == year && c.exp_month < month)
}

/// The year and month now, in UTC: a card is out of date a few hours apart from its own time zone at most.
pub fn this_month() -> (u32, u32) {
    let now = jiff::Timestamp::now().strftime("%Y %m").to_string();
    let mut it = now.split(' ').map(|p| p.parse().unwrap_or_default());
    (it.next().unwrap_or_default(), it.next().unwrap_or_default())
}

async fn row(app: &App, owner: &str, id: &str) -> anyhow::Result<Option<Open>> {
    let r = sqlx::query(&format!("SELECT {COLUMNS} FROM payment_cards WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&app.hub.read).await?;
    Ok(r.map(|r| view(app, &r)))
}

/// [`row`] read on the writer: a change worked out from it and written before the writer is let go meets no other
/// change in between, so an "always" given on a site and a site the person removed never write over each other.
async fn row_on(app: &App, w: &mut sqlx::SqliteConnection, owner: &str, id: &str) -> anyhow::Result<Option<Open>> {
    let r = sqlx::query(&format!("SELECT {COLUMNS} FROM payment_cards WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&mut *w).await?;
    Ok(r.map(|r| view(app, &r)))
}

/// The person's cards, oldest first, opened for the server's own use.
pub async fn of(app: &App, owner: &str) -> anyhow::Result<Vec<Open>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM payment_cards WHERE owner = ? ORDER BY created_at")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(|r| view(app, r)).collect())
}

/// A line of the person's words, trimmed; `None` when too long or not on one line.
fn line(v: &str, max: usize) -> Option<String> {
    let v = v.trim();
    (v.chars().count() <= max && !v.chars().any(char::is_control)).then(|| v.to_owned())
}

async fn put(app: &App, owner: &str, new: &NewPaymentCard) -> Result<PaymentCard, Text> {
    let label = line(&new.label, LABEL_MAX).ok_or(Key::PaymentCardLabel)?;
    // Given, the name replaces the one kept (empty drops it); left out, a change keeps it.
    let holder = match new.holder.as_deref() {
        Some(h) => Some(Some(line(h, HOLDER_MAX).ok_or(Key::PaymentCardHolder)?).filter(|h| !h.is_empty())),
        None => None,
    };
    let year = if new.exp_year < 100 { 2000 + new.exp_year } else { new.exp_year };
    if !(1..=12).contains(&new.exp_month) || !(2000..=2100).contains(&year) {
        return Err(Key::PaymentCardExpiry.into());
    }
    let cvc = new.cvc.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if cvc.is_some_and(|c| !(3..=4).contains(&c.len()) || !c.bytes().all(|b| b.is_ascii_digit())) {
        return Err(Key::PaymentCardCvc.into());
    }
    let note = new.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(NOTE_MAX).collect::<String>());
    let mut w = app.hub.writer().await;
    let before = match &new.id {
        Some(id) => match row_on(app, &mut w, owner, id).await {
            Ok(Some(c)) => Some(c),
            Ok(None) => return Err(Key::PaymentCardNotFound.into()),
            Err(e) => return Err(internal(e)),
        },
        None => None,
    };
    let (id, secret, sites, problem) = match &before {
        Some(b) => {
            let cvc = if new.remove_cvc { None } else { cvc.map(str::to_owned).or_else(|| b.secret.cvc.clone()) };
            let sites: Vec<String> = b.card.sites.iter().filter(|s| !new.forget_sites.contains(s)).cloned().collect();
            // A new expiry or the person's word clears a site's refusal.
            let moved = (b.card.exp_month, b.card.exp_year) != (new.exp_month, year);
            let problem = b.card.problem.clone().filter(|_| !new.clear_problem && !moved);
            let holder = holder.unwrap_or_else(|| b.secret.holder.clone());
            (b.card.id.clone(), Secret { number: b.secret.number.clone(), cvc, holder }, sites, problem)
        }
        None => {
            let number = number_of(&new.number).ok_or(Key::PaymentCardNumber)?;
            (uuid::Uuid::now_v7().to_string(), Secret { number, cvc: cvc.map(str::to_owned), holder: holder.flatten() }, vec![], None)
        }
    };
    let note = note.map(|n| app.secrets.seal(&n, &bound("note", &id, owner)));
    if secret.number.is_empty() {
        // The kept values did not open for this row: they are not sealed again under it.
        return Err(Key::PaymentCardNotFound.into());
    }
    let sealed = app.secrets.seal(&serde_json::to_string(&secret).unwrap_or_default(), &bound("secret", &id, owner));
    let sealed_sites = app.secrets.seal(&serde_json::to_string(&sites).unwrap_or_default(), &bound("sites", &id, owner));
    let brand = brand_name(brand_of(&secret.number));
    let last4 = secret.number[secret.number.len() - 4..].to_owned();
    let problem = problem.and_then(|p| serde_json::to_string(&p).ok());
    let done = match before {
        Some(_) => sqlx::query(
            "UPDATE payment_cards SET label = ?, exp_month = ?, exp_year = ?, secret = ?, has_cvc = ?, sites = ?, note = ?, problem = ? WHERE id = ? AND owner = ?",
        )
        .bind(&label)
        .bind(new.exp_month)
        .bind(year)
        .bind(sealed)
        .bind(secret.cvc.is_some())
        .bind(sealed_sites)
        .bind(&note)
        .bind(problem)
        .bind(&id)
        .bind(owner)
        .execute(&mut *w)
        .await,
        None => sqlx::query(
            "INSERT INTO payment_cards (id, owner, label, brand, last4, exp_month, exp_year, secret, has_cvc, sites, note, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(owner)
        .bind(&label)
        .bind(brand)
        .bind(&last4)
        .bind(new.exp_month)
        .bind(year)
        .bind(sealed)
        .bind(secret.cvc.is_some())
        .bind(sealed_sites)
        .bind(&note)
        .bind(crate::now_ms())
        .execute(&mut *w)
        .await,
    };
    drop(w);
    done.map_err(|e| internal(e.into()))?;
    let saved = row(app, owner, &id).await.map_err(internal)?.ok_or_else(|| internal(anyhow::anyhow!("the card is gone")))?;
    Ok(saved.card)
}

fn internal(e: anyhow::Error) -> Text {
    tracing::error!("cannot keep a payment card: {e:#}");
    Key::Internal.into()
}

/// Lets a card be filled on `site` from now on without asking.
pub async fn allow_site(app: &App, owner: &str, id: &str, site: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    let Some(c) = row_on(app, &mut w, owner, id).await? else { return Ok(()) };
    let mut sites = c.card.sites;
    if !sites.iter().any(|s| s == site) {
        sites.push(site.to_owned());
        sites.sort();
    }
    let sealed = app.secrets.seal(&serde_json::to_string(&sites)?, &bound("sites", id, owner));
    sqlx::query("UPDATE payment_cards SET sites = ? WHERE id = ? AND owner = ?").bind(sealed).bind(id).bind(owner).execute(&mut *w).await?;
    Ok(())
}

/// Marks a card a site turned down, so the person sees it in the vault and the bot names another next time. Another
/// mark replaces the first.
pub async fn flag(app: &App, owner: &str, id: &str, reason: CardProblemReason, site: &str) -> anyhow::Result<()> {
    let problem = serde_json::to_string(&CardProblem { reason, site: site.to_owned(), at: crate::now_ms() })?;
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE payment_cards SET problem = ? WHERE id = ? AND owner = ?").bind(problem).bind(id).bind(owner).execute(&mut *w).await?;
    Ok(())
}

pub async fn used(app: &App, id: &str) {
    let mut w = app.hub.writer().await;
    if let Err(e) = sqlx::query("UPDATE payment_cards SET last_used_at = ? WHERE id = ?").bind(crate::now_ms()).bind(id).execute(&mut *w).await {
        tracing::warn!("cannot note a use of a payment card: {e}");
    }
}

// ---- The API --------------------------------------------------------------------------------------------------

pub async fn list(app: &App, me: &Person) -> Result<protocol::PaymentCardList, Failure> {
    Ok(protocol::PaymentCardList { cards: of(app, &me.id).await?.into_iter().map(|o| o.card).collect() })
}

pub async fn save(app: &App, me: &Person, new: NewPaymentCard) -> Result<PaymentCard, Failure> {
    put(app, &me.id, &new).await.map_err(crate::api::bad)
}

pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    let done = sqlx::query("DELETE FROM payment_cards WHERE id = ? AND owner = ?").bind(id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::PaymentCardNotFound.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_passes_the_luhn_check_and_its_network_shows() {
        assert_eq!(number_of("4242 4242 4242 4242").as_deref(), Some("4242424242424242"));
        assert_eq!(number_of("3782-822463-10005").as_deref(), Some("378282246310005"));
        assert!(number_of("4242 4242 4242 4241").is_none());
        assert!(number_of("4242").is_none());
        assert!(number_of("4242x4242 4242 4242").is_none());
        assert_eq!(brand_of("4242424242424242"), CardBrand::Visa);
        assert_eq!(brand_of("5555555555554444"), CardBrand::Mastercard);
        assert_eq!(brand_of("2223003122003222"), CardBrand::Mastercard);
        assert_eq!(brand_of("378282246310005"), CardBrand::Amex);
        assert_eq!(brand_of("9792030000000000"), CardBrand::Troy);
        assert_eq!(brand_of("6011111111111117"), CardBrand::Discover);
        assert_eq!(brand_of("3530111333300000"), CardBrand::Other);
    }

    #[test]
    fn a_card_is_over_after_its_last_month() {
        let c = PaymentCard { exp_month: 3, exp_year: 2027, ..Default::default() };
        assert!(!expired(&c, (2027, 3)));
        assert!(expired(&c, (2027, 4)));
        assert!(expired(&c, (2028, 1)));
        assert!(!expired(&c, (2026, 12)));
    }

    #[test]
    fn a_card_goes_by_its_label_network_and_last_four() {
        let mut c = PaymentCard { brand: CardBrand::Visa, last4: "4242".into(), ..Default::default() };
        assert_eq!(name_of(&c), "Visa •••• 4242");
        c.label = "İş".into();
        assert_eq!(name_of(&c), "İş · Visa •••• 4242");
    }
}
