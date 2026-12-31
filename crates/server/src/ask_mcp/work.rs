//! What a key with the `tasks` or `routines` scope starts: a task, a comment on one, a run of a routine, and the waits
//! for them. All of it goes the way it does in the app, with the bot's approvals, limits and pause; nothing here
//! closes, changes or deletes a task or a routine, or answers a card.
//!
//! The words come from a program that may have read a page written to steer it. A routine's run holds what changes
//! something for the person's yes (`routine_outside`), and a task's bot changes no note, routine or setting from them
//! (`asked_words`).

use super::{Call, put, read, refused, words};
use crate::App;
use crate::api::Failure;
use protocol::{EventOutcome, KeyScope, NewTask, RoutineEvent, RoutineInput, RunStatus, Task, TaskPriority, TaskStatus};
use serde_json::{Value, json};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Writes down that `key` made `target`, or wrote on it.
async fn made(app: &App, key: &str, kind: &str, target: &str) -> anyhow::Result<()> {
    sqlx::query("INSERT OR IGNORE INTO ask_key_made (key, kind, target, at) VALUES (?, ?, ?, ?)")
        .bind(key)
        .bind(kind)
        .bind(target)
        .bind(crate::now_ms())
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

async fn is_made(app: &App, key: &str, kind: &str, target: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT 1 FROM ask_key_made WHERE key = ? AND kind = ? AND target = ?").bind(key).bind(kind).bind(target).fetch_optional(&app.hub.read).await?.is_some())
}

/// Whether a key wrote the task or on it, so its bot's turns are held to what a program's words may do. Not knowing
/// counts as yes.
pub(crate) async fn wrote_task(app: &App, task: &str) -> bool {
    match sqlx::query_scalar::<_, i64>("SELECT 1 FROM ask_key_made WHERE kind IN ('task', 'comment') AND target = ? LIMIT 1").bind(task).fetch_optional(&app.hub.read).await {
        Ok(found) => found.is_some(),
        Err(e) => {
            tracing::warn!(task, "cannot read whether an ask key wrote a task: {e:#}");
            true
        }
    }
}

impl Call<'_> {
    /// The task named, when the key may look at it: any with `read`, else those it made.
    async fn task(&mut self, named: &str) -> Result<Task, String> {
        let gone = || format!("There is no task {named} this key may look at.");
        let task = crate::tasks::get(self.app, &self.me.id, named).await.map_err(refused)?.ok_or_else(gone)?;
        if !self.client.opens(KeyScope::Read) && !is_made(self.app, self.client.key_id(), "task", &task.id).await.map_err(refused)? {
            return Err(gone());
        }
        Ok(task)
    }

    async fn named_task(&mut self) -> Result<Task, String> {
        let named = self.text("task").ok_or("task is needed: its id, or its number")?.to_owned();
        let task = self.task(&named).await?;
        self.target = Some(task.id.clone());
        Ok(task)
    }

    fn wait(&self) -> Result<Wait<'_>, String> {
        let held = super::log::may_wait(self.client.key_id()).ok_or("This key has too many calls waiting at once; let one end first.")?;
        let until = tokio::time::Instant::now() + Duration::from_secs(self.wait_seconds().into());
        Ok(Wait { app: self.app, key: self.client.key_id(), until, _held: held })
    }
}

/// A call that waits for work to end.
struct Wait<'c> {
    app: &'c App,
    key: &'c str,
    until: tokio::time::Instant,
    _held: super::log::Waiting,
}

impl Wait<'_> {
    /// Lets a little time go by; false once the wait is over. A key deleted meanwhile ends it.
    async fn on(&self) -> Result<bool, String> {
        if tokio::time::Instant::now() + LOOK_EVERY > self.until {
            return Ok(false);
        }
        tokio::time::sleep(LOOK_EVERY).await;
        if !crate::ask_api::key_is_there(self.app, self.key).await.map_err(refused)? {
            return Err("The key was deleted.".into());
        }
        Ok(true)
    }
}

pub(super) async fn task_get(c: &mut Call<'_>) -> Result<Value, String> {
    let task = c.named_task().await?;
    read::task(c, &task).await
}

pub(super) async fn task_create(c: &mut Call<'_>) -> Result<Value, String> {
    let title = c.text("title").ok_or("title is needed")?.to_owned();
    let priority = match c.text("priority") {
        Some(p) => Some(serde_json::from_value::<TaskPriority>(json!(p)).ok().filter(|k| k.as_str() == p).ok_or_else(|| format!("There is no priority {p}."))?),
        None => None,
    };
    let bot = match c.text("bot") {
        Some(named) => Some(super::named_bot(&c.bots().await?, named)?.id.clone()),
        None => None,
    };
    let list = |key: &str| -> Vec<String> { c.args[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned).or_else(|| v.as_u64().map(|n| n.to_string()))).collect() };
    let (labels, named) = (list("labels"), list("needs"));
    let mut needs = vec![];
    for task in named {
        needs.push(c.task(&task).await?.id);
    }
    let parent = match c.text("parent").map(str::to_owned) {
        Some(named) => Some(c.task(&named).await?.id),
        None => None,
    };
    let new = NewTask { title, description: c.args["description"].as_str().unwrap_or_default().to_owned(), priority, bot, labels, parent, needs };
    // The bot starts only once it is written down whose words the task holds.
    let task = crate::tasks::create(c.app, &c.me.id, &new, None, false).await.map_err(|e| words(c.app, c.me, &Failure::from(e)))?;
    c.target = Some(task.id.clone());
    made(c.app, c.client.key_id(), "task", &task.id).await.map_err(refused)?;
    if task.bot.is_some() {
        crate::tasks::start(c.app, &c.me.id, &task.id).await.map_err(|e| words(c.app, c.me, &Failure::from(e)))?;
    }
    task_get_of(c, &task.id).await
}

async fn task_get_of(c: &Call<'_>, id: &str) -> Result<Value, String> {
    let task = crate::tasks::get(c.app, &c.me.id, id).await.map_err(refused)?.ok_or("The task is gone.")?;
    read::task(c, &task).await
}

pub(super) async fn task_comment(c: &mut Call<'_>) -> Result<Value, String> {
    let task = c.named_task().await?;
    let text = c.text("text").ok_or("text is needed")?.to_owned();
    made(c.app, c.client.key_id(), "comment", &task.id).await.map_err(refused)?;
    let task = crate::tasks::comment(c.app, &c.me.id, &task.id, &text, None).await.map_err(|e| words(c.app, c.me, &Failure::from(e)))?;
    read::task(c, &task).await
}

pub(super) async fn task_wait(c: &mut Call<'_>) -> Result<Value, String> {
    let mut task = c.named_task().await?;
    let open = |t: &Task| matches!(t.status, TaskStatus::Todo | TaskStatus::InProgress);
    // Nobody works on it, so nothing would come of a wait.
    let idle = task.bot.is_none() && task.status == TaskStatus::Todo;
    if !idle {
        let wait = c.wait()?;
        while open(&task) && wait.on().await? {
            task = crate::tasks::get(c.app, &c.me.id, &task.id).await.map_err(refused)?.ok_or("The task is gone.")?;
        }
    }
    let mut out = read::task(c, &task).await?;
    put(&mut out, "done", json!(!open(&task)));
    if idle {
        put(&mut out, "note", json!("No bot was given this task, so nobody works on it."));
    }
    Ok(out)
}

pub(super) async fn routine_run(c: &mut Call<'_>) -> Result<Value, String> {
    let routine = c.routine().await?;
    c.target = Some(routine.id.clone());
    let given = c.args["given"].as_str().unwrap_or_default().trim().to_owned();
    let mut inputs = vec![];
    for (name, value) in c.args["inputs"].as_object().into_iter().flatten() {
        if !routine.settings.inputs.iter().any(|i| i.name == *name) {
            return Err(format!("The routine has no input {name}; routine_get shows its inputs."));
        }
        inputs.push(RoutineInput { name: name.clone(), value: value.as_str().map_or_else(|| value.to_string(), str::to_owned) });
    }
    let nonce = c.text("nonce").map_or_else(crate::new_id, str::to_owned);
    let event = RoutineEvent { key: format!("mcp:{}:{nonce}", c.client.key_id()), payload: given };
    crate::trigger_spool::check(&event)?;
    let (app, me) = (c.app, c.me);
    let taken = if inputs.is_empty() {
        crate::local_events::take(app, &routine, &event).await.map_err(|f| words(app, me, &f))?
    } else {
        crate::local_events::take_with(app, &me.id, &routine, &event, &inputs).await.map_err(|f| words(app, me, &f))?
    };
    let Some(run) = taken.run else {
        return Ok(match taken.outcome {
            EventOutcome::Duplicate => json!({ "done": false, "started": false, "note": "A call with this nonce was taken before; no second run was started." }),
            _ => json!({ "done": false, "started": false, "queued": true, "note": "The routine was busy, or looks at the words first: its run starts by itself once it can. routine_get shows its runs to a key that may read." }),
        });
    };
    made(app, c.client.key_id(), "run", &run).await.map_err(refused)?;
    wait_for_run(c, &routine.id, &run).await
}

pub(super) async fn run_wait(c: &mut Call<'_>) -> Result<Value, String> {
    let run = c.text("run").ok_or("run is needed: an id routine_run gave")?.to_owned();
    let gone = || format!("There is no run {run} this key may look at.");
    let routine: Option<String> = sqlx::query_scalar("SELECT r.routine FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ? AND o.owner = ?")
        .bind(&run)
        .bind(&c.me.id)
        .fetch_optional(&c.app.hub.read)
        .await
        .map_err(|e| refused(e.into()))?;
    let routine = routine.ok_or_else(gone)?;
    if !c.client.opens(KeyScope::Read) && !is_made(c.app, c.client.key_id(), "run", &run).await.map_err(refused)? {
        return Err(gone());
    }
    c.target = Some(run.clone());
    wait_for_run(c, &routine, &run).await
}

async fn wait_for_run(c: &Call<'_>, routine: &str, id: &str) -> Result<Value, String> {
    let wait = c.wait()?;
    let going = |r: &protocol::RoutineRun| matches!(r.status, RunStatus::Running | RunStatus::Waiting);
    let run = loop {
        let run = crate::routine_run_list::one(c.app, routine, id).await.map_err(refused)?.ok_or("The run is gone: its routine was deleted.")?;
        if !going(&run) || !wait.on().await? {
            break run;
        }
    };
    let mut out = read::run(&run);
    put(&mut out, "done", json!(!going(&run)));
    // The start of what its last step gave, as the routine's page shows it.
    put(&mut out, "result", json!(run.steps.iter().rev().find_map(|s| s.output.as_deref())));
    if run.status == RunStatus::Waiting {
        put(&mut out, "note", json!("The run waits: for its person's answer, or for a time or an event it was told to wait for."));
    }
    Ok(out)
}
