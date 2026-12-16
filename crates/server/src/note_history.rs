//! What happened to a person's notes: each write, change and forget, with the text before and after and who did it
//! (the person, a bot in a chat, the review of a chat, or the weekly tidy-up). Bots change notes on their own, and a
//! tidy-up merges and forgets several at once, so the person can read what went and take it back.
//!
//! An entry is written in the same transaction as the change it records. Entries older than [`KEEP_MS`] go.

use crate::App;
use crate::api::{AppState, Failure};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use protocol::Person;
use crate::notes::{self, Scope};
use protocol::{NoteChange, NoteHistory};
use sqlx::{Row, SqliteConnection};

pub const KEEP_MS: i64 = 90 * 86_400_000;
/// The most entries listed at once, newest first.
const LISTED: i64 = 200;

/// One change to write down.
pub(crate) struct Entry<'a> {
    pub note: &'a str,
    pub owner: &'a str,
    pub bot: Option<&'a str>,
    pub action: &'a str,
    pub before: Option<&'a str>,
    pub after: Option<&'a str>,
    pub by: &'a str,
}

pub(crate) async fn record(conn: &mut SqliteConnection, e: Entry<'_>) -> sqlx::Result<()> {
    let now = crate::now_ms();
    sqlx::query("INSERT INTO note_history (id, note, owner, bot, action, before, after, by, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(crate::new_id())
        .bind(e.note)
        .bind(e.owner)
        .bind(e.bot)
        .bind(e.action)
        .bind(e.before)
        .bind(e.after)
        .bind(e.by)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM note_history WHERE owner = ? AND at < ?").bind(e.owner).bind(now - KEEP_MS).execute(&mut *conn).await?;
    Ok(())
}

/// The person's latest changes, each saying whether it can be taken back now: a forgotten note that is still gone, or
/// a write or change whose note still says what it said after it.
pub async fn list(app: &App, owner: &str) -> anyhow::Result<NoteHistory> {
    let rows = sqlx::query(
        "SELECT h.id, h.note, h.bot, h.action, h.before, h.after, h.by, h.at, n.text AS now
           FROM note_history h LEFT JOIN notes n ON n.id = h.note
          WHERE h.owner = ? ORDER BY h.at DESC, h.rowid DESC LIMIT ?",
    )
    .bind(owner)
    .bind(LISTED)
    .fetch_all(&app.hub.read)
    .await?;
    let changes = rows
        .iter()
        .map(|r| {
            let action: String = r.get("action");
            let after: Option<String> = r.get("after");
            let now: Option<String> = r.get("now");
            let restorable = match action.as_str() {
                "forget" => now.is_none(),
                _ => now.is_some() && now == after,
            };
            NoteChange {
                id: r.get("id"),
                note: r.get("note"),
                bot: r.get("bot"),
                action,
                before: r.get("before"),
                after,
                by: r.get("by"),
                at: r.get("at"),
                restorable,
            }
        })
        .collect();
    Ok(NoteHistory { changes })
}

/// Takes a change back: a forgotten note comes back, a changed one gets its words back, a written one is forgotten.
/// Returns the bot whose notes changed (none for the person's own) when the note is one always given, so the agents
/// that hold it are started again; an error the person reads when it cannot be taken back.
pub async fn restore(app: &App, owner: &str, id: &str) -> Result<Option<Option<String>>, notes::Error> {
    let row = sqlx::query("SELECT note, bot, action, before, after FROM note_history WHERE id = ? AND owner = ?")
        .bind(id)
        .bind(owner)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let Some(r) = row else { return Err(notes::Error::Refused(i18n::Key::NoSuchNote.into())) };
    let (note, bot, action): (String, Option<String>, String) = (r.get("note"), r.get("bot"), r.get("action"));
    let (before, after): (Option<String>, Option<String>) = (r.get("before"), r.get("after"));
    let now: Option<String> = sqlx::query_scalar("SELECT text FROM notes WHERE id = ? AND owner = ?").bind(&note).bind(owner).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    let gone = || notes::Error::Refused(i18n::Key::NoteChangedSince.into());
    let essential = match (action.as_str(), before) {
        ("forget", Some(text)) => {
            if now.is_some() {
                return Err(gone());
            }
            let scope = match bot.as_deref() {
                Some(b) => Scope::Bot(b),
                None => Scope::Person,
            };
            notes::bring_back(&app.hub, owner, scope, &note, &text).await?.essential
        }
        ("update", Some(text)) => {
            if now.is_none() || now != after {
                return Err(gone());
            }
            notes::update(&app.hub, &note, Some(&text), None, "person", None).await?.essential
        }
        ("write", _) => {
            if now.is_none() || now != after {
                return Err(gone());
            }
            notes::delete(&app.hub, &note, "person").await?.is_some_and(|n| n.essential)
        }
        _ => return Err(gone()),
    };
    app.memory_work.notes_changed();
    Ok(essential.then_some(bot))
}

pub(crate) async fn get_history(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<NoteHistory>, Failure> {
    Ok(Json(list(&app, &me.id).await?))
}

/// Takes a change to one of the person's notes back; the bots it reaches see it from their next turn.
pub(crate) async fn post_restore(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    restore(&app, &me.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
