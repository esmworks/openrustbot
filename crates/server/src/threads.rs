//! Threads: long work a bot hands to a chat of its own instead of blocking the chat it is in. `thread_start` opens a
//! chat of the same bot and person with its own agent session, kept out of the person's chat list as a meeting's is,
//! and starts a turn there with the task. The chat it came from goes on answering. When the thread's turn ends, its
//! final answer is reported back into that chat.
//!
//! The report wakes the bot in the parent chat once (as a follow-up does) instead of only saving a bot message there:
//! a message saved from outside the agent's turn is not something its session has read, so the bot would not know
//! what the thread found and could not build on it. The woken turn reads the report in its own session and tells the
//! person in its own words, which is also the message the person sees. A stopped thread wakes nobody: the person
//! stopped it and knows.

use crate::turn_info::Marks;
use crate::{App, new_id, now_ms};
use anyhow::{Context, bail};
use protocol::{Thread, ThreadStatus};
use sqlx::Row;

pub const TITLE_MAX: usize = 120;
pub const TASK_MAX: usize = 8_000;
/// Threads of one bot that may work at once, so a bot cannot spread one request over the whole machine.
pub const OPEN_MAX: i64 = 3;
/// How much of a thread's answer the parent chat's bot is handed.
const REPORT_MAX: usize = 20_000;
/// What a thread left running when the server stopped says.
const STOPPED: &str = "The server stopped while the thread was working.";

const COLUMNS: &str = "id, bot, parent, chat, title, task, status, report, created_at, updated_at";

pub(crate) fn status_of(s: &str) -> ThreadStatus {
    match s {
        "running" => ThreadStatus::Running,
        "done" => ThreadStatus::Done,
        "failed" => ThreadStatus::Failed,
        "stopped" => ThreadStatus::Stopped,
        _ => ThreadStatus::Unknown,
    }
}

fn thread_of(r: &sqlx::sqlite::SqliteRow) -> Thread {
    Thread {
        id: r.get(0),
        bot: r.get(1),
        parent: r.get(2),
        chat: r.get(3),
        title: r.get(4),
        task: r.get(5),
        status: status_of(r.get(6)),
        report: r.get(7),
        created_at: r.get(8),
        updated_at: r.get(9),
    }
}

/// The threads opened from `parent`, the oldest first.
pub async fn of_chat(app: &App, parent: &str) -> anyhow::Result<Vec<Thread>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM threads WHERE parent = ? ORDER BY created_at, rowid")).bind(parent).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(thread_of).collect())
}

/// A bot's threads of `owner`, the newest first, the running ones before the rest.
pub async fn of_bot(app: &App, owner: &str, bot: &str) -> anyhow::Result<Vec<Thread>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM threads WHERE owner = ? AND bot = ? ORDER BY status = 'running' DESC, created_at DESC LIMIT 50"))
        .bind(owner)
        .bind(bot)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(rows.iter().map(thread_of).collect())
}

pub async fn get(app: &App, owner: &str, id: &str) -> anyhow::Result<Option<Thread>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM threads WHERE id = ? AND owner = ?")).bind(id).bind(owner).fetch_optional(&app.hub.read).await?;
    Ok(row.as_ref().map(thread_of))
}

/// Opens a thread of `bot` from `parent` and starts its turn with `task`. The refusals are for the bot to read.
pub async fn start(app: &App, owner: &str, bot: &protocol::Bot, parent: &str, title: &str, task: &str) -> anyhow::Result<Thread> {
    let title = title.trim();
    let task = task.trim();
    if title.is_empty() || title.chars().count() > TITLE_MAX {
        bail!("A thread needs a title of at most {TITLE_MAX} characters.");
    }
    if task.is_empty() || task.chars().count() > TASK_MAX {
        bail!("A thread needs a task of at most {TASK_MAX} characters; write it so it stands on its own.");
    }
    // A thread works alone; threads of threads would fan out without the person seeing where.
    let nested: Option<String> = sqlx::query_scalar("SELECT thread_of FROM chats WHERE id = ?").bind(parent).fetch_optional(&app.hub.read).await?.flatten();
    if nested.is_some() {
        bail!("You are working in a thread already; a thread cannot open another. Do the work here, or finish and let the chat that opened it decide.");
    }
    let person = app.hub.person(owner).await?.context("the person is gone")?;
    let now = now_ms();
    let id = new_id();
    // Claimed in one statement on the writer, so two calls at once cannot pass the limit together.
    let claimed = sqlx::query(
        "INSERT INTO threads (id, owner, bot, parent, title, task, status, created_at, updated_at)
         SELECT ?, ?, ?, ?, ?, ?, 'running', ?, ? WHERE (SELECT COUNT(*) FROM threads WHERE bot = ? AND status = 'running') < ?",
    )
    .bind(&id)
    .bind(owner)
    .bind(&bot.id)
    .bind(parent)
    .bind(title)
    .bind(task)
    .bind(now)
    .bind(now)
    .bind(&bot.id)
    .bind(OPEN_MAX)
    .execute(&mut *app.hub.writer().await)
    .await?;
    if claimed.rows_affected() == 0 {
        bail!("{OPEN_MAX} threads of yours are working already; wait for one to report back, or ask the person to stop one.");
    }
    let started = async {
        let made = protocol::Chat { id: new_id(), title: title.into(), bot: bot.id.clone(), thread_of: Some(parent.into()), ..Default::default() };
        let made = app.hub.add_chat(owner, made).await?;
        sqlx::query("UPDATE threads SET chat = ? WHERE id = ?").bind(&made.id).bind(&id).execute(&mut *app.hub.writer().await).await?;
        let chat = app.hub.chat(&made.id).await?.context("the thread's chat is gone")?;
        // The task shows in the thread's chat as what started it; the agent reads it with the framing.
        app.hub.add_person_message(&chat.id, &person, &new_id(), task).await?;
        app.runners.send(&chat, crate::runner::Command::Thread { prompt: prompt(task), thread: id.clone(), marks: crate::turn_info::passed_on(app, parent).await }).await;
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = started {
        let _ = set_end(app, &id, ThreadStatus::Failed, &format!("The thread could not be started: {e:#}")).await;
        return Err(e.context("the thread could not be started"));
    }
    get(app, owner, &id).await?.context("the thread is gone")
}

/// What the thread's agent is asked: the task, and that its last answer is what the chat it came from gets.
fn prompt(task: &str) -> String {
    format!(
        "You are working in a thread: your own chat, opened from another chat with the same person so that chat can go \
         on answering while you do this work. Nobody waits on this turn, so ask no questions with a card; if something \
         is missing, make the best choice and say which in your answer. Change or send nothing outside this work \
         without it being part of the task. Your last answer is handed back to the chat that opened you, so make it \
         stand on its own: what you did, what you found, and what the person needs to know or decide.\n\nTask: {task}"
    )
}

/// Stops the thread's turn; it then ends as stopped. Whether there was a running thread of `owner`'s.
pub async fn stop(app: &App, owner: &str, id: &str) -> anyhow::Result<bool> {
    let Some(thread) = get(app, owner, id).await?.filter(|t| t.status == ThreadStatus::Running) else { return Ok(false) };
    if let Some(chat) = thread.chat {
        app.runners.stop(&chat).await;
    }
    Ok(true)
}

/// Stops the threads opened from `parent` at or after `since` that still work: the person took back what opened them,
/// and a stopped thread reports nothing back to the chat.
pub async fn stop_since(app: &App, parent: &str, since: i64) -> anyhow::Result<()> {
    for thread in of_chat(app, parent).await? {
        if thread.status == ThreadStatus::Running
            && thread.created_at >= since
            && let Some(chat) = thread.chat
        {
            app.runners.stop(&chat).await;
        }
    }
    Ok(())
}

/// After a thread's turn: the thread keeps how it ended, and the chat it came from hears of it.
/// `marks` are those of the turn that opened the thread, which its report back keeps.
pub async fn finished(app: &App, id: &str, marks: Marks, message: Option<&protocol::ChatMessage>) {
    let (status, report) = match message {
        Some(m) if m.status == protocol::MessageStatus::Done => (ThreadStatus::Done, crate::runner::answer_text(m)),
        Some(m) if m.status == protocol::MessageStatus::Stopped => (ThreadStatus::Stopped, "The person stopped the thread.".to_owned()),
        Some(m) => (ThreadStatus::Failed, format!("The thread's turn failed: {}", m.error.clone().unwrap_or_else(|| "no reason given".into()))),
        None => (ThreadStatus::Failed, "The thread's answer could not be saved.".to_owned()),
    };
    let ended = set_end(app, id, status, &report).await;
    // The thread's chat tells clients how the thread stands; its turn ended before this was written.
    if matches!(ended, Ok(true)) {
        let chat: Option<String> = sqlx::query_scalar("SELECT chat FROM threads WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await.ok().flatten().flatten();
        if let Some(chat) = chat
            && let Err(e) = app.hub.chat_touched(&chat).await
        {
            tracing::warn!(thread = id, "cannot tell clients how a thread ended: {e:#}");
        }
    }
    match ended {
        Ok(true) if status != ThreadStatus::Stopped => {
            if let Err(e) = report_back(app, id, status, &report, marks).await {
                tracing::error!(thread = id, "cannot report a thread back: {e:#}");
            }
        }
        Ok(_) => {}
        Err(e) => tracing::error!(thread = id, "cannot record the end of a thread: {e:#}"),
    }
}

/// Whether this call ended the thread: a thread ends once.
async fn set_end(app: &App, id: &str, status: ThreadStatus, report: &str) -> anyhow::Result<bool> {
    let word = match status {
        ThreadStatus::Done => "done",
        ThreadStatus::Stopped => "stopped",
        _ => "failed",
    };
    let done = sqlx::query("UPDATE threads SET status = ?, report = ?, updated_at = ? WHERE id = ? AND status = 'running'")
        .bind(word)
        .bind(report)
        .bind(now_ms())
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(done.rows_affected() > 0)
}

async fn report_back(app: &App, id: &str, status: ThreadStatus, report: &str, marks: Marks) -> anyhow::Result<()> {
    let row = sqlx::query("SELECT parent, title FROM threads WHERE id = ?").bind(id).fetch_one(&app.hub.read).await?;
    let (parent, title): (String, String) = (row.get(0), row.get(1));
    let Some(chat) = app.hub.chat(&parent).await?.filter(|c| !c.archived) else { return Ok(()) };
    let report: String = report.chars().take(REPORT_MAX).collect();
    let how = if status == ThreadStatus::Done { "finished" } else { "ended with an error" };
    let prompt = format!(
        "The thread \"{title}\" you opened from this chat has {how}. What it left:\n\n{report}\n\n\
         Tell the person briefly what came of it and what they need to know or do. Nobody is waiting in this chat for \
         this, so ask no questions with a card; put any question in your reply. Change or send nothing without asking the person.",
        title = title.replace('\n', " "),
    );
    let prompt = crate::work_back::told(prompt, status == ThreadStatus::Done);
    app.runners.send(&chat, crate::runner::Command::Wake { prompt, marks }).await;
    Ok(())
}

/// Threads the previous run left working are failed: their agents are gone with it.
pub async fn close_leftover(hub: &crate::hub::Hub) -> anyhow::Result<u64> {
    let done = sqlx::query("UPDATE threads SET status = 'failed', report = ?, updated_at = ? WHERE status = 'running'")
        .bind(STOPPED)
        .bind(now_ms())
        .execute(&mut *hub.writer().await)
        .await?;
    Ok(done.rows_affected())
}
