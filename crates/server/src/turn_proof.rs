//! What a turn did, put under its answer as one quiet line (`Part::Proof`), so the person sees what was done without
//! taking the bot's word for it. Only what the server saw goes in, never words of the bot or of a service:
//! - the files the turn left changed in the bot's folder, from the looks `turn_files` takes of a person's turn;
//! - the tasks the bot opened and the routines it made while the turn ran, from the server's own rows;
//! - mail that went, where it goes (`gmail`), not where it is asked for: the person may press Don't send;
//! - a change made through a connection, by a tool the service does not mark as only reading, that did not fail.
//!
//! A turn another turn of the same bot ran beside gets no files, tasks or routines, as what each did cannot be told
//! apart. Everything else is the turn's own, as the server saw each step of it.

use crate::App;
use crate::mcp::Caller;
use protocol::{Part, ProofItem, ProofKind};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The most things the line names; what does not fit is counted.
const MOST: usize = 6;
/// Turns whose steps are kept at most: one that never ended (the server's own trouble) does not keep its steps for ever.
const TURNS_KEPT: usize = 500;

/// What the server saw a running turn's steps do, by turn.
static SEEN: LazyLock<Mutex<HashMap<String, Vec<ProofItem>>>> = LazyLock::new(Default::default);

async fn saw(app: &App, chat: &str, item: ProofItem) {
    let Some(turn) = app.hub.running_turn(chat).await else { return };
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if seen.len() >= TURNS_KEPT && !seen.contains_key(&turn) {
        seen.clear();
    }
    let items = seen.entry(turn).or_default();
    if !items.contains(&item) {
        items.push(item);
    }
}

/// Mail went to `to`, sent by the chat's running turn.
pub async fn mail_sent(app: &App, chat: &str, to: &[impl ToString]) {
    let Some(first) = to.first() else { return };
    let text = match to.len() {
        1 => first.to_string(),
        n => format!("{} +{}", first.to_string(), n - 1),
    };
    saw(app, chat, ProofItem { kind: ProofKind::Mail, text }).await;
}

/// A connection's tool answered a call of the chat's running turn: kept when it changed something and did not fail.
/// Gmail's own tools are kept where the mail goes.
pub async fn connection_called(app: &App, caller: &Caller, slug: &str, tool: &str, result: &Value) {
    if result.get("isError").and_then(Value::as_bool) == Some(true) || app.hub.running_turn(&caller.chat).await.is_none() {
        return;
    }
    let Ok(rows) = crate::connections::of_person(app, &caller.person).await else { return };
    let Some(row) = rows.into_iter().find(|r| r.slug == slug) else { return };
    if row.catalog.as_deref() == Some(crate::connections::GMAIL) && crate::gmail::RUN_HERE.contains(&tool) {
        return;
    }
    if row.tools.iter().find(|t| t.name == tool).is_none_or(crate::connections::StoredTool::only_reads) {
        return;
    }
    saw(app, &caller.chat, ProofItem { kind: ProofKind::Action, text: format!("{} · {tool}", row.name) }).await;
}

/// As a turn ends: the bot's folder is looked at (`turn_files`), then what the turn did is put under its answer.
pub async fn turn_ended(app: &App, chat: &str) {
    let Some(turn) = app.hub.running_turn(chat).await else { return };
    crate::turn_files::ended(app, chat, &turn).await;
    let mut items = match gathered(app, chat, &turn).await {
        Ok(items) => items,
        Err(e) => {
            tracing::warn!(chat, "cannot tell what a turn did: {e:#}");
            Vec::new()
        }
    };
    if items.is_empty() {
        return;
    }
    let more = u32::try_from(items.len().saturating_sub(MOST)).unwrap_or(u32::MAX);
    items.truncate(MOST);
    if let Err(e) = app.hub.put_part(chat, Part::Proof { items, more, goal: None }).await {
        tracing::warn!(chat, "cannot put what a turn did under its answer: {e:#}");
    }
}

/// What `turn` did: what its steps did first, then the files it left, which may be many.
async fn gathered(app: &App, chat: &str, turn: &str) -> anyhow::Result<Vec<ProofItem>> {
    let mut items = SEEN.lock().unwrap_or_else(PoisonError::into_inner).remove(turn).unwrap_or_default();
    let Some((parts, started_at, bot)) = sqlx::query_as::<_, (String, i64, String)>("SELECT parts, started_at, bot FROM turns WHERE id = ?")
        .bind(turn)
        .fetch_optional(&app.hub.read)
        .await?
    else {
        return Ok(items);
    };
    let Some(person) = app.hub.chat(chat).await?.map(|c| c.owner) else { return Ok(items) };
    if !crate::turn_files::ran_beside(app, turn).await {
        let tasks: Vec<String> = sqlx::query_scalar("SELECT title FROM tasks WHERE owner = ? AND created_by_bot = ? AND created_at >= ? ORDER BY created_at")
            .bind(&person)
            .bind(&bot)
            .bind(started_at)
            .fetch_all(&app.hub.read)
            .await?;
        let routines: Vec<String> = sqlx::query_scalar("SELECT name FROM routines WHERE owner = ? AND bot = ? AND created_at >= ? ORDER BY created_at")
            .bind(&person)
            .bind(&bot)
            .bind(started_at)
            .fetch_all(&app.hub.read)
            .await?;
        // Tasks and routines first, in the order the steps went; mail and changes through a connection are already in.
        let made = tasks.into_iter().map(|text| ProofItem { kind: ProofKind::Task, text }).chain(routines.into_iter().map(|text| ProofItem { kind: ProofKind::Routine, text }));
        items.splice(0..0, made);
    }
    if let Some(files) = crate::turn_files::changed_by(app, turn).await {
        // A file the bot also sent in the chat shows there already.
        let parts: Vec<Part> = serde_json::from_str(&parts).unwrap_or_default();
        let sent: Vec<&str> = parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect();
        items.extend(files.into_iter().filter(|f| !sent.iter().any(|s| f.rsplit('/').next() == Some(*s))).map(|text| ProofItem { kind: ProofKind::File, text }));
    }
    Ok(items)
}
