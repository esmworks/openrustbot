//! What a bot needed to know during a task but could not find in its notes, or saw contradicted, and could not settle
//! itself: it leaves a flag, and the person answers it on Settings › Memory. The answer becomes a note the bot reads
//! from then on (for a note flagged as wrong, that note's new words); a flag nobody needs is dismissed.
//!
//! The same gap raised again while open is counted, so the person sees how often it came up. A turn may raise only a
//! few, and a bot only so many that wait, so a bot cannot fill the list.

use crate::App;
use crate::api::{AppState, Body, Failure, body};
use crate::mcp::{Caller, Tool};
use crate::notes::{self, Scope};
use anyhow::{Context, bail};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use protocol::{AnswerMemoryFlag, MemoryFlag, MemoryFlags, Person};
use serde_json::{Value, json};
use sqlx::Row;

pub const NAME: &str = "memory_flag";
pub const PER_TURN: i64 = 3;
pub const OPEN_PER_BOT: i64 = 20;
const ABOUT_CHARS: usize = 300;
const SEEN_CHARS: usize = 1000;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Leave a flag when you notice that something you need to know is missing from your notes, or that a note is \
                      wrong, and you do not know what is right; the person answers it later and the answer becomes a note. kind \
                      \"missing\": what you looked for is not there (look with memory_search first). kind \"wrong\": a note \
                      contradicts what you see now and you cannot tell which is right; give the note's id as note. about: what \
                      you were looking for, one sentence. seen: what you saw that contradicts the note. where: a page where the \
                      right answer may be found. When the person is in this chat and can answer, ask them instead; when you \
                      know what is right, change the note with memory_write.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["missing", "wrong"] },
                "about": { "type": "string", "description": "What you were looking for, at most 300 characters." },
                "seen": { "type": "string", "description": "What you saw that contradicts the note, at most 1000 characters." },
                "note": { "type": "string", "description": "The id of the note that may be wrong." },
                "where": { "type": "string", "description": "An http(s) address where the answer may be found." }
            },
            "required": ["kind", "about"]
        }),
    }
}

fn cut(text: &str, max: usize) -> String {
    let t = text.trim();
    match t.char_indices().nth(max) {
        Some((at, _)) => t[..at].to_owned(),
        None => t.to_owned(),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let kind = args["kind"].as_str().context("kind is needed")?;
    if !matches!(kind, "missing" | "wrong") {
        bail!("kind is missing or wrong, not {kind}");
    }
    let about = cut(args["about"].as_str().context("about is needed")?, ABOUT_CHARS);
    if about.is_empty() {
        bail!("about is needed");
    }
    let seen = args["seen"].as_str().map(|s| cut(s, SEEN_CHARS)).filter(|s| !s.is_empty());
    let source = match args["where"].as_str().map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => {
            let url = url::Url::parse(w).ok().filter(|u| matches!(u.scheme(), "http" | "https")).with_context(|| format!("{w} is not an http(s) address"))?;
            Some(url.to_string())
        }
        None => None,
    };
    let note = match args["note"].as_str().filter(|n| !n.is_empty()) {
        Some(id) => match notes::get(&app.hub.read, id).await? {
            Some((owner, n)) if notes::visible(&n, &owner, &caller.person, &caller.bot) => Some(id.to_owned()),
            _ => bail!("There is no note {id} here."),
        },
        None => None,
    };
    if kind == "wrong" && note.is_none() {
        bail!("A note flagged as wrong needs its id as note.");
    }
    let turn = app.hub.running_turn(&caller.chat).await;
    let now = crate::now_ms();
    let mut conn = app.hub.writer().await;
    let again: Option<String> = sqlx::query_scalar("SELECT id FROM memory_flags WHERE owner = ? AND bot = ? AND state = 'open' AND kind = ? AND lower(about) = lower(?) AND note IS ?")
        .bind(&caller.person)
        .bind(&caller.bot)
        .bind(kind)
        .bind(&about)
        .bind(&note)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some(id) = again {
        sqlx::query("UPDATE memory_flags SET times = times + 1, last_at = ?, seen = COALESCE(?, seen), source = COALESCE(?, source) WHERE id = ?")
            .bind(now)
            .bind(&seen)
            .bind(&source)
            .bind(&id)
            .execute(&mut *conn)
            .await?;
        return Ok("That gap was flagged already; it is counted again.".into());
    }
    if let Some(turn) = &turn {
        let here: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_flags WHERE turn = ?").bind(turn).fetch_one(&mut *conn).await?;
        if here >= PER_TURN {
            bail!("This turn has flagged {PER_TURN} gaps already; go on with what you know.");
        }
    }
    let open: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_flags WHERE bot = ? AND owner = ? AND state = 'open'").bind(&caller.bot).bind(&caller.person).fetch_one(&mut *conn).await?;
    if open >= OPEN_PER_BOT {
        bail!("{OPEN_PER_BOT} gaps wait for the person already; go on with what you know.");
    }
    sqlx::query(
        "INSERT INTO memory_flags (id, owner, bot, chat, turn, kind, about, seen, note, source, created_at, last_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(crate::new_id())
    .bind(&caller.person)
    .bind(&caller.bot)
    .bind(&caller.chat)
    .bind(&turn)
    .bind(kind)
    .bind(&about)
    .bind(&seen)
    .bind(&note)
    .bind(&source)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok("Flagged; the person sees it with their notes and answers it later. Go on with what you know.".into())
}

pub async fn open(app: &App, owner: &str) -> anyhow::Result<MemoryFlags> {
    let rows = sqlx::query(
        "SELECT f.id, f.bot, b.name, f.chat, f.kind, f.about, f.seen, f.note, n.text AS note_text, f.source, f.times, f.last_at
           FROM memory_flags f JOIN bots b ON b.id = f.bot LEFT JOIN notes n ON n.id = f.note
          WHERE f.owner = ? AND f.state = 'open' ORDER BY f.last_at DESC",
    )
    .bind(owner)
    .fetch_all(&app.hub.read)
    .await?;
    let flags = rows
        .iter()
        .map(|r| MemoryFlag {
            id: r.get("id"),
            bot: r.get("bot"),
            bot_name: r.get("name"),
            chat: r.get("chat"),
            kind: r.get("kind"),
            about: r.get("about"),
            seen: r.get("seen"),
            note: r.get("note"),
            note_text: r.get("note_text"),
            source: r.get("source"),
            times: r.get::<i64, _>("times") as u32,
            last_at: r.get("last_at"),
        })
        .collect();
    Ok(MemoryFlags { flags })
}

/// `GET /api/memory-flags`: the gaps the person's bots left open.
pub(crate) async fn get_flags(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<MemoryFlags>, Failure> {
    Ok(Json(open(&app, &me.id).await?))
}

async fn own_open(app: &App, owner: &str, id: &str) -> Result<(String, Option<String>), Failure> {
    let row: Option<(String, Option<String>)> = sqlx::query_as("SELECT bot, note FROM memory_flags WHERE id = ? AND owner = ? AND state = 'open'")
        .bind(id)
        .bind(owner)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    row.ok_or_else(gone)
}

/// `POST /api/memory-flags/{id}/answer`: the answer becomes a note about the bot's work, or the flagged note's words.
pub(crate) async fn post_answer(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<AnswerMemoryFlag>,
) -> Result<StatusCode, Failure> {
    let answer = body(b)?;
    let (bot, note) = own_open(&app, &me.id, &id).await?;
    let text = answer.text.trim();
    // Closed before the note is written, in one write that only an open flag passes: an answer sent twice at once
    // writes one note.
    if !close(&app, &id, "answered").await? {
        return Err(gone());
    }
    let written = match note {
        Some(n) if notes::get(&app.hub.read, &n).await?.is_some_and(|(owner, _)| owner == me.id) => {
            notes::update(&app.hub, &n, Some(text), None, "person", None).await.map(|_| ())
        }
        _ => notes::create(&app.hub, &me.id, Scope::Bot(&bot), text, false, "person", None).await.map(|_| ()),
    };
    if let Err(e) = written {
        // An answer that could not be kept (empty, too long) leaves the flag open to be answered again.
        reopen(&app, &id).await?;
        return Err(e.into());
    }
    app.memory_work.notes_changed();
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/memory-flags/{id}/dismiss`.
pub(crate) async fn post_dismiss(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    own_open(&app, &me.id, &id).await?;
    if !close(&app, &id, "dismissed").await? {
        return Err(gone());
    }
    Ok(StatusCode::NO_CONTENT)
}

fn gone() -> Failure {
    Failure(StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, i18n::Key::NoSuchNote.into())
}

/// Closes an open flag; whether it was open.
async fn close(app: &App, id: &str, state: &str) -> anyhow::Result<bool> {
    let mut conn = app.hub.writer().await;
    let done = sqlx::query("UPDATE memory_flags SET state = ?, last_at = ? WHERE id = ? AND state = 'open'").bind(state).bind(crate::now_ms()).bind(id).execute(&mut *conn).await?;
    Ok(done.rows_affected() > 0)
}

async fn reopen(app: &App, id: &str) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    sqlx::query("UPDATE memory_flags SET state = 'open' WHERE id = ? AND state = 'answered'").bind(id).execute(&mut *conn).await?;
    Ok(())
}
