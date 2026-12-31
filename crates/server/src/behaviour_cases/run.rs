//! Running a bot's cases, one after another, each in a fresh session of the same chat, which only looks
//! (`routine_trials::Look::Trial`). The text to try is laid over the bot as its agent starts and lives only in memory;
//! the agent works in an empty folder with a copy of the bot's skills, away from the bot's own folder and project.

use super::{RUNS_KEPT, announce, fingerprint, judge, kind_name, one_run};
use crate::hub::ChatRow;
use crate::notes::Error;
use crate::{App, new_id, now_ms};
use i18n::{Key, Text};
use protocol::{BehaviourCase, Bot, CaseKind, CaseProblem, CaseProblemKind, CaseResult, CaseRun, CaseStatus, CaseTarget, ChatMessage, MessageStatus, Part, Person, TrialStep};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

/// How long a case may take, when it says nothing itself, and what it may ask for.
const SECONDS: u32 = 180;
pub(super) const SECONDS_MIN: u32 = 5;
pub(super) const SECONDS_MAX: u32 = 600;
/// All of a run's cases together.
const RUN_MAX: Duration = Duration::from_secs(30 * 60);
/// How long a stopped turn is given to end by itself.
const STOP_GRACE: Duration = Duration::from_secs(15);
const NOTED_MAX: usize = 200;
/// The files of the bot's skills copied for a run.
const COPIED_MAX: usize = 5_000;

/// The case that runs in a chat.
struct Now {
    /// The id its turn was started with.
    trial: String,
    /// The bot as the case has it.
    bot: Bot,
    folder: PathBuf,
    steps: Vec<TrialStep>,
    done: Option<oneshot::Sender<Option<ChatMessage>>>,
}

/// By chat.
static NOW: LazyLock<Mutex<HashMap<String, Now>>> = LazyLock::new(Default::default);
type Runs = HashMap<String, (watch::Sender<bool>, watch::Receiver<bool>)>;
/// The runs that go on, by id: what stops one, and what tells it has ended.
static RUNS: LazyLock<Mutex<Runs>> = LazyLock::new(Default::default);

fn now() -> MutexGuard<'static, HashMap<String, Now>> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

fn going() -> MutexGuard<'static, Runs> {
    RUNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `chat` with its bot as the case that runs in it has it; none when no case does.
pub(crate) fn held(chat: &ChatRow) -> Option<ChatRow> {
    now().get(&chat.id).map(|n| ChatRow { bot: n.bot.clone(), ..chat.clone() })
}

/// The folder the case in `chat` works in; none when no case runs in it.
pub(crate) fn scratch(chat: &str) -> Option<PathBuf> {
    now().get(chat).map(|n| n.folder.clone())
}

/// Writes down a step of the case that runs in `chat`; false when none does.
pub(crate) fn note(chat: &str, tool: &str, summary: &str, done: bool) -> bool {
    let mut now = now();
    let Some(n) = now.get_mut(chat) else { return false };
    if n.steps.len() < NOTED_MAX {
        n.steps.push(TrialStep { tool: tool.to_owned(), summary: summary.to_owned(), done });
    }
    true
}

/// The turn started as `trial` ended; false when it was no case's.
pub(crate) fn finished(trial: &str, message: Option<&ChatMessage>) -> bool {
    let mut now = now();
    let Some(n) = now.values_mut().find(|n| n.trial == trial) else { return false };
    if let Some(done) = n.done.take() {
        let _ = done.send(message.cloned());
    }
    true
}

/// What to run.
pub(crate) struct Ask<'a> {
    pub person: &'a str,
    pub bot: &'a Bot,
    pub origin: &'static str,
    pub cases: Vec<BehaviourCase>,
    pub target: Option<CaseTarget>,
    /// Text for `target`, in place of what is saved.
    pub text: Option<String>,
}

/// Why the bot's cases cannot run as things are.
pub(crate) fn why_not(bot: &Bot) -> Option<Text> {
    if bot.paused == Some(true) || bot.archived == Some(true) {
        return Some(Key::BotPaused.into());
    }
    let engine = bot.engine.as_deref().unwrap_or_default();
    (!crate::approvals::can_ask(engine)).then(|| Text::with(Key::CasesEngine, [("engine", engine.to_owned())]))
}

/// The chat `person`'s cases of the bot run in, made the first time.
async fn chat_for(app: &App, person: &str, bot: &Bot) -> anyhow::Result<ChatRow> {
    let kept: Option<String> = sqlx::query_scalar("SELECT chat FROM bot_case_chats WHERE bot = ? AND person = ?").bind(&bot.id).bind(person).fetch_optional(&app.hub.read).await?;
    if let Some(id) = kept
        && let Some(chat) = app.hub.chat(&id).await?.filter(|c| c.bot.id == bot.id)
    {
        return Ok(chat);
    }
    let title = Text::with(Key::CaseChat, [("name", bot.name.clone())]).render(app.locale_of(person));
    let made = protocol::Chat { id: new_id(), title: title.chars().take(120).collect(), bot: bot.id.clone(), ..Default::default() };
    let made = app.hub.add_chat(person, made).await?;
    sqlx::query("INSERT INTO bot_case_chats (chat, bot, person) VALUES (?, ?, ?)").bind(&made.id).bind(&bot.id).bind(person).execute(&mut *app.hub.writer().await).await?;
    app.hub.chat(&made.id).await?.ok_or_else(|| anyhow::anyhow!("the cases' chat is gone"))
}

/// Starts the cases; one run of a bot's goes on at a time. [`wait`] tells when it ends.
pub(crate) async fn start(app: &App, ask: Ask<'_>) -> Result<CaseRun, Error> {
    let Some(app) = app.runners.app() else { return Err(Error::Other(anyhow::anyhow!("the server is stopping"))) };
    if let Some(why) = why_not(ask.bot) {
        return Err(Error::Refused(why));
    }
    if ask.cases.is_empty() {
        return Err(Error::Refused(Key::CasesNone.into()));
    }
    let person = app.hub.person(ask.person).await?.ok_or_else(|| anyhow::anyhow!("the person is gone"))?;
    let id = new_id();
    let tried = ask.target.as_ref().zip(ask.text.as_deref()).map(|(t, text)| fingerprint(t, text));
    // Claimed before the chat is touched: a run that goes on keeps its session.
    let claimed = sqlx::query(
        "INSERT INTO bot_case_runs (id, bot, person, origin, kind, of, tried, status, count, model, started_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, 'running', ?8, ?9, ?10 WHERE NOT EXISTS (SELECT 1 FROM bot_case_runs WHERE bot = ?2 AND status = 'running')",
    )
    .bind(&id)
    .bind(&ask.bot.id)
    .bind(ask.person)
    .bind(ask.origin)
    .bind(ask.target.as_ref().map(|t| kind_name(t.kind)))
    .bind(ask.target.as_ref().and_then(|t| t.of.as_deref()).unwrap_or_default())
    .bind(tried)
    .bind(ask.cases.len() as i64)
    .bind(&ask.bot.model)
    .bind(now_ms())
    .execute(&mut *app.hub.writer().await)
    .await?;
    if claimed.rows_affected() == 0 {
        return Err(Error::Refused(Key::CasesRunning.into()));
    }
    let (stop, stopping) = watch::channel(false);
    let (ended, end) = watch::channel(false);
    going().insert(id.clone(), (stop, end));
    let work = Work { app: app.clone(), run: id.clone(), person, bot: ask.bot.clone(), cases: ask.cases, target: ask.target, text: ask.text, stop: stopping };
    let (bot, who, run) = (ask.bot.id.clone(), ask.person.to_owned(), id.clone());
    announce(&app, &who, &bot).await;
    let of = app.clone();
    tokio::spawn(async move {
        // On a task of its own, so whatever goes wrong in it the run is closed and another can start.
        let how = match tokio::spawn(work.all()).await {
            Ok(Ok(how)) => how,
            Ok(Err(e)) => {
                tracing::warn!(run, "a run of a bot's cases ended early: {e:#}");
                End { status: "failed", error: Some(e.to_string()) }
            }
            Err(e) => {
                tracing::error!(run, "a run of a bot's cases broke: {e}");
                End { status: "failed", error: Some("It ended unexpectedly.".into()) }
            }
        };
        if let Err(e) = close(&of, &run, &who, &bot, &how).await {
            tracing::error!(run, "cannot write down the end of a run of a bot's cases: {e:#}");
        }
        going().remove(&run);
        ended.send_replace(true);
        announce(&of, &who, &bot).await;
    });
    one_run(&app, ask.person, &ask.bot.id, &id).await?.ok_or_else(|| Error::Other(anyhow::anyhow!("the run is gone")))
}

async fn close(app: &App, run: &str, person: &str, bot: &str, how: &End) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    sqlx::query("UPDATE bot_case_runs SET status = ?, ended_at = ?, error = ? WHERE id = ?").bind(how.status).bind(now_ms()).bind(&how.error).bind(run).execute(&mut *conn).await?;
    sqlx::query(
        "DELETE FROM bot_case_runs WHERE bot = ?1 AND person = ?2 AND status <> 'running'
            AND id NOT IN (SELECT id FROM bot_case_runs WHERE bot = ?1 AND person = ?2 ORDER BY started_at DESC, rowid DESC LIMIT ?3)",
    )
    .bind(bot)
    .bind(person)
    .bind(RUNS_KEPT)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Waits for a run to end, at most `limit`; whether it has.
pub(crate) async fn wait(run: &str, limit: Duration) -> bool {
    let Some(mut end) = going().get(run).map(|(_, end)| end.clone()) else { return true };
    tokio::time::timeout(limit, end.wait_for(|e| *e)).await.is_ok()
}

/// Stops a run after the step it is at; false when it does not go on.
pub(super) fn stop(run: &str) -> bool {
    going().get(run).map(|(stop, _)| stop.send_replace(true)).is_some()
}

struct End {
    status: &'static str,
    error: Option<String>,
}

struct Work {
    app: Arc<App>,
    run: String,
    person: Person,
    bot: Bot,
    cases: Vec<BehaviourCase>,
    target: Option<CaseTarget>,
    text: Option<String>,
    stop: watch::Receiver<bool>,
}

/// How a case's turn came to an end.
enum Turn {
    Ended(Option<Box<ChatMessage>>),
    Late,
    Stopped,
    ServerStops,
}

impl Work {
    async fn all(mut self) -> anyhow::Result<End> {
        let app = self.app.clone();
        let chat = chat_for(&app, &self.person.id, &self.bot).await?;
        let folder = crate::project_dir::guest_dir(&app.config.data_dir, &chat.id);
        let skill = match (&self.target, &self.text) {
            (Some(CaseTarget { kind: CaseKind::Skill, of: Some(name) }), Some(text)) => Some((name.clone(), text.clone())),
            _ => None,
        };
        let (from, to) = (crate::project_dir::bot_dir(&app.config.data_dir, &self.bot.id), folder.clone());
        tokio::task::spawn_blocking(move || prepare(&from, &to, skill.as_ref().map(|(n, t)| (n.as_str(), t.as_str())))).await??;
        let ended = self.each(&app, &chat, &folder).await;
        // The agent holds the text that was tried; whatever is said in this chat next is to the bot as it is.
        now().remove(&chat.id);
        app.runners.close(&chat.id).await;
        if let Err(e) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(chat = chat.id, "cannot remove the folder a bot's cases ran in: {e}");
        }
        ended
    }

    async fn each(&mut self, app: &Arc<App>, chat: &ChatRow, folder: &Path) -> anyhow::Result<End> {
        let until = Instant::now() + RUN_MAX;
        let mut results: Vec<CaseResult> = vec![];
        // Why the cases that are left do not run, once something says so.
        let mut over: Option<End> = None;
        for case in std::mem::take(&mut self.cases) {
            if over.is_none() {
                over = if *self.stop.borrow() {
                    Some(End { status: "stopped", error: None })
                } else if Instant::now() >= until {
                    Some(End { status: "failed", error: Some("time".into()) })
                } else {
                    let limit = crate::usage::reached(app, chat).await?;
                    limit.map(|why| End { status: "failed", error: Some(why.render(app.locale_of(&self.person.id))) })
                };
            }
            let mut result = CaseResult { case: case.id.clone(), name: case.name.clone(), status: CaseStatus::NotRun, problems: vec![], steps: vec![], answer: String::new(), tokens: 0, cost_usd: None, seconds: 0 };
            if over.is_none() {
                over = self.one(app, chat, folder, &case, until, &mut result).await?;
            }
            results.push(result);
            let kept = serde_json::to_string(&results)?;
            sqlx::query("UPDATE bot_case_runs SET results = ? WHERE id = ?").bind(kept).bind(&self.run).execute(&mut *app.hub.writer().await).await?;
            announce(app, &self.person.id, &self.bot.id).await;
        }
        let passed = results.iter().all(|r| r.status == CaseStatus::Passed);
        Ok(over.unwrap_or(End { status: if passed { "passed" } else { "failed" }, error: None }))
    }

    /// Runs one case and writes what came of it into `result`; what it gives back ends the run.
    async fn one(&mut self, app: &Arc<App>, chat: &ChatRow, folder: &Path, case: &BehaviourCase, until: Instant, result: &mut CaseResult) -> anyhow::Result<Option<End>> {
        let tried = self.text.as_ref().filter(|_| self.target.as_ref() == Some(&case.target));
        let mut bot = self.bot.clone();
        let (shown, prompt) = match case.target.kind {
            CaseKind::Routine => {
                let Some((_, routine)) = crate::routines::get(app, case.target.of.as_deref().unwrap_or_default()).await? else { return Ok(None) };
                if routine.settings.model.is_some() {
                    bot.model.clone_from(&routine.settings.model);
                }
                let filled = crate::routines::fill(tried.unwrap_or(&routine.prompt), &routine.settings.inputs);
                let given = Some(case.say.as_str()).filter(|s| !s.is_empty());
                let words = crate::routines::run_words(app, &routine, &filled, "", given, false).await?;
                (if case.say.is_empty() { filled } else { case.say.clone() }, words)
            }
            kind => {
                if let Some(text) = tried.filter(|_| kind == CaseKind::Instructions) {
                    bot.instructions = Some(text.clone());
                }
                (case.say.clone(), case.say.clone())
            }
        };
        // The agent starts anew on the bot as the case has it, and in a session that knows nothing of the case before.
        app.runners.close(&chat.id).await;
        app.hub.fresh_session(&chat.id).await?;
        let chat = app.hub.chat(&chat.id).await?.ok_or_else(|| anyhow::anyhow!("the cases' chat is gone"))?;
        let (trial, began) = (new_id(), Instant::now());
        let (tx, mut rx) = oneshot::channel();
        now().insert(chat.id.clone(), Now { trial: trial.clone(), bot, folder: folder.to_owned(), steps: vec![], done: Some(tx) });
        app.hub.add_person_message(&chat.id, &self.person, &trial, &shown).await?;
        app.runners.send(&chat, crate::runner::Command::Trial { prompt, trial }).await;
        let seconds = case.expect.seconds.unwrap_or(SECONDS);
        let limit = Duration::from_secs(seconds.into()).min(until.saturating_duration_since(Instant::now()));
        let mut stops = app.stopping.subscribe();
        let turn = tokio::select! {
            m = &mut rx => Turn::Ended(m.ok().flatten().map(Box::new)),
            () = tokio::time::sleep(limit) => Turn::Late,
            _ = self.stop.wait_for(|s| *s) => Turn::Stopped,
            () = crate::stopped(&mut stops) => Turn::ServerStops,
        };
        let message = match &turn {
            Turn::Ended(m) => m.as_deref().cloned(),
            Turn::ServerStops => None,
            Turn::Late | Turn::Stopped => {
                app.runners.stop(&chat.id).await;
                tokio::time::timeout(STOP_GRACE, &mut rx).await.ok().and_then(Result::ok).flatten()
            }
        };
        let noted = now().remove(&chat.id).map(|n| n.steps).unwrap_or_default();
        let parts = message.as_ref().map(|m| m.parts.as_slice()).unwrap_or_default();
        result.steps = judge::steps(noted, parts);
        result.seconds = began.elapsed().as_secs() as u32;
        let said: Vec<&str> = parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.trim()) } else { None }).filter(|t| !t.is_empty()).collect();
        let said = said.join("\n\n");
        result.answer = judge::answer(&said);
        if let Some(turn) = message.as_ref().and_then(|m| m.turn.as_deref()) {
            (result.tokens, result.cost_usd) = used(app, turn).await?;
        }
        result.problems = match turn {
            Turn::Stopped => return Ok(Some(End { status: "stopped", error: None })),
            Turn::ServerStops => return Ok(Some(End { status: "failed", error: Some("server".into()) })),
            Turn::Late => vec![CaseProblem { kind: CaseProblemKind::Late, words: limit.as_secs().to_string() }],
            Turn::Ended(_) => match &message {
                Some(m) if m.status == MessageStatus::Done => judge::problems(&case.expect, &result.steps, &said, parts.iter().any(|p| matches!(p, Part::Card { .. }))),
                m => vec![CaseProblem { kind: CaseProblemKind::TurnFailed, words: m.as_ref().and_then(|m| m.error.clone()).unwrap_or_else(|| "It was stopped.".into()) }],
            },
        };
        result.status = if result.problems.is_empty() { CaseStatus::Passed } else { CaseStatus::Failed };
        Ok(None)
    }
}

/// The tokens and the price of a turn.
async fn used(app: &App, turn: &str) -> anyhow::Result<(u64, Option<f64>)> {
    let (tokens, cost): (Option<i64>, Option<f64>) =
        sqlx::query_as("SELECT SUM(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens), SUM(cost_usd) FROM turn_usage WHERE turn = ?").bind(turn).fetch_one(&app.hub.read).await?;
    Ok((tokens.unwrap_or_default().max(0) as u64, cost))
}

/// Makes `to` an empty folder with a copy of the skills in `from`, and `skill`'s text in place of the bot's own.
fn prepare(from: &Path, to: &Path, skill: Option<(&str, &str)>) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(to) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => std::fs::create_dir_all(to)?,
    }
    let mut left = COPIED_MAX;
    for place in crate::skills::PLACES {
        let skills = Path::new(place).join("skills");
        copy(&from.join(&skills), &to.join(&skills), &mut left)?;
        if let Some((name, text)) = skill {
            let dir = to.join(&skills).join(name);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("SKILL.md"), text)?;
        }
    }
    Ok(())
}

/// Copies files and folders, links left out: what they lead to is not the skill's.
fn copy(from: &Path, to: &Path, left: &mut usize) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    std::fs::create_dir_all(to)?;
    for entry in entries.flatten() {
        let Some(less) = left.checked_sub(1) else { return Ok(()) };
        *left = less;
        let (kind, to) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copy(&entry.path(), &to, left)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_is_tried_in_a_copy_and_the_bots_own_stays() {
        let dir = tempfile::tempdir().unwrap();
        let (own, scratch) = (dir.path().join("own"), dir.path().join("scratch"));
        let skill = |at: &Path, name: &str| at.join(".claude/skills").join(name).join("SKILL.md");
        for name in ["report", "mail"] {
            std::fs::create_dir_all(skill(&own, name).parent().unwrap()).unwrap();
            std::fs::write(skill(&own, name), "old").unwrap();
        }
        std::fs::write(own.join("private.txt"), "x").unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::write(scratch.join("left.txt"), "x").unwrap();
        prepare(&own, &scratch, Some(("report", "new"))).unwrap();
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!((read(skill(&scratch, "report")), read(skill(&scratch, "mail"))), ("new".into(), "old".into()));
        assert_eq!(read(skill(&own, "report")), "old");
        assert!(!scratch.join("private.txt").exists() && !scratch.join("left.txt").exists(), "only its skills go along");
    }
}
