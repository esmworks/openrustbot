//! What a routine looks at with no AI before a run at its time, besides a page and a table: a file in its bot's
//! folder, and whether something came since its last run: mail, WhatsApp messages, or what the person's own work on
//! this server needs (a card that has waited 12 hours, a turn of their bots that failed, a task left 24 hours in work
//! or blocked). Each is read on this server only, so a time with nothing to do is skipped without spending anything:
//! a "look after things" routine runs its model only when there is something to look after.

use std::path::{Component, Path};

use protocol::{Routine, RoutineSettings};

use crate::App;

/// What can have arrived since the last run.
pub const ARRIVALS: &[&str] = &["mail", "whatsapp", "waiting", "failed", "stuck"];
/// How long a card waits for the person before it counts as `waiting`.
const WAITING_MS: i64 = 12 * 60 * 60 * 1000;
/// How long a task stays in work or blocked, unchanged, before it counts as `stuck`.
const STUCK_MS: i64 = 24 * 60 * 60 * 1000;

/// The file setting as it is kept (an empty one is none), or `None` when it is not a path inside the bot's folder:
/// relative, with no `..`.
pub fn checked_file(given: Option<&str>) -> Option<Option<String>> {
    let Some(path) = given.map(str::trim).filter(|p| !p.is_empty()) else { return Some(None) };
    let p = Path::new(path);
    if path.len() > 500 || p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    Some(Some(path.to_owned()))
}

/// The arrivals setting as it is kept: known words, each once, in their order; or none when one is not known.
pub fn checked_arrivals(given: &[String]) -> Option<Vec<String>> {
    let given: Vec<String> = given.iter().map(|a| a.trim().to_lowercase()).collect();
    if given.iter().any(|a| !ARRIVALS.contains(&a.as_str())) {
        return None;
    }
    Some(ARRIVALS.iter().filter(|a| given.iter().any(|g| g == *a)).map(|a| (*a).to_owned()).collect())
}

/// Why a run at its time does not go, by its file and what arrived: none when it goes.
pub async fn holds_back(app: &App, owner: &str, routine: &Routine, s: &RoutineSettings) -> Option<String> {
    if let Some(path) = &s.check_file {
        let root = crate::project_dir::bot_dir(&app.config.data_dir, &routine.bot);
        if let Some(why) = file_holds_back(&root, path) {
            return Some(why);
        }
    }
    if s.check_arrived.is_empty() {
        return None;
    }
    let since = match last_run(app, routine).await {
        Ok(since) => since,
        Err(e) => return Some(format!("What arrived since the last run could not be read: {e:#}")),
    };
    for kind in &s.check_arrived {
        let count: anyhow::Result<i64> = match kind.as_str() {
            "mail" => sqlx::query_scalar("SELECT COUNT(*) FROM bot_mails WHERE bot = ? AND received_at > ?")
                .bind(&routine.bot)
                .bind(since)
                .fetch_one(&app.hub.read)
                .await
                .map_err(Into::into),
            "whatsapp" => sqlx::query_scalar(
                "SELECT COUNT(*) FROM whatsapp_messages m JOIN whatsapp_links l ON l.id = m.link WHERE l.person = ? AND m.from_me = 0 AND m.at > ?",
            )
            .bind(owner)
            .bind(since)
            .fetch_one(&app.hub.read)
            .await
            .map_err(Into::into),
            // The next three count what crossed its mark since the last run, so one card or task wakes it once. A card
            // of a turn that is over waits for nobody; a failed turn the chat got past (tried again by itself after an
            // outage, or the person went on) needs no looking after.
            "waiting" => sqlx::query_scalar(
                "SELECT COUNT(*) FROM cards c JOIN chats ch ON ch.id = c.chat JOIN turns t ON t.id = c.turn AND t.status = 'running'
                  WHERE ch.owner = ? AND c.state = 'pending' AND c.created_at <= ? AND c.created_at > ? AND c.chat != ?",
            )
            .bind(owner)
            .bind(crate::now_ms() - WAITING_MS)
            .bind(since - WAITING_MS)
            .bind(&routine.chat)
            .fetch_one(&app.hub.read)
            .await
            .map_err(Into::into),
            "failed" => sqlx::query_scalar(
                "SELECT COUNT(*) FROM turns t JOIN chats ch ON ch.id = t.chat WHERE ch.owner = ? AND t.status = 'failed' AND t.ended_at > ? AND t.chat != ?
                   AND NOT EXISTS (SELECT 1 FROM turns u WHERE u.chat = t.chat AND u.status = 'done' AND u.started_at >= t.ended_at)",
            )
            .bind(owner)
            .bind(since)
            .bind(&routine.chat)
            .fetch_one(&app.hub.read)
            .await
            .map_err(Into::into),
            "stuck" => sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE owner = ? AND status IN ('in_progress', 'blocked') AND updated_at <= ? AND updated_at > ?")
                .bind(owner)
                .bind(crate::now_ms() - STUCK_MS)
                .bind(since - STUCK_MS)
                .fetch_one(&app.hub.read)
                .await
                .map_err(Into::into),
            _ => Ok(0),
        };
        match count {
            Ok(n) if n > 0 => return None,
            Ok(_) => {}
            Err(e) => return Some(format!("What arrived since the last run could not be read: {e:#}")),
        }
    }
    Some(format!("Nothing arrived ({}) since the last run.", s.check_arrived.join(", ")))
}

/// Why the file holds a run back: none when it is there, inside the folder, and not empty (a folder with something
/// in it).
pub(crate) fn file_holds_back(root: &Path, path: &str) -> Option<String> {
    let Ok(real) = root.join(path).canonicalize() else { return Some(format!("The file checked first, {path}, is not there.")) };
    // A link may lead out of the folder; what it leads to is not the bot's to look at.
    if !root.canonicalize().is_ok_and(|r| real.starts_with(r)) {
        return Some(format!("The file checked first, {path}, is outside the bot's folder."));
    }
    let empty = if real.is_dir() {
        std::fs::read_dir(&real).map(|mut d| d.next().is_none()).unwrap_or(true)
    } else {
        std::fs::metadata(&real).map(|m| m.len() == 0).unwrap_or(true)
    };
    empty.then(|| format!("The file checked first, {path}, is empty."))
}

/// Refuses a watched tool that the bot does not see, that is off, or that may change something.
pub async fn check_tool(app: &App, owner: &str, bot: &str, w: &protocol::WatchedTool) -> Result<(), crate::notes::Error> {
    match crate::connections::watchable(app, owner, bot, &w.connection, &w.tool).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(crate::notes::Error::Refused(i18n::Key::RoutineWatchTool.into())),
        Err(e) => Err(crate::notes::Error::Other(e)),
    }
}

/// Calls the watched tool as the routine's bot would, with no AI, and gives the text of its answer.
pub async fn read_tool(app: &App, owner: &str, routine: &Routine, w: &protocol::WatchedTool) -> Result<String, String> {
    // Checked again at each call: the tool may have been turned off or changed to one that writes.
    if !crate::connections::watchable(app, owner, &routine.bot, &w.connection, &w.tool).await.map_err(|e| format!("{e:#}"))? {
        return Err(format!("{} of the connection {} is no longer a tool this bot may call to read.", w.tool, w.connection));
    }
    let caller = crate::mcp::Caller { chat: routine.chat.clone(), bot: routine.bot.clone(), person: owner.to_owned() };
    let args = serde_json::from_str(&w.arguments).unwrap_or_else(|_| serde_json::json!({}));
    let answer = crate::connections::call(app, &caller, &w.connection, &w.tool, args).await.map_err(|e| format!("{e:#}"))?;
    if answer.get("isError").and_then(serde_json::Value::as_bool) == Some(true) {
        return Err(text_of(&answer));
    }
    Ok(text_of(&answer))
}

/// The text of a tool's answer: its text parts, or the structured content when it has none.
fn text_of(answer: &serde_json::Value) -> String {
    let parts: Vec<&str> = answer.get("content").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(|c| c.get("text").and_then(serde_json::Value::as_str)).collect();
    if parts.is_empty() {
        answer.get("structuredContent").map_or_else(|| answer.to_string(), serde_json::Value::to_string)
    } else {
        parts.join("\n")
    }
}

/// When the routine last ran, a skipped time aside; when it never did, when it was made.
async fn last_run(app: &App, routine: &Routine) -> anyhow::Result<i64> {
    let last: Option<i64> = sqlx::query_scalar("SELECT MAX(started_at) FROM routine_runs WHERE routine = ? AND status != 'skipped'")
        .bind(&routine.id)
        .fetch_one(&app.hub.read)
        .await?;
    match last {
        Some(at) => Ok(at),
        None => Ok(sqlx::query_scalar("SELECT created_at FROM routines WHERE id = ?").bind(&routine.id).fetch_one(&app.hub.read).await?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checked_file_stays_in_the_bots_folder() {
        assert_eq!(checked_file(Some(" inbox/ ")), Some(Some("inbox/".into())));
        assert_eq!(checked_file(Some("")), Some(None));
        for bad in ["/etc/passwd", "../other", "a/../../b"] {
            assert!(checked_file(Some(bad)).is_none(), "{bad}");
        }
        assert_eq!(checked_arrivals(&["WhatsApp".into(), "mail".into(), "mail".into()]), Some(vec!["mail".into(), "whatsapp".into()]));
        assert!(checked_arrivals(&["sms".into()]).is_none());
    }

    #[test]
    fn a_file_holds_back_when_it_is_missing_or_empty() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(file_holds_back(root, "inbox").unwrap().contains("not there"));
        std::fs::create_dir(root.join("inbox")).unwrap();
        assert!(file_holds_back(root, "inbox").unwrap().contains("empty"));
        std::fs::write(root.join("inbox/a.csv"), "x").unwrap();
        assert_eq!(file_holds_back(root, "inbox"), None);
        std::fs::write(root.join("blank.txt"), "").unwrap();
        assert!(file_holds_back(root, "blank.txt").unwrap().contains("empty"));
    }
}
