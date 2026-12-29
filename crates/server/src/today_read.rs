//! `today_read`: the person's day as a bot reads it, for a morning brief or a "what is on my plate": what bots wait
//! on them for, the promises they made to others (with the ids `promise_done` closes), the loose ends noticed in their
//! chats (with the ids `loose_end_done` closes), what bots brought up by themselves (`proactivity`), the open follow-ups
//! and tasks, the routines whose last run failed, and the gaps in knowledge nobody
//! answered yet. It only reads, and only the person's own.

use serde_json::Value;
use sqlx::Row;

use crate::App;
use crate::mcp::{Caller, Tool};

pub const NAME: &str = "today_read";
/// Follow-ups and tasks listed, so a full board does not fill a look.
const COMING: i64 = 15;
const TASKS: i64 = 20;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Read the person's day as Today shows it: the questions bots wait on them for, their open promises to \
                      others (with ids for promise_done, the late ones marked), the loose ends noticed in their chats (deadlines, \
                      replies they owe, next steps, ideas; ids for loose_end_done), what bots brought up by themselves today, their \
                      open follow-ups and tasks, routines whose last run failed and how many \
                      gaps in the bots' knowledge wait for an answer. For a daily brief or when they ask what is on their plate.",
        input_schema: serde_json::json!({ "type": "object", "properties": {} }),
    }
}

pub async fn call(app: &App, caller: &Caller, _args: &Value) -> anyhow::Result<String> {
    let day = crate::today::of(app, &caller.person, crate::now_ms(), None).await?;
    let tz = crate::person_hours::of(app, &caller.person).await?.tz;
    let today = jiff::Timestamp::now().to_zoned_datetime(tz.clone()).date().to_string();
    let names = bot_names(app, &caller.person).await?;
    let name = |id: &str| names.iter().find(|(b, _)| b == id).map_or(id.to_owned(), |(_, n)| n.clone());
    let mut out = vec![format!("Today is {today}.")];

    if day.waiting.is_empty() {
        out.push("No bot waits on the person.".into());
    } else {
        out.push(format!("Bots waiting on the person ({}):", day.waiting.len()));
        for card in &day.waiting {
            out.push(format!("- {}: {}", name(&card.bot), asked(&card.spec)));
        }
    }
    if day.promises.is_empty() {
        out.push("No open promises.".into());
    } else {
        out.push(format!("Open promises ({}):", day.promises.len()));
        for p in &day.promises {
            let due = match p.due.as_deref() {
                Some(d) if d < today.as_str() => format!(", was due {d} (late)"),
                Some(d) if d == today => ", due today".into(),
                Some(d) => format!(", due {d}"),
                None => String::new(),
            };
            out.push(format!("- [{}] {} (to {}){due}", p.id, p.what, p.to));
        }
    }
    if !day.loose_ends.is_empty() {
        out.push(format!("Loose ends noticed in their chats ({}), with ids for loose_end_done:", day.loose_ends.len()));
        for l in &day.loose_ends {
            let due = l.due.map(|at| {
                let t = jiff::Timestamp::from_millisecond(at).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned_datetime(tz.clone());
                let late = if at < crate::now_ms() { " (late)" } else { "" };
                if l.all_day { format!(", due {}{late}", t.strftime("%Y-%m-%d")) } else { format!(", due {}{late}", t.strftime("%Y-%m-%d %H:%M")) }
            });
            out.push(format!("- [{}] {:?}: {}{}", l.id, l.kind, l.title, due.unwrap_or_default()));
        }
    }
    // Told of, or a run that reads this to find the person's work would raise them anew.
    let off = crate::loose_ends::open(app, &caller.person, crate::loose_ends::Which::PutOff).await?;
    if !off.is_empty() {
        out.push("Loose ends the person put off to a later day; do not bring them up:".to_owned());
        out.extend(off.iter().map(|l| format!("- [{}] {}", l.id, l.title)));
    }
    if let Some(did) = day.proactive.as_ref().map(|p| &p.did).filter(|d| !d.is_empty()) {
        out.push("Brought up by bots themselves today; do not tell the person of the same again unless something changed:".to_owned());
        out.extend(did.iter().filter(|t| !t.what.is_empty()).map(|t| format!("- {}: {}", name(&t.bot), t.what)));
    }
    let coming = crate::followups::coming(app, &caller.person, COMING).await?;
    if !coming.is_empty() {
        out.push("Follow-ups the bots keep, which will wake them; leave these to them:".to_owned());
        out.extend(coming.iter().map(|f| format!("- {}, {}: {}", name(&f.bot), crate::tools::iso(f.due_at), f.note.chars().take(160).collect::<String>())));
    }
    let tasks = open_tasks(app, &caller.person).await?;
    if !tasks.is_empty() {
        out.push("Open tasks on their board (tasks_list has the rest):".to_owned());
        out.extend(tasks);
    }
    if !day.failing.is_empty() {
        let failing = routine_names(app, &day.failing).await?;
        out.push(format!("Routines whose last run failed: {}.", failing.join(", ")));
    }
    if day.open_flags > 0 {
        out.push(format!("{} gap(s) in the bots' knowledge wait for the person's answer in Settings › Memory.", day.open_flags));
    }
    Ok(out.join("\n"))
}

/// The person's own tasks and those that wait for them, the ones moved last first: a bot's own work in progress is not
/// for them to see to.
async fn open_tasks(app: &App, person: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT number, title, status FROM tasks WHERE owner = ? AND (status IN ('in_review', 'blocked') OR (status IN ('todo', 'in_progress') AND bot IS NULL))
          ORDER BY updated_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(TASKS)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows.into_iter().map(|(number, title, status)| format!("- #{number} {}: {title}", status.replace('_', " "))).collect())
}

/// What a waiting card asks, in a few words.
fn asked(spec: &protocol::CardSpec) -> String {
    let words = match spec {
        protocol::CardSpec::Question { questions } => questions.first().map(|q| q.question.clone()),
        protocol::CardSpec::Form { title, .. } => Some(title.clone()),
        other => other.summary(),
    }
    .unwrap_or_else(|| "a card".into());
    words.chars().take(160).collect()
}

async fn bot_names(app: &App, person: &str) -> anyhow::Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        "SELECT DISTINCT b.id, b.name FROM bots b JOIN chats c ON c.bot = b.id WHERE c.owner = ?",
    )
    .bind(person)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
}

async fn routine_names(app: &App, ids: &[String]) -> anyhow::Result<Vec<String>> {
    let mut names = Vec::with_capacity(ids.len());
    for id in ids {
        let name: Option<String> = sqlx::query_scalar("SELECT name FROM routines WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await?;
        names.push(name.unwrap_or_else(|| id.clone()));
    }
    Ok(names)
}
