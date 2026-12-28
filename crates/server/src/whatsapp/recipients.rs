//! The numbers a routine's run may write to on WhatsApp without a card. A routine that sends a daily report to the
//! person's own number, or to a colleague, has nobody to press Send while it runs, so each message would wait as a
//! draft. The person lists those numbers on the routine's page; a run of that routine then sends to them by itself.
//!
//! The list is the person's alone: it is set only through this API with the person's own session, and no bot tool
//! reads or changes it, so a bot cannot widen what it may send. Only a person's direct number is listed, never a group
//! or a hidden id, and every number is kept as its digits with the country code, so it is matched however it was
//! written. A send still counts against the hour's limits of `drafts.rs`. An empty list changes nothing.

use super::chats;
use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use i18n::{Key, Text};
use protocol::{ErrorCode, Person, WHATSAPP_RECIPIENTS_MAX, WhatsAppRecipients};
use std::sync::Arc;

/// A person's direct number as kept, from however it was written; none for a group, a hidden id or no number.
pub fn number_of(given: &str) -> Option<String> {
    chats::address(given).filter(|n| !n.contains('@'))
}

/// The list of `routine`.
pub async fn list(app: &App, routine: &str) -> anyhow::Result<WhatsAppRecipients> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT link, number FROM routine_whatsapp_recipients WHERE routine = ? ORDER BY added_at, number").bind(routine).fetch_all(&app.hub.read).await?;
    let link = rows.first().map(|(l, _)| l.clone()).unwrap_or_default();
    Ok(WhatsAppRecipients { link, numbers: rows.into_iter().map(|(_, n)| n).collect() })
}

/// Whether a run of `routine` may write to `chat` from `link` without a card: the chat is a direct number on the list
/// the person set for that link. `chat` is compared as kept, so `+90 555 …` and `90555…` are one number, and so are the
/// two ways a Brazilian or Mexican line is written (`numbers.rs`).
pub async fn allows(app: &App, routine: &str, link: &str, chat: &str) -> anyhow::Result<bool> {
    let Some(number) = number_of(chat) else { return Ok(false) };
    let other = super::numbers::other_form(&number);
    let found: Option<i64> = sqlx::query_scalar("SELECT 1 FROM routine_whatsapp_recipients WHERE routine = ? AND link = ? AND number IN (?, ?) LIMIT 1")
        .bind(routine)
        .bind(link)
        .bind(number)
        .bind(other)
        .fetch_optional(&app.hub.read)
        .await?;
    Ok(found.is_some())
}

/// The person's routine `id`.
async fn own_routine(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    match crate::routines::get(app, id).await? {
        Some((owner, _)) if owner == me.id => Ok(()),
        _ => Err(Failure(axum::http::StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into())),
    }
}

fn refused() -> Failure {
    bad(Text::with(Key::WhatsappRecipients, [("max", WHATSAPP_RECIPIENTS_MAX.to_string())]))
}

/// The numbers given, each as kept and once, in the order given; refused when one is not a direct number or there are
/// too many.
fn numbers_of(given: &[String]) -> Result<Vec<String>, Failure> {
    let mut out: Vec<String> = Vec::new();
    for g in given.iter().filter(|g| !g.trim().is_empty()) {
        let n = number_of(g).ok_or_else(refused)?;
        if !out.contains(&n) {
            out.push(n);
        }
    }
    if out.len() > WHATSAPP_RECIPIENTS_MAX {
        return Err(refused());
    }
    Ok(out)
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, UrlPath(id): UrlPath<String>) -> Result<Json<WhatsAppRecipients>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(list(&app, &id).await?))
}

/// Replaces the list; an empty one takes every number off.
pub async fn put(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    UrlPath(id): UrlPath<String>,
    b: Body<WhatsAppRecipients>,
) -> Result<Json<WhatsAppRecipients>, Failure> {
    let given = body(b)?;
    own_routine(&app, &me, &id).await?;
    let numbers = numbers_of(&given.numbers)?;
    if !numbers.is_empty() {
        super::owned(&app, &me.id, &given.link).await?;
    }
    let now = crate::now_ms();
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
        sqlx::query("DELETE FROM routine_whatsapp_recipients WHERE routine = ?").bind(&id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        for (i, n) in numbers.iter().enumerate() {
            // Kept in the order given.
            let at = now + i64::try_from(i).unwrap_or(0);
            sqlx::query("INSERT INTO routine_whatsapp_recipients (routine, link, number, added_at) VALUES (?, ?, ?, ?)")
                .bind(&id)
                .bind(&given.link)
                .bind(n)
                .bind(at)
                .execute(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?;
        }
        tx.commit().await.map_err(anyhow::Error::from)?;
    }
    let fields = vec!["whatsappRecipients".to_owned()];
    if let Ok(Some((_, routine))) = crate::routines::get(&app, &id).await {
        crate::access_log::record(&app, Some(&me), "routine.changed", &routine.id, Some(&routine.name), &fields).await;
    }
    Ok(Json(list(&app, &id).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_kept_as_its_digits_and_a_group_or_hidden_id_is_not_a_number() {
        assert_eq!(number_of("+90 555 111 22 33").as_deref(), Some("905551112233"));
        assert_eq!(number_of("0090 (555) 111-22-33").as_deref(), Some("905551112233"));
        assert_eq!(number_of("905551112233@s.whatsapp.net").as_deref(), Some("905551112233"));
        assert_eq!(number_of("120363000000000001@g.us"), None);
        assert_eq!(number_of("123456789@lid"), None);
        assert_eq!(number_of("0555 111 22 33"), None);
    }

    #[test]
    fn numbers_are_kept_once_and_at_most_the_limit() {
        let given = vec!["+90 555 111 22 33".to_owned(), "905551112233".to_owned(), " ".to_owned()];
        assert_eq!(numbers_of(&given).ok(), Some(vec!["905551112233".to_owned()]));
        let many: Vec<String> = (0..=WHATSAPP_RECIPIENTS_MAX).map(|i| format!("90555{i:07}")).collect();
        assert!(numbers_of(&many).is_err());
        assert!(numbers_of(&many[..WHATSAPP_RECIPIENTS_MAX]).is_ok());
        assert!(numbers_of(&["120363000000000001@g.us".to_owned()]).is_err());
    }
}
