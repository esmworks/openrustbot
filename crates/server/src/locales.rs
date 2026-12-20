//! The language each person's app speaks. It is kept in memory for every request that asks for it and written down
//! when it changes, so a bot still writes in it after a restart, before that app asks again.
//!
//! The write happens off the request: it waits on the database's one writer, and a person whose phone and browser ask
//! in two languages changes it back and forth with nearly every request. One write per person runs at a time and
//! writes the language asked for last, so a burst of changes costs one write, and an older language never lands after
//! a newer one.

use crate::App;
use i18n::Locale;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// The languages kept, as the server starts.
pub(crate) async fn load(hub: &crate::hub::Hub) -> anyhow::Result<HashMap<String, Locale>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT person, locale FROM person_locales").fetch_all(&hub.read).await?;
    Ok(rows.into_iter().filter_map(|(person, tag)| Some((person, Locale::from_tag(&tag)?))).collect())
}

/// What is written down, and whose write is under way.
#[derive(Default)]
pub(crate) struct Writes(Mutex<WriteState>);

#[derive(Default)]
struct WriteState {
    saved: HashMap<String, Locale>,
    writing: HashSet<String>,
}

impl Writes {
    /// Starts from the languages `load` read, which are written down already.
    pub(crate) fn new(saved: HashMap<String, Locale>) -> Self {
        Writes(Mutex::new(WriteState { saved, writing: HashSet::new() }))
    }

    /// Whether a write for `person` has to start: their language is not the one written down, and no write of theirs
    /// runs (that one writes the latest language before it ends).
    fn start(&self, person: &str, locale: Locale) -> bool {
        let mut s = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if s.saved.get(person) == Some(&locale) || s.writing.contains(person) {
            return false;
        }
        s.writing.insert(person.to_owned())
    }

    /// The language to write next for `person`, or none when the one written down is the latest, which ends the
    /// write. Asked under the same lock `start` takes, so a language asked for meanwhile either is seen here or starts
    /// a write of its own.
    fn next(&self, app: &App, person: &str) -> Option<Locale> {
        let mut s = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let asked = app.known_locale_of(person);
        match asked {
            Some(l) if s.saved.get(person) != Some(&l) => Some(l),
            _ => {
                s.writing.remove(person);
                None
            }
        }
    }

    fn saved_as(&self, person: &str, locale: Locale) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).saved.insert(person.to_owned(), locale);
    }

    /// The write failed: the next request that names the language tries again.
    fn give_up(&self, person: &str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).writing.remove(person);
    }

    fn unsaved(&self, app: &App) -> Vec<(String, Locale)> {
        let asked: Vec<(String, Locale)> =
            app.locales.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(p, l)| (p.clone(), *l)).collect();
        let s = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.into_iter().filter(|(p, l)| s.saved.get(p) != Some(l)).collect()
    }
}

/// A request from the person's app named its language (`Accept-Language`). Returns at once; the language is written
/// down in the background.
pub(crate) fn heard(app: &Arc<App>, person: &str, header: &str) {
    let locale = Locale::from_accept_language(header);
    app.locales.lock().unwrap_or_else(PoisonError::into_inner).insert(person.to_owned(), locale);
    if app.locale_writes.start(person, locale) {
        tokio::spawn(keep(app.clone(), person.to_owned()));
    }
}

/// Writes `person`'s language until the one written down is the latest asked for.
async fn keep(app: Arc<App>, person: String) {
    loop {
        // The language is read while the writer is held, so `flush` and this write see one order.
        let mut w = app.hub.writer().await;
        let Some(locale) = app.locale_writes.next(&app, &person) else { return };
        if let Err(e) = upsert(&mut w, &person, locale).await {
            drop(w);
            tracing::warn!("cannot keep a person's language: {e}");
            app.locale_writes.give_up(&person);
            return;
        }
        drop(w);
        app.locale_writes.saved_as(&person, locale);
    }
}

/// Writes down every language not written yet, as the server stops, so a write still under way is not lost.
pub(crate) async fn flush(app: &App) {
    let mut w = app.hub.writer().await;
    for (person, locale) in app.locale_writes.unsaved(app) {
        match upsert(&mut w, &person, locale).await {
            Ok(()) => app.locale_writes.saved_as(&person, locale),
            Err(e) => tracing::warn!("cannot keep a person's language: {e}"),
        }
    }
}

async fn upsert(conn: &mut sqlx::SqliteConnection, person: &str, locale: Locale) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO person_locales (person, locale) VALUES (?, ?) ON CONFLICT (person) DO UPDATE SET locale = excluded.locale")
        .bind(person)
        .bind(locale.tag())
        .execute(conn)
        .await
        .map(|_| ())
}
