//! The notes these passes suggest, which wait for the bot's owner, and what they turned down. A note suggested to
//! replace another is good only while that one says what it said.

use super::{REFUSED_MAX, REFUSED_MS};
use crate::api::{AppState, Failure, bad};
use crate::notes::{self, Scope};
use crate::{App, new_id, now_ms};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{AcceptNoteSuggestion, ErrorCode, Note, NoteSource, NoteSuggestion, Person, ServerMsg, WorkSource};
use sqlx::Row;
use std::sync::Arc;

/// A note is one fact.
const NOTE_MAX: usize = 1_000;

/// Text as two are compared: folded, with spacing and a closing full stop not counted.
pub(super) fn same(text: &str) -> String {
    crate::search::fold(text).split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_owned()
}

/// A skill's text as one that was turned down is compared with a new one.
fn skill_text(description: &str, body: &str) -> String {
    format!("{description}\n{body}")
}

async fn refusals(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as("SELECT kind, about, text FROM lesson_refusals WHERE person = ? AND bot = ? AND at > ? ORDER BY at DESC LIMIT ?")
        .bind(person)
        .bind(bot)
        .bind(now_ms() - REFUSED_MS)
        .bind(REFUSED_MAX)
        .fetch_all(&app.hub.read)
        .await?)
}

/// What is not to be suggested again, a line each: what the person turned down or took out of the notes themselves, and
/// what waits for them.
pub(super) async fn unwanted(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<String>> {
    let mut out: Vec<String> = refusals(app, person, bot).await?.into_iter().map(|(kind, about, text)| if about.is_empty() { format!("{kind}: {text}") } else { format!("{kind} {about}: {text}") }).collect();
    let skills: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, description FROM (SELECT name, description, at FROM skill_refusals WHERE person = ?1 AND bot = ?2 AND at > ?3
           UNION ALL SELECT name, description, created_at FROM skill_suggestions WHERE person = ?1 AND bot = ?2) ORDER BY at DESC LIMIT ?4",
    )
    .bind(person)
    .bind(bot)
    .bind(now_ms() - REFUSED_MS)
    .bind(REFUSED_MAX)
    .fetch_all(&app.hub.read)
    .await?;
    out.extend(skills.into_iter().map(|(name, description)| format!("skill {name}: {description}")));
    out.extend(waiting(app, person, bot).await?.into_iter().chain(crate::memory_review::removed_by_person(app, person, bot).await?).map(|text| format!("note: {text}")));
    Ok(out)
}

async fn waiting(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT text FROM note_suggestions WHERE person = ? AND bot = ?").bind(person).bind(bot).fetch_all(&app.hub.read).await?)
}

/// Whether the person turned down this skill, or this new text for one the bot has.
pub(super) async fn skill_unwanted(app: &App, person: &str, bot: &str, name: &str, description: &str, body: &str, updates: bool) -> anyhow::Result<bool> {
    if updates {
        let text = same(&skill_text(description, body));
        return Ok(refusals(app, person, bot).await?.iter().any(|(kind, about, t)| kind == "skill" && about == name && same(t) == text));
    }
    let refused: Vec<(String, String)> =
        sqlx::query_as("SELECT name, description FROM skill_refusals WHERE person = ? AND bot = ? AND at > ?").bind(person).bind(bot).bind(now_ms() - REFUSED_MS).fetch_all(&app.hub.read).await?;
    Ok(refused.iter().any(|(n, _)| n == name) || crate::skill_shape::repeats(name, description, refused.iter().map(|(n, d)| (n.as_str(), d.as_str()))).is_some())
}

/// Keeps that the person did not want it, for as long as [`REFUSED_MS`].
async fn refuse(app: &App, person: &str, bot: &str, kind: &str, about: &str, text: &str) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    sqlx::query("INSERT OR REPLACE INTO lesson_refusals (person, bot, kind, about, text, at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(person)
        .bind(bot)
        .bind(kind)
        .bind(about)
        .bind(text)
        .bind(now_ms())
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "DELETE FROM lesson_refusals WHERE person = ?1 AND bot = ?2
           AND (at < ?3 OR rowid NOT IN (SELECT rowid FROM lesson_refusals WHERE person = ?1 AND bot = ?2 ORDER BY at DESC, rowid DESC LIMIT ?4))",
    )
    .bind(person)
    .bind(bot)
    .bind(now_ms() - REFUSED_MS)
    .bind(REFUSED_MAX)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A new text for a skill, suggested from work, that the person dismissed. A new skill turned down is kept by
/// `skill_suggestions` for whoever would propose it.
pub(crate) async fn skill_dismissed(app: &App, person: &str, bot: &str, name: &str, description: &str, body: &str) -> anyhow::Result<()> {
    refuse(app, person, bot, "skill", name, &skill_text(description, body)).await
}

/// Keeps a note for the person to read. The error says why it is none, for the log.
#[expect(clippy::too_many_arguments)]
pub(super) async fn propose(app: &App, person: &str, bot: &str, text: &str, replaces: Option<&str>, reason: &str, quote: &str, work: &str) -> anyhow::Result<()> {
    anyhow::ensure!(!text.is_empty() && text.chars().count() <= NOTE_MAX, "it is no note of one fact");
    anyhow::ensure!(!text.contains(crate::redact::MASK) && crate::redact::redact(text, &[]) == text, "it looks to hold a secret");
    let new = same(text);
    let notes = notes::list(&app.hub.read, person, Scope::Bot(bot)).await?.notes;
    anyhow::ensure!(!notes.iter().any(|n| same(&n.text) == new), "the bot has that note");
    let removed = crate::memory_review::removed_by_person(app, person, bot).await?;
    anyhow::ensure!(!removed.iter().any(|t| same(t) == new), "the person took it out");
    anyhow::ensure!(!refusals(app, person, bot).await?.iter().any(|(kind, _, t)| kind == "note" && same(t) == new), "the person dismissed it");
    anyhow::ensure!(!waiting(app, person, bot).await?.iter().any(|t| same(t) == new), "it waits already");
    let before = match replaces {
        Some(id) => Some(notes.iter().find(|n| n.id == id).ok_or_else(|| anyhow::anyhow!("the note it replaces is none of the bot's"))?.text.clone()),
        None => None,
    };
    sqlx::query("INSERT INTO note_suggestions (id, person, bot, text, note, before, reason, quote, work, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(new_id())
        .bind(person)
        .bind(bot)
        .bind(text)
        .bind(replaces)
        .bind(before)
        .bind(reason)
        .bind(quote)
        .bind(work)
        .bind(now_ms())
        .execute(&mut *app.hub.writer().await)
        .await?;
    announce(app, person).await;
    Ok(())
}

async fn announce(app: &App, person: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::NoteSuggestionsChanged { rev, person: person.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!("cannot tell clients about a suggested note: {e:#}"),
    }
}

/// Where a suggestion came from, as it was kept; its chat only while it is there.
pub(crate) async fn work_of(app: &App, kept: Option<&str>) -> anyhow::Result<Option<WorkSource>> {
    let Some(mut work) = kept.and_then(|w| serde_json::from_str::<WorkSource>(w).ok()) else { return Ok(None) };
    let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM chats WHERE id = ?)").bind(&work.chat).fetch_one(&app.hub.read).await?;
    if !there {
        (work.chat, work.message) = (None, None);
    }
    Ok(Some(work))
}

/// The notes suggested to the person for the bots that are theirs, the newest first.
pub(crate) async fn list(app: &App, person: &str) -> anyhow::Result<Vec<NoteSuggestion>> {
    open(app, person, None).await
}

async fn open(app: &App, person: &str, id: Option<&str>) -> anyhow::Result<Vec<NoteSuggestion>> {
    let rows = sqlx::query(
        "SELECT s.*, n.text AS now FROM note_suggestions s JOIN bots b ON b.id = s.bot AND b.owner = s.person
           LEFT JOIN notes n ON n.id = s.note AND n.owner = s.person AND n.bot = s.bot
          WHERE s.person = ?1 AND (?2 IS NULL OR s.id = ?2) ORDER BY s.created_at DESC, s.rowid DESC",
    )
    .bind(person)
    .bind(id)
    .fetch_all(&app.hub.read)
    .await?;
    let mut out = vec![];
    for r in &rows {
        let note: Option<String> = r.get("note");
        let before: Option<String> = r.get("before");
        out.push(NoteSuggestion {
            stale: note.is_some() && r.get::<Option<String>, _>("now") != before,
            id: r.get("id"),
            bot: r.get("bot"),
            text: r.get("text"),
            note,
            before,
            reason: r.get("reason"),
            work: work_of(app, r.get("work")).await?.unwrap_or_default(),
            quote: r.get("quote"),
            created_at: r.get("created_at"),
        });
    }
    Ok(out)
}

async fn one(app: &App, person: &str, id: &str) -> Result<NoteSuggestion, Failure> {
    open(app, person, Some(id)).await?.pop().ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchNoteSuggestion.into()))
}

/// Takes it out of the list; whether it was there.
async fn close(app: &App, person: &str, id: &str) -> anyhow::Result<bool> {
    let gone = sqlx::query("DELETE FROM note_suggestions WHERE id = ? AND person = ?").bind(id).bind(person).execute(&mut *app.hub.writer().await).await?.rows_affected() > 0;
    if gone {
        announce(app, person).await;
    }
    Ok(gone)
}

async fn get(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<NoteSuggestion>>, Failure> {
    Ok(Json(list(&app, &me.id).await?))
}

/// The body may be empty, which keeps the note as it was suggested.
async fn accept(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>, given: axum::body::Bytes) -> Result<Json<Note>, Failure> {
    let edit: AcceptNoteSuggestion =
        if given.iter().all(u8::is_ascii_whitespace) { Default::default() } else { serde_json::from_slice(&given).map_err(|e| bad(Text::Raw(e.to_string())))? };
    let found = one(&app, &me.id, &id).await?;
    if found.stale {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::NoteSuggestionStale.into()));
    }
    let text = edit.text.as_deref().unwrap_or(&found.text).trim();
    // The person's own words are theirs; the bot's stay the bot's, which a later review may keep up to date.
    let origin = if text == found.text { "bot" } else { "person" };
    let note = match &found.note {
        Some(note) => notes::update(&app.hub, note, Some(text), None, origin, None).await?,
        None => notes::create(&app.hub, &me.id, Scope::Bot(&found.bot), text, false, origin, None).await?.0,
    };
    if let WorkSource { chat: Some(chat), message: Some(message), at, .. } = found.work {
        notes::set_source(&app.hub, &note.id, &NoteSource { chat, message, at }).await?;
    }
    close(&app, &me.id, &id).await?;
    app.memory_work.notes_changed();
    let note = notes::get(&app.hub.read, &note.id).await?.map_or(note, |(_, n)| n);
    Ok(Json(note))
}

async fn dismiss(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let found = one(&app, &me.id, &id).await?;
    refuse(&app, &me.id, &found.bot, "note", "", &found.text).await?;
    close(&app, &me.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn routes() -> axum::Router<Arc<App>> {
    use axum::routing::{get as read, post};
    axum::Router::new()
        .route("/api/note-suggestions", read(get))
        .route("/api/note-suggestions/{id}/accept", post(accept))
        .route("/api/note-suggestions/{id}/dismiss", post(dismiss))
}
