//! What a key with the `read` scope looks at: the person's tasks, routines and chats, as short JSON. Lists hold no
//! more than [`LIST_MAX`] entries and texts are cut, saying so; a transcript holds only what a person and a bot said to
//! each other, never thoughts, steps, cards or the prompt of a run. Chats others write or read in are not there at all.

use super::{Call, about_bot, cut, put, refused};
use crate::tools::iso;
use protocol::{Author, Chat, Part, Routine, ServerMsg, Task, TaskStatus};
use serde_json::{Value, json};
use sqlx::Row;

/// The most entries of a list, and how many when none is asked.
const LIST_MAX: u64 = 100;
const LIST: u64 = 50;
const DESCRIPTION_MAX: usize = 4_000;
const COMMENTS: usize = 20;
const COMMENT_MAX: usize = 2_000;
const REASON_MAX: usize = 400;
const RUNS: i64 = 10;
/// The most messages of a transcript, the most characters of one and of all together.
const MESSAGES_MAX: u64 = 50;
const MESSAGES: u64 = 20;
const MESSAGE_MAX: usize = 4_000;
const TRANSCRIPT_MAX: usize = 20_000;

fn limit(args: &Value, most: u64, usual: u64) -> usize {
    args["limit"].as_u64().unwrap_or(usual).clamp(1, most) as usize
}

fn task_line(t: &Task, bots: &[protocol::Bot]) -> Value {
    json!({
        "id": t.id, "number": t.number, "title": t.title, "status": t.status.as_str(), "priority": t.priority.as_str(),
        "bot": t.bot.as_deref().map(|b| about_bot(bots, b)), "labels": t.labels, "needs": t.needs, "parent": t.parent, "updated": iso(t.updated_at),
    })
}

pub(super) async fn tasks_list(c: &mut Call<'_>) -> Result<Value, String> {
    let status = match c.text("status") {
        Some(s) => match TaskStatus::parse(s) {
            TaskStatus::Unknown => return Err(format!("There is no status {s}; there are {}.", TaskStatus::ALL.map(TaskStatus::as_str).join(", "))),
            known => Some(known),
        },
        None => None,
    };
    let bots = c.bots().await?;
    let bot = match c.text("bot") {
        Some(named) => Some(super::named_bot(&bots, named)?.id.clone()),
        None => None,
    };
    let before = c.args["before"].as_u64();
    let most = limit(c.args, LIST_MAX, LIST);
    let all = crate::tasks::list(c.app, &c.me.id).await.map_err(refused)?;
    let mut found = all.iter().filter(|t| status.is_none_or(|s| t.status == s) && bot.as_ref().is_none_or(|b| t.bot.as_ref() == Some(b)) && before.is_none_or(|n| u64::from(t.number) < n));
    let shown: Vec<&Task> = found.by_ref().take(most).collect();
    let older = if found.next().is_some() { shown.last().map(|t| t.number) } else { None };
    Ok(json!({ "tasks": shown.iter().map(|t| task_line(t, &bots)).collect::<Vec<_>>(), "olderBefore": older }))
}

/// A task as `task_get`, `task_create`, `task_comment` and `task_wait` give it.
pub(super) async fn task(c: &Call<'_>, t: &Task) -> Result<Value, String> {
    let bots = c.bots().await?;
    let mut out = task_line(t, &bots);
    let from = t.comments.len().saturating_sub(COMMENTS);
    let comments: Vec<Value> = t
        .comments
        .iter()
        .skip(from)
        .map(|m| json!({ "by": m.bot.as_deref().map_or_else(|| "person".to_owned(), |b| bots.iter().find(|x| x.id == b).map_or_else(|| "bot".to_owned(), |x| x.name.clone())), "at": iso(m.created_at), "text": cut(&m.text, COMMENT_MAX) }))
        .collect();
    put(&mut out, "description", json!(cut(&t.description, DESCRIPTION_MAX)));
    put(&mut out, "comments", json!(comments));
    if from > 0 {
        put(&mut out, "olderComments", json!(from));
    }
    Ok(out)
}

fn routine_line(r: &Routine, bots: &[protocol::Bot]) -> Value {
    json!({
        "id": r.id, "name": r.name, "bot": about_bot(bots, &r.bot), "schedule": crate::schedule::describe(&r.schedule), "timezone": r.timezone,
        "enabled": r.enabled, "lastRun": r.last_run_at.map(iso), "nextRun": r.next_run_at.map(iso),
    })
}

pub(super) async fn routines_list(c: &mut Call<'_>) -> Result<Value, String> {
    let bots = c.bots().await?;
    let mut all = c.routines().await?;
    if let Some(named) = c.text("bot") {
        let bot = super::named_bot(&bots, named)?;
        all.retain(|r| r.bot == bot.id);
    }
    let more = all.len().saturating_sub(LIST_MAX as usize);
    let shown: Vec<Value> = all.iter().take(LIST_MAX as usize).map(|r| routine_line(r, &bots)).collect();
    Ok(json!({ "routines": shown, "notShown": more }))
}

pub(super) fn run(r: &protocol::RoutineRun) -> Value {
    json!({
        "run": r.id, "status": crate::routine_records::status_name(r.status), "started": iso(r.started_at), "ended": r.ended_at.map(iso),
        "reason": r.reason.as_deref().map(|why| cut(why, REASON_MAX)),
    })
}

pub(super) async fn routine_get(c: &mut Call<'_>) -> Result<Value, String> {
    let r = c.routine().await?;
    let bots = c.bots().await?;
    let runs = crate::routines::runs(c.app, &r.id, RUNS).await.map_err(refused)?;
    let mut out = routine_line(&r, &bots);
    put(&mut out, "inputs", json!(r.settings.inputs.iter().map(|i| &i.name).collect::<Vec<_>>()));
    put(&mut out, "waiting", json!(crate::routine_queue::waiting(c.app, &r.id).await));
    put(&mut out, "runs", json!(runs.iter().map(run).collect::<Vec<_>>()));
    Ok(out)
}

/// The person's own chats: not a group's, not one a guest of a bot writes in or others read, and not one bots write to
/// each other in.
async fn own_chats(c: &Call<'_>) -> Result<Vec<Chat>, String> {
    let guests: Vec<String> = sqlx::query_scalar("SELECT chat FROM guest_chats").fetch_all(&c.app.hub.read).await.map_err(|e| refused(e.into()))?;
    let mut all = c.app.hub.chats(&c.me.id).await.map_err(refused)?;
    let mine: std::collections::HashSet<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND group_chat = 0")
        .bind(&c.me.id)
        .fetch_all(&c.app.hub.read)
        .await
        .map_err(|e| refused(e.into()))?
        .into_iter()
        .collect();
    let of_guest = |x: &Chat| guests.iter().any(|g| *g == x.id || Some(g) == x.thread_of.as_ref());
    // Whom a chat is open to stands on the chat itself; its threads are as open as it is.
    let mut shared = std::collections::HashSet::new();
    for x in &all {
        if c.app.hub.read_together(&x.id).await {
            shared.insert(x.id.clone());
        }
    }
    let groups: std::collections::HashSet<String> = all.iter().filter(|x| x.group.is_some()).map(|x| x.id.clone()).collect();
    all.retain(|x| {
        let root = x.thread_of.as_ref().unwrap_or(&x.id);
        mine.contains(&x.id) && !of_guest(x) && x.group.is_none() && x.from_bot.is_none() && !shared.contains(root) && !groups.contains(root)
    });
    Ok(all)
}

pub(super) async fn chats_list(c: &mut Call<'_>) -> Result<Value, String> {
    let bots = c.bots().await?;
    let bot = match c.text("bot") {
        Some(named) => Some(super::named_bot(&bots, named)?.id.clone()),
        None => None,
    };
    let archived = c.args["archived"].as_bool().unwrap_or(false);
    let most = limit(c.args, LIST_MAX, LIST);
    let mut all = own_chats(c).await?;
    all.retain(|x| x.archived == archived && bot.as_ref().is_none_or(|b| x.bot == *b));
    let more = all.len().saturating_sub(most);
    let shown: Vec<Value> = all
        .iter()
        .rev()
        .take(most)
        .map(|x| json!({ "id": x.id, "title": x.title, "bot": about_bot(&bots, &x.bot), "running": x.running_turn.is_some(), "task": x.task, "routine": x.routine, "threadOf": x.thread_of }))
        .collect();
    Ok(json!({ "chats": shown, "notShown": more }))
}

pub(super) async fn chat_read(c: &mut Call<'_>) -> Result<Value, String> {
    let id = c.text("chat").ok_or("chat is needed: an id from chats_list")?.to_owned();
    let gone = || format!("There is no chat {id}; chats_list shows them.");
    let chat = own_chats(c).await?.into_iter().find(|x| x.id == id).ok_or_else(gone)?;
    c.target = Some(id.clone());
    let (before, after) = (c.text("before"), c.text("after"));
    if before.is_some() && after.is_some() {
        return Err("Give before or after, not both.".into());
    }
    let cursor = match before.or(after) {
        Some(m) => Some(
            sqlx::query_as::<_, (i64, i64)>("SELECT created_at, rowid FROM messages WHERE id = ? AND chat = ?")
                .bind(m)
                .bind(&id)
                .fetch_optional(&c.app.hub.read)
                .await
                .map_err(|e| refused(e.into()))?
                .ok_or_else(|| format!("The chat has no message {m}; use an id shown by this tool."))?,
        ),
        None => None,
    };
    let (compare, order) = if after.is_some() { (">", "ASC") } else { ("<", "DESC") };
    let most = limit(c.args, MESSAGES_MAX, MESSAGES);
    let sql = format!(
        "SELECT e.payload, m.client_nonce FROM messages m JOIN events e ON e.rev = m.rev
         WHERE m.chat = ?1 AND m.author_kind IN ('person', 'bot') AND (?2 IS NULL OR (m.created_at, m.rowid) {compare} (?2, ?3))
         ORDER BY m.created_at {order}, m.rowid {order}"
    );
    use futures_util::TryStreamExt;
    let (at, row) = cursor.map_or((None, None), |(at, row)| (Some(at), Some(row)));
    let mut rows = sqlx::query(&sql).bind(&id).bind(at).bind(row).fetch(&c.app.hub.read);
    let (mut out, mut size, mut more) = (vec![], 0, false);
    while let Some(r) = rows.try_next().await.map_err(|e| refused(e.into()))? {
        let Ok(ServerMsg::Message { message: m, .. }) = serde_json::from_str(r.get::<&str, _>(0)) else { continue };
        let by_key = r.get::<Option<&str>, _>(1).is_some_and(crate::asked_words::sent_by_key);
        let Some(line) = said(&m, by_key) else { continue };
        size += line.to_string().chars().count();
        if out.len() == most || (size > TRANSCRIPT_MAX && !out.is_empty()) {
            more = true;
            break;
        }
        out.push(line);
    }
    drop(rows);
    if after.is_none() {
        out.reverse();
    }
    Ok(json!({ "chat": id, "title": chat.title, "running": chat.running_turn.is_some(), "messages": out, "more": more }))
}

/// A message as the person sees its words; none for one that has none, or that only says a run or a like event began.
fn said(m: &protocol::ChatMessage, by_key: bool) -> Option<Value> {
    if m.event.is_some() {
        return None;
    }
    let who = match &m.author {
        Author::Person { name, .. } | Author::Bot { name, .. } => name,
        _ => return None,
    };
    let text = m.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.trim()) } else { None }).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let files: Vec<&str> = m.parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect();
    if text.is_empty() && files.is_empty() {
        return None;
    }
    let mut out = json!({ "id": m.id, "from": who, "bot": matches!(m.author, Author::Bot { .. }), "at": iso(m.created_at), "text": cut(&text, MESSAGE_MAX) });
    if !files.is_empty() {
        put(&mut out, "files", json!(files));
    }
    if by_key {
        put(&mut out, "sentWithKey", json!(true));
    }
    Some(out)
}
