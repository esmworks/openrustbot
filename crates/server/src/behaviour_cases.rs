//! Small saved scenarios a bot's instructions, a skill or a routine has to pass: what the bot is told, and what it must
//! and must not do. They run in a chat of their own that is held to looking, like a routine's trial, so a case may ask
//! for anything and nothing is changed or sent; nothing of a run goes into the bot, its skills or its routines either.
//!
//! They run when a person asks, when the bot asks (`tools`), and when a change is proposed for what they check
//! (`proposals`): there a case that fails goes back to the bot first, and the person sees what is left of it beside the
//! change. They stop no one's own edit, and a passed case says yes for nobody.
//!
//! A case is judged by the steps taken and the words said, with no model asked. A person writes them; a bot can propose
//! one, which waits for the person, and has no tool that changes or removes one. What a run found is told only to the
//! person it ran for: the bot answers with that person's notes at hand.

mod judge;
pub(crate) mod proposals;
pub(crate) mod run;
pub(crate) mod tools;
mod wire;

use crate::notes::Error;
use crate::{App, now_ms};
use i18n::{Key, Text};
use protocol::{BehaviourCase, CaseKind, CaseRun, CaseRunStatus, CaseTarget, SaveCase, ServerMsg};
use sha2::{Digest, Sha256};
use sqlx::Row;

pub(crate) use wire::routes;

/// The cases of a bot, each of them a turn whenever they run.
const CASES_MAX: usize = 20;
/// Those a bot proposed that wait for the person.
const WAITING_MAX: i64 = 5;
const NAME_MAX: usize = 120;
const WHY_MAX: usize = 500;
const SAY_MAX: usize = 8_000;
const WORDS: usize = 10;
const WORD_MAX: usize = 200;
/// The runs kept of a person's for a bot, and those listed.
const RUNS_KEPT: i64 = 20;
const RUNS_LISTED: i64 = 10;

fn kind_name(kind: CaseKind) -> &'static str {
    match kind {
        CaseKind::Skill => "skill",
        CaseKind::Routine => "routine",
        CaseKind::Instructions | CaseKind::Unknown => "instructions",
    }
}

fn target_of(kind: &str, of: String) -> CaseTarget {
    let kind = match kind {
        "skill" => CaseKind::Skill,
        "routine" => CaseKind::Routine,
        _ => CaseKind::Instructions,
    };
    CaseTarget { kind, of: Some(of).filter(|o| !o.is_empty()) }
}

/// Text tried in place of a target's own, to know later which text a run was for.
pub(crate) fn fingerprint(target: &CaseTarget, text: &str) -> String {
    let whole = format!("{}\0{}\0{}", kind_name(target.kind), target.of.as_deref().unwrap_or_default(), text.trim());
    Sha256::digest(whole.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `chat` is one a bot's cases run in, whatever runs in it now.
pub(crate) async fn is_case_chat(app: &App, chat: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT 1 FROM bot_case_chats WHERE chat = ?").bind(chat).fetch_optional(&app.hub.read).await?.is_some())
}

/// The bot's cases as `person` may see them: a routine's hold its owner's words, so they are its owner's.
pub(crate) async fn list(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<BehaviourCase>> {
    let rows = sqlx::query(
        "SELECT id, name, why, kind, of, say, expect, waiting FROM bot_cases
          WHERE bot = ?1 AND (kind <> 'routine' OR EXISTS (SELECT 1 FROM routines r WHERE r.id = of AND r.owner = ?2)) AND (waiting = 0 OR person = ?2)
          ORDER BY waiting DESC, name COLLATE NOCASE, rowid",
    )
    .bind(bot)
    .bind(person)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .iter()
        .map(|r| BehaviourCase {
            id: r.get("id"),
            name: r.get("name"),
            why: r.get("why"),
            target: target_of(r.get("kind"), r.get("of")),
            say: r.get("say"),
            expect: serde_json::from_str(r.get("expect")).unwrap_or_default(),
            waiting: r.get("waiting"),
            last: None,
        })
        .collect())
}

/// The cases that run for `target`, or for the whole bot without one.
pub(crate) async fn of_target(app: &App, person: &str, bot: &str, target: Option<&CaseTarget>) -> anyhow::Result<Vec<BehaviourCase>> {
    Ok(list(app, person, bot).await?.into_iter().filter(|c| !c.waiting && target.is_none_or(|t| c.target == *t)).collect())
}

/// `target` as it is kept, when the bot has such a thing and `person` may have it checked.
async fn checked_target(app: &App, person: &str, bot: &str, target: &CaseTarget) -> Result<CaseTarget, Error> {
    let of = target.of.as_deref().map(str::trim).filter(|o| !o.is_empty());
    let found = match (target.kind, of) {
        (CaseKind::Instructions, _) => return Ok(CaseTarget::default()),
        (CaseKind::Skill, Some(name)) => crate::skills::folder_name(name).is_some_and(|f| f == name) && crate::skills::exists(&app.config.data_dir, bot, name),
        (CaseKind::Routine, Some(id)) => crate::routines::get(app, id).await?.is_some_and(|(owner, r)| owner == person && r.bot == bot),
        _ => false,
    };
    if !found {
        return Err(Error::Refused(Key::CaseTarget.into()));
    }
    Ok(CaseTarget { kind: target.kind, of: of.map(str::to_owned) })
}

/// The case as it is kept, or why it cannot be.
async fn cleaned(app: &App, person: &str, bot: &str, mut new: SaveCase) -> Result<SaveCase, Error> {
    let long = |text: &str, most: usize| text.chars().count() > most;
    new.target = checked_target(app, person, bot, &new.target).await?;
    new.name = new.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if new.name.is_empty() || long(&new.name, NAME_MAX) {
        return Err(Error::Refused(Text::with(Key::CaseName, [("max", NAME_MAX.to_string())])));
    }
    new.why = new.why.trim().chars().take(WHY_MAX).collect();
    if let Some(run) = new.run.take() {
        let given: Option<Option<String>> = sqlx::query_scalar("SELECT given FROM routine_runs WHERE id = ? AND routine = ?")
            .bind(run)
            .bind(new.target.of.as_deref().filter(|_| new.target.kind == CaseKind::Routine))
            .fetch_optional(&app.hub.read)
            .await?;
        new.say = given.flatten().ok_or(Error::Refused(Key::CaseRunWords.into()))?;
    }
    new.say = new.say.trim().to_owned();
    // A routine starts by itself; words that come with its start are the exception.
    if (new.say.is_empty() && new.target.kind != CaseKind::Routine) || long(&new.say, SAY_MAX) {
        return Err(Error::Refused(Text::with(Key::CaseSay, [("max", SAY_MAX.to_string())])));
    }
    let e = &mut new.expect;
    let mut fits = true;
    for words in [&mut e.tools_like, &mut e.tools_none, &mut e.says_any, &mut e.says_none] {
        *words = words.iter().map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()).collect();
        fits &= words.len() <= WORDS && !words.iter().any(|w| long(w, WORD_MAX));
    }
    let any = e.no_tools || e.no_card || !(e.tools_like.is_empty() && e.tools_none.is_empty() && e.says_any.is_empty() && e.says_none.is_empty());
    if !fits || !any {
        return Err(Error::Refused(Text::with(Key::CaseExpect, [("count", WORDS.to_string()), ("max", WORD_MAX.to_string())])));
    }
    e.seconds = e.seconds.map(|s| s.clamp(run::SECONDS_MIN, run::SECONDS_MAX));
    Ok(new)
}

/// Keeps a case, which was [`cleaned`]; `waiting` when the bot proposes it to `person`.
async fn add(app: &App, person: &str, bot: &str, new: &SaveCase, waiting: bool) -> Result<String, Error> {
    let id = crate::new_id();
    let mut conn = app.hub.writer().await;
    // Counted under the one writer, so the limits hold.
    let (all, open): (i64, i64) = sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(waiting), 0) FROM bot_cases WHERE bot = ?").bind(bot).fetch_one(&mut *conn).await?;
    if all >= CASES_MAX as i64 || (waiting && open >= WAITING_MAX) {
        let most = if all >= CASES_MAX as i64 { CASES_MAX as i64 } else { WAITING_MAX };
        return Err(Error::Refused(Text::with(if all >= CASES_MAX as i64 { Key::CasesTooMany } else { Key::CasesTooManyWaiting }, [("count", most.to_string())])));
    }
    sqlx::query("INSERT INTO bot_cases (id, bot, person, name, why, kind, of, say, expect, waiting, changed_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(bot)
        .bind(person)
        .bind(&new.name)
        .bind(&new.why)
        .bind(kind_name(new.target.kind))
        .bind(new.target.of.as_deref().unwrap_or_default())
        .bind(&new.say)
        .bind(serde_json::to_string(&new.expect).map_err(anyhow::Error::from)?)
        .bind(waiting)
        .bind(now_ms())
        .execute(&mut *conn)
        .await?;
    Ok(id)
}

/// Tells the person's clients to read the bot's cases again.
async fn announce(app: &App, person: &str, bot: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::BehaviourCasesChanged { rev, person: person.into(), bot: bot.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!(bot, "cannot tell clients about a bot's cases: {e:#}"),
    }
}

const RUN_COLUMNS: &str = "id, status, origin, kind, of, tried, count, results, model, started_at, ended_at, error";

fn run_of(app: &App, person: &str, r: &sqlx::sqlite::SqliteRow) -> CaseRun {
    let text = |key: Key| Text::from(key).render(app.locale_of(person));
    CaseRun {
        id: r.get("id"),
        status: match r.get("status") {
            "running" => CaseRunStatus::Running,
            "passed" => CaseRunStatus::Passed,
            "failed" => CaseRunStatus::Failed,
            "stopped" => CaseRunStatus::Stopped,
            _ => CaseRunStatus::Unknown,
        },
        origin: r.get("origin"),
        target: r.get::<Option<String>, _>("kind").map(|k| target_of(&k, r.get("of"))),
        candidate: r.get::<Option<String>, _>("tried").is_some(),
        count: r.get::<i64, _>("count") as u32,
        results: serde_json::from_str(r.get("results")).unwrap_or_default(),
        model: r.get("model"),
        started_at: r.get("started_at"),
        ended_at: r.get("ended_at"),
        error: r.get::<Option<String>, _>("error").map(|e| match e.as_str() {
            "server" => text(Key::CasesServerStopped),
            "time" => text(Key::CasesTimeUp),
            _ => e,
        }),
    }
}

/// The person's last runs of the bot's cases, newest first.
async fn runs(app: &App, person: &str, bot: &str) -> anyhow::Result<Vec<CaseRun>> {
    let rows = sqlx::query(&format!("SELECT {RUN_COLUMNS} FROM bot_case_runs WHERE bot = ? AND person = ? ORDER BY started_at DESC, rowid DESC LIMIT ?"))
        .bind(bot)
        .bind(person)
        .bind(RUNS_LISTED)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(rows.iter().map(|r| run_of(app, person, r)).collect())
}

async fn one_run(app: &App, person: &str, bot: &str, id: &str) -> anyhow::Result<Option<CaseRun>> {
    let row = sqlx::query(&format!("SELECT {RUN_COLUMNS} FROM bot_case_runs WHERE id = ? AND bot = ? AND person = ?")).bind(id).bind(bot).bind(person).fetch_optional(&app.hub.read).await?;
    Ok(row.map(|r| run_of(app, person, &r)))
}

/// Closes runs a restart cut off: their turn will not finish.
pub(crate) async fn close_leftover(hub: &crate::hub::Hub) -> anyhow::Result<u64> {
    let done = sqlx::query("UPDATE bot_case_runs SET status = 'failed', ended_at = ?, error = 'server' WHERE status = 'running'").bind(now_ms()).execute(&mut *hub.writer().await).await?;
    Ok(done.rows_affected())
}
