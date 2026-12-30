//! The goal a bot sets for work of several steps (`set_goal`): a line of what done means, and one to three checks the
//! server can see for itself, such as a file left in the bot's folder or a task opened. As each turn ends the checks
//! are held against what the turn did (`turn_proof`), and stay met once met. A bot that says it is done while a check
//! is still open is woken once more to finish it or say what stops it; no model is asked whether the work is done, and
//! the bot cannot mark a check met by saying so.
//!
//! A goal belongs to the work it was set for: a new message of the person's ends it, as does the person stopping the
//! turn, its one extra turn, and a day passing. It lives in memory; a restart forgets it, which costs at most the
//! extra turn.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use engine::End;
use protocol::{ProofCheck, ProofGoal, ProofItem, ProofKind};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

pub const NAME: &str = "set_goal";
/// The most checks a goal takes: a few things the server can see, not a plan.
const MOST_CHECKS: usize = 3;
const GOAL_MAX: usize = 200;
const PATH_MAX: usize = 300;
/// A goal set and left this long is not the work at hand any more.
const KEPT_MS: i64 = 86_400_000;

struct Goal {
    text: String,
    checks: Vec<ProofCheck>,
    set_at: i64,
    /// The turn that set it: a later turn a person's message started is other work.
    set_in: String,
    /// Set in a turn a person's message started: only then does it earn a turn more.
    by_person: bool,
    /// Whether its one extra turn was given.
    woke: bool,
}

/// Each chat's goal.
static GOALS: LazyLock<Mutex<HashMap<String, Goal>>> = LazyLock::new(Default::default);

fn goals() -> std::sync::MutexGuard<'static, HashMap<String, Goal>> {
    GOALS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "For work of several steps, say what done means before you start: the goal in a line, and one to \
                      three checks the server can see for itself. As your turn ends the server holds the checks against \
                      what the turn did and shows the goal under your answer; if you end while a check is still open, \
                      you are woken once more to finish it or say what stops it. Kinds: `file` (a file you leave changed \
                      in your folder; give its path there), `task` (a task you open), `routine` (a routine you make), \
                      `mail` (mail that goes), `action` (a change through a connection). Setting a goal again \
                      replaces it.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "goal": { "type": "string", "maxLength": GOAL_MAX, "description": "What done means, in a line, in the person's language." },
                "checks": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MOST_CHECKS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "kind": { "type": "string", "enum": ["file", "task", "routine", "mail", "action"] },
                            "path": { "type": "string", "description": "For `file`: its path in your folder, such as `out/report.md`." }
                        },
                        "required": ["kind"]
                    }
                }
            },
            "required": ["goal", "checks"]
        }),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let goal = crate::turn_proof::shown(args.get("goal").and_then(Value::as_str).unwrap_or_default(), GOAL_MAX);
    if goal.is_empty() {
        bail!("goal is needed: what done means, in a line");
    }
    let given = args.get("checks").and_then(Value::as_array).context("checks is needed: one to three things the server can see")?;
    if given.is_empty() || given.len() > MOST_CHECKS {
        bail!("give one to {MOST_CHECKS} checks");
    }
    let checks = given.iter().map(check).collect::<anyhow::Result<Vec<_>>>()?;
    let Some(turn) = app.hub.running_turn(&caller.chat).await else { bail!("a goal is set while your turn runs") };
    // In a group each bot's turn ends on its own; a goal is one bot's work in its own chat.
    if app.hub.chat(&caller.chat).await?.is_none_or(|c| c.group) {
        bail!("a goal is set in your own chat with the person, not in a group");
    }
    let by_person = app.runners.started_by_person(&caller.chat);
    let set_at = crate::now_ms();
    let mut goals = goals();
    // One left a day counts for nothing, and its chat may never have the turn that would take it out.
    goals.retain(|_, g| set_at - g.set_at <= KEPT_MS);
    goals.insert(caller.chat.clone(), Goal { text: goal, checks, set_at, set_in: turn, by_person, woke: false });
    drop(goals);
    Ok("The goal is set. It shows under your answer with its checks as the server sees them as your turn ends. Say \
        you are done only when the work is: an open check gets you one turn more, not the person's trust."
        .into())
}

/// A check as the bot gave it; a file's path is one in the bot's folder, so a check cannot tell it what is outside.
fn check(v: &Value) -> anyhow::Result<ProofCheck> {
    let kind = match v.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "file" => ProofKind::File,
        "task" => ProofKind::Task,
        "routine" => ProofKind::Routine,
        "mail" => ProofKind::Mail,
        "action" => ProofKind::Action,
        other => bail!("a check's kind is file, task, routine, mail or action, not {other:?}"),
    };
    let text = match kind {
        ProofKind::File => {
            let path = v.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("a file check needs the file's path in your folder")?;
            let inside = std::path::Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
            if !inside || path.contains('\\') || path.chars().count() > PATH_MAX {
                bail!("a file check's path is one inside your folder, such as out/report.md");
            }
            Some(path.trim_start_matches("./").to_owned())
        }
        _ => None,
    };
    Ok(ProofCheck { kind, text, met: false })
}

/// As a turn ends: the chat's goal, held against what the turn did, for the line under its answer. A bot that ends
/// done with a check open is woken once more, with the turn's marks.
pub async fn at_end(app: &App, chat: &str, turn: &str, end: &End, did: &[ProofItem]) -> Option<ProofGoal> {
    // A turn going on with one that was cut off or ran out of steps is still the goal's work.
    let person = app.runners.new_work_by_person(chat);
    let now = crate::now_ms();
    let (checks, set_at) = {
        let mut goals = goals();
        let goal = goals.get(chat)?;
        // A new message of the person's is other work; a goal left a day is forgotten.
        if (person && goal.set_in != turn) || now - goal.set_at > KEPT_MS {
            goals.remove(chat);
            return None;
        }
        (goal.checks.clone(), goal.set_at)
    };
    let in_folder = files_changed(app, chat, &checks, set_at).await;
    let (shown, wake) = {
        let mut goals = goals();
        let goal = goals.get_mut(chat)?;
        for (c, in_folder) in goal.checks.iter_mut().zip(in_folder) {
            c.met = c.met || in_folder || did.iter().any(|i| i.kind == c.kind && (c.text.is_none() || c.text.as_deref() == Some(i.text.as_str())));
        }
        let shown = ProofGoal { text: goal.text.clone(), checks: goal.checks.clone() };
        let open = goal.checks.iter().any(|c| !c.met);
        // Ended: all met, the person stopped it, or its turn more is spent. A failed turn may still go on.
        let wake = open && matches!(end, End::Done) && !goal.woke && goal.by_person;
        if !open || matches!(end, End::Stopped) || (goal.woke && !matches!(end, End::Failed(_))) {
            goals.remove(chat);
        } else if wake {
            goal.woke = true;
        }
        (shown, wake)
    };
    if wake {
        let marks = app.runners.marks(chat);
        let open: Vec<String> = shown.checks.iter().filter(|c| !c.met).map(|c| c.text.clone().unwrap_or_else(|| format!("{:?}", c.kind).to_lowercase())).collect();
        let prompt = format!(
            "You ended your turn with your goal not met. Goal: {}\nStill open: {}\nGo on with the work until it is met, or say plainly what stops you.",
            shown.text,
            open.join(", ")
        );
        if !may_wake(app, chat, turn).await || !crate::proactivity::goal_goes_on(app, chat, &shown.text, &prompt).await {
            return Some(shown);
        }
        let Some(app) = app.runners.app() else { return Some(shown) };
        let chat = chat.to_owned();
        tokio::spawn(async move {
            let Ok(Some(row)) = app.hub.chat(&chat).await else { return };
            tracing::info!(chat, bot = row.bot.id, "a turn ended with its goal open; the bot goes on once");
            app.runners.send(&row, crate::runner::Command::Wake { prompt, marks }).await;
        });
    }
    Some(shown)
}

/// The chat was deleted: no turn of it ends any more.
pub(crate) fn chat_gone(chat: &str) {
    goals().remove(chat);
}

/// For each check, whether it is a file in the bot's folder changed since the goal was set: a turn that goes on by
/// itself takes no look at the folder (`turn_files`), so its files are found this way.
async fn files_changed(app: &App, chat: &str, checks: &[ProofCheck], set_at: i64) -> Vec<bool> {
    let folder = match app.hub.chat(chat).await {
        Ok(Some(row)) => crate::turn_files::folder_of(app, &row),
        _ => None,
    };
    let since = std::time::UNIX_EPOCH + std::time::Duration::from_millis(u64::try_from(set_at).unwrap_or(0));
    checks
        .iter()
        .map(|c| {
            let (Some(folder), ProofKind::File, Some(path)) = (&folder, c.kind, &c.text) else { return false };
            std::fs::metadata(folder.join(path)).ok().filter(std::fs::Metadata::is_file).and_then(|m| m.modified().ok()).is_some_and(|t| t >= since)
        })
        .collect()
}

/// Only where a person waits on the work and may see it go on: not a guest's chat, a routine's trial or a run someone
/// else's words started; nor while the server closes, nor past the bot's turns that go on by themselves this hour.
/// Nor once the person wrote again while the turn ran: their message goes first and is other work.
async fn may_wake(app: &App, chat: &str, turn: &str) -> bool {
    let Ok(Some(row)) = app.hub.chat(chat).await else { return false };
    let wrote: Result<Option<i64>, _> = sqlx::query_scalar(
        "SELECT 1 FROM messages m JOIN turns t ON t.id = ? WHERE m.chat = t.chat AND m.author_kind = 'person' AND m.created_at > t.started_at LIMIT 1",
    )
    .bind(turn)
    .fetch_optional(&app.hub.read)
    .await;
    row.guest.is_none()
        // The goal the person set goes on by itself already.
        && !app.goals.has(chat)
        && matches!(wrote, Ok(None))
        && app.runners.app().is_some()
        && !matches!(crate::routine_trials::look_of_chat(app, chat).await, Ok(Some(_)) | Err(_))
        && !crate::routine_outside::holds(app, chat).await
        && crate::out_of_steps::may_go_on(&row.bot.id)
}
