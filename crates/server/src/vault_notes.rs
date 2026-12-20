//! The person's notes on the cards and contact details in their vault ("when to use"), sealed like the rest of each
//! record: a note often holds details as private as the record (a door code, which card is for what), and a copy of the
//! database alone should not show it. Older servers kept the notes in plain text; those still read, and are sealed
//! when the server starts.

use crate::App;
use std::sync::Arc;

/// How a table binds what it seals to its row: the field, the row's id, its owner.
type Bound = fn(&str, &str, &str) -> Vec<u8>;

/// The vault's tables with a note, and how each binds what it seals to its row.
const TABLES: [(&str, Bound); 2] =
    [("contact_details", crate::contact_details::bound), ("payment_cards", crate::payment_cards::bound)];

/// The note of a row read with `note` and `typeof(note) AS note_kind`: sealed under `bound`, or in plain text as an
/// older server kept it.
pub(crate) fn open(app: &App, r: &sqlx::sqlite::SqliteRow, bound: &[u8]) -> Option<String> {
    use sqlx::Row;
    match r.get::<Option<String>, _>("note_kind").as_deref() {
        Some("blob") => r.get::<Option<Vec<u8>>, _>("note").and_then(|n| app.secrets.open(&n, bound)),
        Some("text") => r.get::<Option<String>, _>("note"),
        _ => None,
    }
}

/// Seals the notes an older server kept in plain text.
pub async fn seal_plain(app: Arc<App>) {
    for (table, bound) in TABLES {
        let plain: Vec<(String, String, String)> =
            match sqlx::query_as(&format!("SELECT id, owner, note FROM {table} WHERE typeof(note) = 'text'")).fetch_all(&app.hub.read).await {
                Ok(rows) => rows,
                Err(e) => {
                    tracing::warn!(table, "cannot read the notes to seal: {e:#}");
                    continue;
                }
            };
        for (id, owner, note) in plain {
            let sealed = app.secrets.seal(&note, &bound("note", &id, &owner));
            let mut w = app.hub.writer().await;
            // Only if still the plain note: one saved meanwhile is sealed already.
            let done = sqlx::query(&format!("UPDATE {table} SET note = ? WHERE id = ? AND typeof(note) = 'text'")).bind(sealed).bind(&id).execute(&mut *w).await;
            if let Err(e) = done {
                tracing::warn!(table, "cannot seal a note: {e:#}");
            }
        }
    }
}
