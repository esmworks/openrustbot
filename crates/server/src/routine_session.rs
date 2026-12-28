//! A routine's run that writes in the person's main chat with its bot (`run_place`) runs in an agent session of its
//! own, beside the chat's: the chat's session holds the whole conversation, hundreds of thousands of tokens, and a run
//! on the clock finds the provider's cache of it cold, so each run wrote all of it to the cache again; a run with a
//! model of its own also started the chat's agent again on that model, and back. The run's words and answer still
//! show in the main chat; its session is told only the newest of the conversation and what earlier runs of the
//! routine reported ([`HANDOFF_MAX`]), and the chat's own session is told in short what each run reported
//! ([`DIGEST_MAX`]), with its next turn.
//!
//! The run keeps its session from step to step (`routine_runs.session`), so a step knows what the steps before it did
//! and reads what they wrote to the cache; a session that cannot go on is replaced by a new one, told as the first was
//! (`fresh`), and an agent that starts a new one by itself is given the same as its recap. A run in the routine's own chat (`run_place`) is that chat's own turn, as before.

use crate::App;
use crate::hub::ChatRow;
use crate::runner::Plan;
use protocol::RoutineSettings;
use std::sync::{PoisonError, Weak};

/// Where a run's agent keeps its files, inside the chat's private folder, apart from the chat's own agent's.
pub const PRIVATE_SUB: &str = "routine";

/// The most a run's session is told of the conversation and of earlier runs, in characters; earlier runs take at most
/// half of it.
const HANDOFF_MAX: usize = 8_000;
/// The most of one message it is told.
const MESSAGE_MAX: usize = 2_000;
/// How many messages are read to choose from.
const MESSAGES_READ: i64 = 40;
/// Earlier runs' answers read to choose from.
const EARLIER_READ: i64 = 6;
/// The most of one run's report the chat's session is told, and of all reports it has not been told yet: past that,
/// the oldest go.
const DIGEST_MAX: usize = 1_500;
const DIGESTS_MAX: usize = 6_000;

/// The chat a run of `run`'s routine writes in when that is not the routine's own, with the routine's id, name,
/// settings and the model of the step at hand.
struct RunPlace {
    routine: String,
    name: String,
    settings: RoutineSettings,
    step_model: Option<String>,
}

async fn place(app: &App, run: &str, chat: &str) -> Option<RunPlace> {
    type Row = (String, String, String, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT o.id, o.name, o.settings, r.step_model FROM routine_runs r JOIN routines o ON o.id = r.routine
          WHERE r.id = ? AND r.chat = ? AND o.chat != r.chat",
    )
    .bind(run)
    .bind(chat)
    .fetch_optional(&app.hub.read)
    .await
    .unwrap_or_else(|e| {
        tracing::error!(run, "cannot read where the run goes on: {e:#}");
        None
    });
    let (routine, name, settings, step_model) = row?;
    Some(RunPlace { routine, name, settings: serde_json::from_str(&settings).unwrap_or_default(), step_model })
}

/// Whether `run` goes on in sessions of its own: it writes in the person's main chat, not the routine's own.
pub async fn apart(app: &App, run: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT 1 FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ? AND r.chat != o.chat")
        .bind(run)
        .fetch_optional(&app.hub.read)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// A turn of a run in a session of its own: the chat as that session sees it, how its agent is made, what it is sent,
/// and the routine's name for the report the chat's session is told.
pub(crate) struct RunTurn {
    pub row: ChatRow,
    pub plan: Plan,
    pub text: String,
    pub name: String,
    /// For a session that goes on: what a new one would be told, should the agent start one in its place.
    pub recap: Option<String>,
    routine: String,
    sent: String,
    _mark: Mark,
}

/// Marks the chat's turn as the run's until dropped, so what decides its steps holds them as the run is held.
struct Mark {
    app: Weak<App>,
    chat: String,
}

impl Drop for Mark {
    fn drop(&mut self) {
        if let Some(app) = self.app.upgrade() {
            app.runners.apart.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.chat);
        }
    }
}

/// The run whose turn goes on in `chat` now in a session of its own, if one does.
pub fn run_now(app: &App, chat: &str) -> Option<String> {
    app.runners.apart.lock().unwrap_or_else(PoisonError::into_inner).get(chat).cloned()
}

/// The session a turn of `run` in `chat` runs in, when it is not the chat's own; `sent` is the run's words for it.
/// The run's first turn starts the session, told what it needs; the later ones go on in it with their words alone.
pub(crate) async fn prepare(app: &App, chat: &ChatRow, run: &str, sent: &str) -> Option<RunTurn> {
    let place = place(app, run, &chat.id).await?;
    let model = place.step_model.or(place.settings.model).filter(|m| !m.trim().is_empty()).and_then(|m| crate::routine_model::suited(&chat.engine, m, &chat.id));
    // Its own model may be at a limit the chat's is not, so the run starts on the account that is free for it.
    let limited = model.as_deref().or(chat.bot.model.as_deref());
    let account = protocol::plan::own_account(&chat.engine).map(|_| crate::turn_trouble::start_account(&app.runners.resting, &chat.engine, &chat.bot, limited, crate::now_ms()));
    let plan = Plan { account, model, private_sub: Some(PRIVATE_SUB), run: Some(run.to_owned()) };
    let kept = session_of(app, run).await;
    let started = kept.is_some();
    let row = ChatRow { session_id: kept.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()), session_started: started, handoff: false, ..chat.clone() };
    app.runners.apart.lock().unwrap_or_else(PoisonError::into_inner).insert(chat.id.clone(), run.to_owned());
    let mark = Mark { app: app.runners.app().as_ref().map(std::sync::Arc::downgrade).unwrap_or_default(), chat: chat.id.clone() };
    let mut turn = RunTurn { row, plan, text: sent.to_owned(), name: place.name, recap: None, routine: place.routine, sent: sent.to_owned(), _mark: mark };
    if started {
        turn.recap = handoff(&earlier_reports(app, &turn.routine).await, &recent(app, &chat.id, &turn.routine).await);
    } else {
        turn.text = first_words(app, chat, &turn).await;
    }
    Some(turn)
}

/// The run's turn started in its session: the run's next turns go on in it.
pub(crate) async fn started(app: &App, run: &str, turn: &RunTurn) {
    if turn.row.session_started {
        return;
    }
    if let Err(e) = sqlx::query("UPDATE routine_runs SET session = ? WHERE id = ?").bind(&turn.row.session_id).bind(run).execute(&mut *app.hub.writer().await).await {
        tracing::error!(run, "cannot keep the run's session: {e:#}");
    }
}

/// Puts the run's turn in a new session, told what the run's first one was: its own could not go on.
pub(crate) async fn fresh(app: &App, chat: &ChatRow, turn: &mut RunTurn) {
    turn.row.session_id = uuid::Uuid::new_v4().to_string();
    turn.row.session_started = false;
    turn.recap = None;
    turn.text = first_words(app, chat, turn).await;
}

/// The session the run's earlier turns went on in, if one did.
async fn session_of(app: &App, run: &str) -> Option<String> {
    sqlx::query_scalar("SELECT session FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&app.hub.read).await.ok().flatten().flatten()
}

/// What a run's new session is sent: the person's notes, what earlier runs reported and the newest of the chat, then
/// the run's words.
async fn first_words(app: &App, chat: &ChatRow, turn: &RunTurn) -> String {
    let earlier = earlier_reports(app, &turn.routine).await;
    let recent = recent(app, &chat.id, &turn.routine).await;
    let text = match handoff(&earlier, &recent) {
        Some(told) => format!("{told}\n\n{}", turn.sent),
        None => turn.sent.clone(),
    };
    crate::turn_context::before(crate::turn_context::block(app, chat).await.as_deref(), &text)
}

/// The newest messages of the chat, oldest first, leaving out this routine's runs, whose answers are told apart, and
/// every run's words, which are a routine's and not the person's.
async fn recent(app: &App, chat: &str, routine: &str) -> Vec<String> {
    type Row = (String, i64, Option<String>, String);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT m.author_kind, COALESCE(m.author_id = c.bot, 0), b.name, m.text FROM messages m JOIN chats c ON c.id = m.chat
           LEFT JOIN bots b ON m.author_kind = 'bot' AND b.id = m.author_id
          WHERE m.chat = ?1 AND m.author_kind <> 'system' AND m.text <> ''
            AND m.rowid > COALESCE((SELECT f.rowid FROM messages f WHERE f.id = c.fresh_from), 0)
            AND NOT EXISTS (SELECT 1 FROM routine_runs r WHERE r.id = substr(m.client_nonce, 1, 36))
            AND NOT EXISTS (SELECT 1 FROM routine_run_turns t JOIN routine_runs r ON r.id = t.run WHERE r.routine = ?2 AND t.turn = m.turn)
          ORDER BY m.created_at DESC, m.id DESC LIMIT ?3",
    )
    .bind(chat)
    .bind(routine)
    .bind(MESSAGES_READ)
    .fetch_all(&app.hub.read)
    .await
    .unwrap_or_else(|e| {
        tracing::error!(chat, "cannot read the chat for a routine's run: {e:#}");
        vec![]
    });
    rows.into_iter()
        .rev()
        .map(|(kind, own, name, text)| {
            let who = match kind.as_str() {
                "bot" if own != 0 => "You".to_owned(),
                "bot" => format!("The bot {}", name.unwrap_or_default()),
                _ => "Person".to_owned(),
            };
            format!("{who}: {}", crate::hub::excerpt(&text, MESSAGE_MAX))
        })
        .collect()
}

/// What the routine's runs answered, newest first: the run's own steps among them, when a new session takes it over.
async fn earlier_reports(app: &App, routine: &str) -> Vec<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT m.text FROM messages m JOIN routine_run_turns t ON t.turn = m.turn JOIN routine_runs r ON r.id = t.run
          WHERE r.routine = ? AND m.author_kind = 'bot' AND m.status = 'done' AND m.text <> ''
          ORDER BY m.created_at DESC LIMIT ?",
    )
    .bind(routine)
    .bind(EARLIER_READ)
    .fetch_all(&app.hub.read)
    .await
    .unwrap_or_else(|e| {
        tracing::error!(routine, "cannot read a routine's earlier runs: {e:#}");
        vec![]
    })
    .into_iter()
    .filter(|t| t.trim() != crate::routines::QUIET)
    .map(|t| crate::hub::excerpt(&t, MESSAGE_MAX))
    .collect()
}

const HEADER: &str = "This routine run has a session of its own: it has not seen your conversation with the person. \
    Below are what earlier runs of this routine reported and the newest messages of the conversation, oldest first, for \
    context: this run does its own work now, as its words ask. When a newer message shows that what the routine asks \
    for is done, has changed or is not possible, say that.";
const EARLIER: &str = "--- Earlier runs of this routine ---";
const RECENT: &str = "--- Newest messages of the conversation ---";
const END: &str = engine::TOLD_END;

/// The text told, newest kept first within [`HANDOFF_MAX`]: `earlier` newest first, `recent` oldest first.
fn handoff(earlier: &[String], recent: &[String]) -> Option<String> {
    let room = HANDOFF_MAX.saturating_sub(HEADER.len() + END.len() + 8);
    let runs = newest(earlier.iter(), room / 2 - EARLIER.len());
    let used = if runs.is_empty() { 0 } else { runs.iter().map(|r| r.len() + 2).sum::<usize>() + EARLIER.len() };
    let said = newest(recent.iter().rev(), room.saturating_sub(used + RECENT.len()));
    if runs.is_empty() && said.is_empty() {
        return None;
    }
    let mut out = vec![HEADER.to_owned()];
    if !runs.is_empty() {
        out.push(EARLIER.to_owned());
        out.extend(runs.into_iter().rev());
    }
    if !said.is_empty() {
        out.push(RECENT.to_owned());
        out.extend(said.into_iter().rev());
    }
    out.push(END.to_owned());
    Some(out.join("\n\n"))
}

/// Takes from `items`, newest first, while they fit in `room`; newest first.
fn newest<'a>(items: impl Iterator<Item = &'a String>, room: usize) -> Vec<String> {
    let mut size = 0;
    let mut kept = vec![];
    for item in items {
        if size + item.len() + 2 > room {
            break;
        }
        size += item.len() + 2;
        kept.push(item.clone());
    }
    kept
}

/// Keeps what a run reported for the chat's own session, within [`DIGESTS_MAX`].
pub(crate) async fn keep_report(app: &App, chat: &str, name: &str, message: &protocol::ChatMessage) {
    let answer = crate::runner::answer_text(message);
    if answer.is_empty() || crate::quiet_hold::is_quiet_answer(&message.parts) {
        return;
    }
    let mut kept = reports(app, chat).await;
    kept.push(format!("[{name}] {}", crate::hub::excerpt(&answer, DIGEST_MAX)));
    while kept.len() > 1 && kept.iter().map(|d| d.len() + 2).sum::<usize>() > DIGESTS_MAX {
        kept.remove(0);
    }
    save(app, chat, &kept).await;
}

async fn reports(app: &App, chat: &str) -> Vec<String> {
    let kept: Option<String> = sqlx::query_scalar("SELECT run_digests FROM chats WHERE id = ?").bind(chat).fetch_optional(&app.hub.read).await.ok().flatten().flatten();
    kept.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default()
}

async fn save(app: &App, chat: &str, kept: &[String]) {
    let value = (!kept.is_empty()).then(|| serde_json::to_string(kept).unwrap_or_default());
    if let Err(e) = sqlx::query("UPDATE chats SET run_digests = ? WHERE id = ?").bind(value).bind(chat).execute(&mut *app.hub.writer().await).await {
        tracing::error!(chat, "cannot keep what routine runs reported: {e:#}");
    }
}

/// What the chat's own session is told of the runs it has not seen, before its next turn's words; none when there
/// were none.
pub async fn reports_note(app: &App, chat: &str) -> Option<String> {
    let kept = reports(app, chat).await;
    (!kept.is_empty()).then(|| {
        format!(
            "Routine runs went on in this chat in sessions of their own; you have not seen them. What they reported, \
             oldest first:\n\n{}\n\nThe chat goes on:",
            kept.join("\n\n")
        )
    })
}

/// The chat's own session was told the reports (or the whole chat): they are not told again.
pub(crate) async fn reports_told(app: &App, chat: &str) {
    save(app, chat, &[]).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runs_session_is_told_the_newest_within_its_room_and_earlier_runs_in_half_of_it() {
        assert_eq!(handoff(&[], &[]), None);
        let recent: Vec<String> = (0..20).map(|i| format!("Person: message {i} {}", "x".repeat(900))).collect();
        let earlier: Vec<String> = (0..6).map(|i| format!("report {i} {}", "y".repeat(1500))).collect();
        let told = handoff(&earlier, &recent).unwrap();
        assert!(told.len() <= HANDOFF_MAX, "{}", told.len());
        assert!(told.contains("message 19") && !told.contains("message 0 "), "the newest messages are kept");
        assert!(told.contains("report 0") && !told.contains("report 5"), "the newest report is kept");
        let at = |s: &str| told.find(s).unwrap();
        assert!(at(EARLIER) < at(RECENT) && at("message 18") < at("message 19"), "oldest first under each heading");
        let reports_room: usize = earlier.iter().filter(|r| told.contains(r.as_str())).map(|r| r.len()).sum();
        assert!(reports_room <= HANDOFF_MAX / 2);
        // Without earlier runs the conversation has all the room.
        let only = handoff(&[], &recent).unwrap();
        assert!(!only.contains(EARLIER) && only.matches("Person:").count() > told.matches("Person:").count());
    }
}
