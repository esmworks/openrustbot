//! The finished work a pass reads: the owner's own tasks the bot worked on, and the runs of their routines with it.
//!
//! Left out: a task another program made or wrote on with an ask key, a chat that is a group's, a guest's, shared with
//! others or another bot's, the server's own routines, and work that is still going on. An answer from a turn that read
//! something from outside (a page, a mail) is left out as the notes review leaves it out, and so is what a run started
//! from outside brought and gave; only how it ended is read. A step's output is not read either: it is most often a
//! service's answer.

use crate::App;
use crate::hub::ChatRow;
use protocol::{WorkKind, WorkSource};
use sqlx::Row;

/// The most of each read in one pass, the latest first.
const TASKS: i64 = 12;
const RUNS: i64 = 40;
/// The runs of one routine that are read whole; the rest are counted.
const RUNS_EACH: usize = 4;
/// The characters of one piece of work, of one text in it, and of all of it.
const ITEM_CHARS: usize = 5_000;
const TEXT_CHARS: usize = 1_200;
const ALL_CHARS: usize = 48_000;
/// The latest messages read of a task's chat.
const MESSAGES: i64 = 12;

pub(super) struct Item {
    pub work: WorkSource,
    pub text: String,
    /// It failed, or its owner wrote on it: worth a look even alone.
    pub telling: bool,
}

pub(super) struct Read {
    /// The oldest first.
    pub items: Vec<Item>,
    /// All that ended until then was read or passed over.
    pub until: i64,
}

fn cut(text: &str, most: usize) -> String {
    let text = crate::redact::redact(text, &[]);
    let text = text.trim();
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default()),
        None => text.to_owned(),
    }
}

/// Whether the chat holds only its owner and the bot.
fn own(chat: &ChatRow) -> bool {
    !chat.group && chat.guest.is_none()
}

const ALONE: &str = "EXISTS (SELECT 1 FROM chats c WHERE c.id = ? AND c.from_bot IS NULL AND c.meeting IS NULL AND c.together IS NOT 1)";

async fn alone(app: &App, chat: &str) -> anyhow::Result<bool> {
    let whole: bool = sqlx::query_scalar(&format!("SELECT {ALONE}")).bind(chat).fetch_one(&app.hub.read).await?;
    Ok(whole && app.hub.chat(chat).await?.is_some_and(|c| own(&c)))
}

/// The bot's finished work for `person` that ended or was written on after `since`.
pub(super) async fn since(app: &App, person: &str, bot: &str, since: i64) -> anyhow::Result<Read> {
    let until = crate::now_ms();
    let mut items = tasks(app, person, bot, since).await?;
    items.extend(runs(app, person, bot, since).await?);
    items.sort_by_key(|i| std::cmp::Reverse(i.work.at));
    let mut chars = 0;
    items.retain(|i| {
        chars += i.text.chars().count();
        chars <= ALL_CHARS
    });
    items.reverse();
    Ok(Read { items, until })
}

async fn tasks(app: &App, person: &str, bot: &str, since: i64) -> anyhow::Result<Vec<Item>> {
    let rows = sqlx::query(
        "SELECT t.id, t.number, t.title, t.description, t.status, t.priority, t.labels, t.chat, t.updated_at FROM tasks t
         WHERE t.owner = ? AND t.bot = ? AND t.chat IS NOT NULL AND t.status IN ('in_review', 'blocked', 'done', 'wont_do') AND t.updated_at > ?
         ORDER BY t.updated_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(bot)
    .bind(since)
    .bind(TASKS)
    .fetch_all(&app.hub.read)
    .await?;
    let mut out = vec![];
    for r in &rows {
        let (id, chat): (String, String) = (r.get("id"), r.get("chat"));
        if !alone(app, &chat).await? || crate::asked_words::on_task(app, &id).await {
            continue;
        }
        let status: String = r.get("status");
        let (said, last, commented, failed) = conversation(app, person, &chat).await?;
        let mut text = format!(
            "task #{}, {status}, priority {}, labels {}: {}\n",
            r.get::<i64, _>("number"),
            r.get::<String, _>("priority"),
            r.get::<String, _>("labels"),
            cut(r.get("title"), 200)
        );
        let description: String = r.get("description");
        if !description.trim().is_empty() {
            text.push_str(&format!("asked: {}\n", cut(&description, TEXT_CHARS)));
        }
        let comments: Vec<String> = sqlx::query_scalar("SELECT text FROM task_comments WHERE task = ? ORDER BY created_at DESC, rowid DESC LIMIT 4").bind(&id).fetch_all(&app.hub.read).await?;
        for c in comments.iter().rev() {
            text.push_str(&format!("written on the task: {}\n", cut(c, TEXT_CHARS / 2)));
        }
        text.push_str(&said);
        out.push(Item {
            text: cut(&text, ITEM_CHARS),
            telling: commented || failed || status == "blocked",
            work: WorkSource { kind: WorkKind::Task, id, routine: None, name: r.get("title"), chat: Some(chat), message: last, at: r.get("updated_at") },
        });
    }
    Ok(out)
}

/// The end of a task's chat as lines, its last message, and whether the owner wrote on the task and a turn failed.
async fn conversation(app: &App, person: &str, chat: &str) -> anyhow::Result<(String, Option<String>, bool, bool)> {
    // The first message is the task's title shown as the person's.
    let opening: Option<String> = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at, rowid LIMIT 1").bind(chat).fetch_optional(&app.hub.read).await?;
    let mut rows = sqlx::query(&format!(
        "SELECT id, author_kind, text, parts, status, error FROM messages WHERE chat = ? AND ((author_kind = 'person' AND author_id = ? AND {}) OR author_kind = 'bot')
         ORDER BY created_at DESC, rowid DESC LIMIT ?",
        crate::asked_words::not_sent_by_key_sql()
    ))
    .bind(chat)
    .bind(person)
    .bind(MESSAGES)
    .fetch_all(&app.hub.read)
    .await?;
    rows.reverse();
    let (mut text, mut last, mut commented, mut failed, mut outside) = (String::new(), None, false, false, false);
    for r in &rows {
        let by_bot = r.get::<&str, _>("author_kind") == "bot";
        outside = by_bot && (outside || crate::outside_read::parts_read_outside(r.get("parts")));
        let id: String = r.get("id");
        if opening.as_ref() == Some(&id) {
            continue;
        }
        let said = if outside { crate::outside_read::LEFT_OUT.to_owned() } else { cut(r.get("text"), TEXT_CHARS) };
        if !said.is_empty() {
            text.push_str(&format!("{}: {said}\n", if by_bot { "bot" } else { "person" }));
        }
        commented |= !by_bot;
        if r.get::<&str, _>("status") == "failed" {
            failed = true;
            text.push_str(&format!("the turn failed: {}\n", cut(r.get::<Option<&str>, _>("error").unwrap_or_default(), TEXT_CHARS / 4)));
        }
        last = Some(id);
    }
    Ok((text, last, commented, failed))
}

async fn runs(app: &App, person: &str, bot: &str, since: i64) -> anyhow::Result<Vec<Item>> {
    let rows = sqlx::query(
        "SELECT r.id, r.routine, r.status, r.outcome, r.reason, r.ended_at, r.outside, r.chat, r.message, t.name, t.chat AS home,
                m.text, m.parts, m.chat AS said_in
           FROM routine_runs r JOIN routines t ON t.id = r.routine LEFT JOIN messages m ON m.id = r.message
          WHERE t.owner = ? AND t.bot = ? AND r.ended_at > ? AND r.status IN ('done', 'failed', 'stopped', 'skipped')
          ORDER BY r.ended_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(bot)
    .bind(since)
    .bind(RUNS)
    .fetch_all(&app.hub.read)
    .await?;
    // Each routine's runs together: those read whole, and how many more there were of each end.
    let mut out: Vec<Item> = vec![];
    let mut seen: std::collections::HashMap<String, (usize, usize)> = Default::default();
    for r in &rows {
        let routine: String = r.get("routine");
        let status: &str = r.get("status");
        let known = crate::routines::get(app, &routine).await?.is_some_and(|(_, t)| !t.follows_work);
        if !known {
            continue;
        }
        let (whole, rest) = seen.entry(routine.clone()).or_default();
        if status == "skipped" || *whole >= RUNS_EACH {
            *rest += 1;
            continue;
        }
        let chat: Option<String> = [r.get::<Option<String>, _>("said_in"), r.get("chat"), r.get("home")].into_iter().flatten().next();
        let Some(chat) = chat else { continue };
        if !alone(app, &chat).await? {
            continue;
        }
        *whole += 1;
        let outside = r.get::<i64, _>("outside") != 0;
        let name: String = r.get("name");
        let failed = status == "failed";
        let mut text = format!("run of the routine {}, {status}{}\n", cut(&name, 200), r.get::<Option<&str>, _>("outcome").map(|o| format!(" ({o})")).unwrap_or_default());
        if let Some(why) = r.get::<Option<&str>, _>("reason").filter(|w| !w.is_empty() && !outside) {
            text.push_str(&format!("reason: {}\n", cut(why, TEXT_CHARS / 2)));
        }
        let id: String = r.get("id");
        if !outside {
            let steps: Vec<(i64, String, Option<String>)> =
                sqlx::query_as("SELECT position, status, reason FROM routine_step_runs WHERE run = ? AND status = 'failed' ORDER BY position LIMIT 3").bind(&id).fetch_all(&app.hub.read).await?;
            for (position, _, why) in steps {
                text.push_str(&format!("step {} failed: {}\n", position + 1, cut(why.as_deref().unwrap_or_default(), TEXT_CHARS / 4)));
            }
        }
        if let Some(said) = r.get::<Option<&str>, _>("text").filter(|t| !t.trim().is_empty()) {
            let left_out = outside || crate::outside_read::parts_read_outside(r.get::<Option<&str>, _>("parts").unwrap_or_default());
            text.push_str(&format!("bot: {}\n", if left_out { crate::outside_read::LEFT_OUT.to_owned() } else { cut(said, TEXT_CHARS) }));
        }
        out.push(Item {
            text: cut(&text, ITEM_CHARS),
            telling: failed,
            work: WorkSource { kind: WorkKind::Run, id, routine: Some(routine), name, chat: Some(chat), message: r.get("message"), at: r.get("ended_at") },
        });
    }
    // The latest run read of a routine says how many more there were.
    for item in &mut out {
        if let Some((_, rest)) = item.work.routine.as_ref().and_then(|r| seen.get_mut(r)).filter(|(_, rest)| *rest > 0) {
            item.text.push_str(&format!("(and {rest} more runs of it in this time, not shown)\n"));
            *rest = 0;
        }
    }
    Ok(out)
}
