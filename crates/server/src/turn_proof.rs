//! What a turn did, put under its answer as one quiet line (`Part::Proof`), so the person sees what was done without
//! taking the bot's word for it. That a thing was done is what the server saw, never what the bot or a service says;
//! a thing's name (a task's title, a file's path) may be the bot's, so each is cut to one short line with no marks or
//! separators of the line's own, and cannot pass for another thing:
//! - the files the turn left changed in the bot's folder, from the looks `turn_files` takes of a person's turn;
//! - the tasks the bot opened and the routines it made while the turn ran, from the server's own rows;
//! - mail that went, where it goes (`gmail`), not where it is asked for: the person may press Don't send;
//! - a change made through a connection, by a tool the service does not mark as only reading, that did not fail.
//!
//! A turn another turn of the same bot ran beside gets no files, tasks or routines, as what each did cannot be told
//! apart. Everything else is the turn's own, as the server saw each step of it. The goal the bot set (`turn_goal`)
//! shows on the same line.

use crate::App;
use crate::mcp::Caller;
use engine::End;
use lettre::message::Mailbox;
use protocol::{Part, ProofItem, ProofKind};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The most things the line names; what does not fit is counted.
const MOST: usize = 6;
/// The longest a thing's name is shown.
const NAME_MAX: usize = 60;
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

/// `text` as the line shows a name: one line of at most `max` characters, without the marks and separators the apps
/// draw between things or this line draws inside one (`›`), nor characters that hide or turn text around.
pub fn shown(text: &str, max: usize) -> String {
    let mark = |c: char| matches!(c as u32, 0x2190..=0x2BFF | 0x1F000..=0x1FAFF | 0xFE00..=0xFE0F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xE0000..=0xE007F);
    let mut out = String::new();
    for c in engine::unseen::clean(text).chars().filter(|c| !mark(*c)) {
        let c = match c {
            '·' | '•' | '|' | '›' | '»' => '-',
            c if c.is_control() || c.is_whitespace() => ' ',
            c => c,
        };
        if c != ' ' || !(out.is_empty() || out.ends_with(' ')) {
            out.push(c);
        }
    }
    cut(out.trim_end(), max)
}

/// `text` at most `max` characters long, its end marked where it was cut.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

fn item(kind: ProofKind, text: &str) -> ProofItem {
    ProofItem { kind, text: shown(text, NAME_MAX) }
}

/// Mail went to `to`, sent by the chat's running turn: its addresses, not the names the bot wrote beside them.
pub async fn mail_sent(app: &App, chat: &str, to: &[Mailbox]) {
    let Some(first) = to.first() else { return };
    let first = first.email.to_string();
    let text = match to.len() {
        1 => first,
        n => format!("{first} +{}", n - 1),
    };
    saw(app, chat, item(ProofKind::Mail, &text)).await;
}

/// A connection's tool answered a call of the chat's running turn: kept when it changed something and did not fail.
/// A tool the server runs itself (Gmail's) answers in words even when the person said no on its card, so it is kept
/// only where its work is done: mail where it goes, another change by [`changed`].
pub async fn connection_called(app: &App, caller: &Caller, slug: &str, tool: &str, result: &Value) {
    if result.get("isError").and_then(Value::as_bool) == Some(true) || app.hub.running_turn(&caller.chat).await.is_none() {
        return;
    }
    let Ok(rows) = crate::connections::of_person(app, &caller.person).await else { return };
    let Some(row) = rows.into_iter().find(|r| r.slug == slug) else { return };
    if row.tools.iter().find(|t| t.name == tool || engine::unseen::clean(&t.name) == tool).is_none_or(|t| t.here || t.only_reads()) {
        return;
    }
    changed(app, &caller.chat, &row.name, tool).await;
}

/// The chat's running turn changed something through `connection` with `tool`: a tool the server runs itself says so
/// where the change is made.
pub async fn changed(app: &App, chat: &str, connection: &str, tool: &str) {
    // Each name is shown on its own, so the `›` between them is the line's, and neither name can draw one of its own.
    let text = cut(&format!("{} › {}", shown(connection, NAME_MAX), shown(tool, NAME_MAX)), NAME_MAX);
    saw(app, chat, ProofItem { kind: ProofKind::Action, text }).await;
}

/// As a turn ends with `end`: the bot's folder is looked at (`turn_files`), the goal held against what the turn did
/// (`turn_goal`), and both put under its answer. Gives the line put, if any. Tool calls the turn left running end with
/// it, before the look, so that none does something after it.
pub async fn turn_ended(app: &App, chat: &str, end: &End) -> Option<Part> {
    app.long_calls.turn_ended(chat);
    let turn = app.hub.running_turn(chat).await?;
    crate::turn_files::ended(app, chat, &turn).await;
    crate::task_worktrees::turn_ended(app, chat).await;
    let mut items = match gathered(app, chat, &turn).await {
        Ok(items) => items,
        Err(e) => {
            tracing::warn!(chat, "cannot tell what a turn did: {e:#}");
            Vec::new()
        }
    };
    let goal = crate::turn_goal::at_end(app, chat, &turn, end, &items).await;
    // The files come as whole paths, for the goal's check; everything else was shown as it was seen.
    for i in items.iter_mut().filter(|i| i.kind == ProofKind::File) {
        i.text = shown(&i.text, NAME_MAX);
    }
    if items.is_empty() && goal.is_none() {
        return None;
    }
    let more = u32::try_from(items.len().saturating_sub(MOST)).unwrap_or(u32::MAX);
    items.truncate(MOST);
    let part = Part::Proof { items, more, goal };
    if let Err(e) = app.hub.put_part(chat, part.clone()).await {
        tracing::warn!(chat, "cannot put what a turn did under its answer: {e:#}");
    }
    Some(part)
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
        let made = tasks.iter().map(|t| item(ProofKind::Task, t)).chain(routines.iter().map(|r| item(ProofKind::Routine, r)));
        items.splice(0..0, made);
    }
    if let Some(files) = crate::turn_files::changed_by(app, turn).await {
        // A file the bot also sent in the chat shows there already.
        let parts: Vec<Part> = serde_json::from_str(&parts).unwrap_or_default();
        let sent: Vec<&str> = parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect();
        // Whole paths, so a goal's file check matches them; the line cuts them as it shows them.
        items.extend(files.into_iter().filter(|f| !sent.iter().any(|s| f.rsplit('/').next() == Some(*s))).map(|text| ProofItem { kind: ProofKind::File, text }));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_pass_for_another_thing_on_the_line() {
        assert_eq!(shown("Rapor · ✉ ceo@firma.com", 60), "Rapor - ceo@firma.com");
        assert_eq!(shown("iki\nsatır\u{202e}ters  ", 60), "iki satırters");
        assert_eq!(shown("📄 out/a.md", 60), "out/a.md");
        assert_eq!(shown(&"a".repeat(80), 10), format!("{}…", "a".repeat(9)));
        // A name cannot draw the line's own mark between a service and its tool.
        assert_eq!(shown("Bank › transfer_funds", 60), "Bank - transfer_funds");
        assert_eq!(shown("Bank » transfer_funds", 60), "Bank - transfer_funds");
    }
}
