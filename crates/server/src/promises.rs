//! What the person promised someone else, as their bots heard it in a chat or read it in the person's own messages
//! and mail: kept with whom it is for and, when said, by which day. The person sees the open ones on Today and closes
//! them there; a bot closes one it sees kept. A promise with a day wakes its bot that morning (a follow-up in the
//! same chat, at nine in the server's time zone) to remind the person.
//!
//! Only the person's own promises: what a bot itself must do later is a follow-up or a routine.

use crate::App;
use crate::api::{AppState, Failure};
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use protocol::{Person, Promise, Promises};
use serde_json::{Value, json};
use sqlx::Row;

pub const TRACK: &str = "promise_track";
pub const DONE: &str = "promise_done";
pub const OPEN_MAX: i64 = 200;
const WHAT_CHARS: usize = 300;
const TO_CHARS: usize = 120;
/// Past this long, a closed promise is forgotten.
const KEEP_MS: i64 = 90 * 86_400_000;

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: TRACK,
            description: "Keep a promise the person made to SOMEONE ELSE (not your own: for those, use a follow-up or a routine), \
                          when they say it in this chat or you see it in their own sent messages or mail. what: what was promised; \
                          to: to whom; due: the day it is due, YYYY-MM-DD, when one was said. The person sees open promises on \
                          Today; one with a day wakes you in this chat that morning to remind them.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "what": { "type": "string", "description": "What was promised, at most 300 characters." },
                    "to": { "type": "string", "description": "To whom, at most 120 characters." },
                    "due": { "type": "string", "description": "The day it is due, YYYY-MM-DD." }
                },
                "required": ["what", "to"]
            }),
        },
        Tool {
            name: DONE,
            description: "Close a promise the person kept (or one that no longer stands), by the id promise_track or today_read gave.",
            input_schema: json!({ "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }),
        },
    ]
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, TRACK | DONE)
}

fn cut(text: &str, max: usize) -> String {
    let t = text.trim();
    match t.char_indices().nth(max) {
        Some((at, _)) => t[..at].to_owned(),
        None => t.to_owned(),
    }
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        TRACK => track(app, caller, args).await,
        _ => {
            let id = args["id"].as_str().context("id is needed")?;
            if close(app, &caller.person, id, "done").await? { Ok(format!("Closed promise {id}.")) } else { bail!("There is no open promise {id} here.") }
        }
    }
}

async fn track(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let what = cut(args["what"].as_str().context("what is needed")?, WHAT_CHARS);
    let to = cut(args["to"].as_str().context("to is needed")?, TO_CHARS);
    if what.is_empty() || to.is_empty() {
        bail!("what and to are needed");
    }
    let hours = crate::person_hours::of(app, &caller.person).await?;
    let (zone, tz) = (&hours.zone, &hours.tz);
    let today = jiff::Timestamp::now().to_zoned_datetime(tz.clone()).date();
    let due = match args["due"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            let day: jiff::civil::Date = d.parse().with_context(|| format!("due is a day like 2026-12-31, not {d}"))?;
            if day < today {
                bail!("{d} is past; keep a promise that is still to be kept.");
            }
            Some(day)
        }
        None => None,
    };
    let mut conn = app.hub.writer().await;
    let same: Option<String> = sqlx::query_scalar("SELECT id FROM promises WHERE owner = ? AND state = 'open' AND lower(what) = lower(?) AND lower(to_whom) = lower(?)")
        .bind(&caller.person)
        .bind(&what)
        .bind(&to)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some(id) = same {
        return Ok(format!("That promise is kept already as {id}."));
    }
    let open: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM promises WHERE owner = ? AND state = 'open'").bind(&caller.person).fetch_one(&mut *conn).await?;
    if open >= OPEN_MAX {
        bail!("{OPEN_MAX} promises are open already; ask the person to close the kept ones on Today.");
    }
    let id = crate::new_id();
    let now = crate::now_ms();
    sqlx::query("INSERT INTO promises (id, owner, bot, chat, what, to_whom, due, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&caller.person)
        .bind(&caller.bot)
        .bind(&caller.chat)
        .bind(&what)
        .bind(&to)
        .bind(due.map(|d| d.to_string()))
        .bind(now)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM promises WHERE owner = ? AND state != 'open' AND closed_at < ?").bind(&caller.person).bind(now - KEEP_MS).execute(&mut *conn).await?;
    drop(conn);
    let Some(day) = due else { return Ok(format!("Kept promise {id}; the person sees it on Today.")) };
    // That morning, in the person's hours; one due today is brought up in a minute when the morning is past.
    let morning = crate::followups::parse_when(&day.to_string(), now, tz).unwrap_or(now);
    let at = hours.remind_at(morning, true, now).unwrap_or(now + 60_000);
    let note = format!(
        "Reminder for promise {id}: the person promised {to} \"{what}\", due {day}. Remind them, and close it with promise_done when they say it is kept."
    );
    let place = crate::followups::Place { owner: &caller.person, bot: &caller.bot, chat: &caller.chat };
    match crate::followups::add(app, place, &note, at, None, false).await {
        Ok(reminder) => {
            sqlx::query("UPDATE promises SET reminder = ? WHERE id = ?").bind(&reminder.id).bind(&id).execute(&mut *app.hub.writer().await).await?;
            let off = crate::followup_tools::off_note(app, &caller.person, false).await?;
            Ok(format!("Kept promise {id}; you will be woken in this chat on {day} (read in {zone}) to remind the person.{off}"))
        }
        Err(e) => Ok(format!("Kept promise {id}; no reminder could be set: {e}")),
    }
}

/// Moves the reminders still to come into the person's new hours.
pub(crate) async fn hours_changed(app: &App, person: &str, hours: &crate::person_hours::Hours) -> anyhow::Result<()> {
    let now = crate::now_ms();
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT reminder, due FROM promises WHERE owner = ? AND state = 'open' AND reminder IS NOT NULL AND due IS NOT NULL")
        .bind(person)
        .fetch_all(&app.hub.read)
        .await?;
    for (reminder, day) in rows {
        let Ok(morning) = crate::followups::parse_when(&day, now, &hours.tz) else { continue };
        if let Some(at) = hours.remind_at(morning, true, now) {
            crate::followups::put_at(app, &reminder, at).await?;
        }
    }
    Ok(())
}

/// Closes an open promise of `owner`'s, and drops its reminder; whether there was one.
async fn close(app: &App, owner: &str, id: &str, state: &str) -> anyhow::Result<bool> {
    let reminder: Option<Option<String>> = sqlx::query_scalar("SELECT reminder FROM promises WHERE id = ? AND owner = ? AND state = 'open'")
        .bind(id)
        .bind(owner)
        .fetch_optional(&app.hub.read)
        .await?;
    let Some(reminder) = reminder else { return Ok(false) };
    let done = sqlx::query("UPDATE promises SET state = ?, closed_at = ? WHERE id = ? AND state = 'open'")
        .bind(state)
        .bind(crate::now_ms())
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    if let Some(r) = reminder {
        crate::followups::drop_one(app, owner, None, &r).await?;
    }
    Ok(done.rows_affected() > 0)
}

pub async fn open(app: &App, owner: &str) -> anyhow::Result<Vec<Promise>> {
    let rows = sqlx::query(
        "SELECT id, bot, chat, what, to_whom, due, created_at FROM promises WHERE owner = ? AND state = 'open'
          ORDER BY due IS NULL, due, created_at",
    )
    .bind(owner)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Promise { id: r.get("id"), bot: r.get("bot"), chat: r.get("chat"), what: r.get("what"), to: r.get("to_whom"), due: r.get("due"), created_at: r.get("created_at") })
        .collect())
}

/// `GET /api/promises`.
pub(crate) async fn get_open(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Promises>, Failure> {
    Ok(Json(Promises { promises: open(&app, &me.id).await? }))
}

/// `POST /api/promises/{id}/done`: kept, or no longer standing.
pub(crate) async fn post_done(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if close(&app, &me.id, &id, "done").await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, i18n::Key::NoSuchNote.into()))
    }
}
