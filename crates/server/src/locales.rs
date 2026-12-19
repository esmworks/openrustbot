//! The language each person's app speaks. It is kept in memory for every request that asks for it and written down
//! when it changes, so a bot still writes in it after a restart, before that app asks again.

use crate::App;
use std::collections::HashMap;
use std::sync::PoisonError;

/// The languages kept, as the server starts.
pub(crate) async fn load(hub: &crate::hub::Hub) -> anyhow::Result<HashMap<String, i18n::Locale>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT person, locale FROM person_locales").fetch_all(&hub.read).await?;
    Ok(rows.into_iter().filter_map(|(person, tag)| Some((person, i18n::Locale::from_tag(&tag)?))).collect())
}

/// A request from the person's app named its language (`Accept-Language`).
pub(crate) async fn heard(app: &App, person: &str, header: &str) {
    let locale = i18n::Locale::from_accept_language(header);
    let before = app.locales.lock().unwrap_or_else(PoisonError::into_inner).insert(person.to_owned(), locale);
    if before == Some(locale) {
        return;
    }
    let written = {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO person_locales (person, locale) VALUES (?, ?) ON CONFLICT (person) DO UPDATE SET locale = excluded.locale")
            .bind(person)
            .bind(locale.tag())
            .execute(&mut *w)
            .await
    };
    if let Err(e) = written {
        tracing::warn!("cannot keep a person's language: {e}");
        // The next request tries again.
        let mut all = app.locales.lock().unwrap_or_else(PoisonError::into_inner);
        match before {
            Some(l) => all.insert(person.to_owned(), l),
            None => all.remove(person),
        };
    }
}
