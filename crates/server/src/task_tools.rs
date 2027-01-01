//! The bots' tools for the board: list its tasks, open one, change one, delete one. The board itself is
//! [`crate::tasks`].

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "tasks_list",
            description: "List the person's tasks: work they and their bots keep on a board. Open ones by default.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["open", "all", "todo", "in_progress", "in_review", "blocked", "done", "wont_do"], "description": "Which tasks (open: not done or dropped)." },
                    "mine": { "type": "boolean", "description": "Only the tasks given to you." }
                }
            }),
        },
        Tool {
            name: "task_create",
            description: "Open a task on the person's board. Given to a bot, it starts that bot on it in a chat of its own, \
                          unless you open it while you work on a task yourself: then it waits for the person to start it.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "description": { "type": "string", "description": "What to do and what counts as done." },
                    "priority": { "type": "string", "enum": ["low", "normal", "high", "urgent"] },
                    "bot": { "type": "string", "description": "The bot to give it to, by name or id; you may give it to yourself." },
                    "labels": { "type": "array", "items": { "type": "string" } },
                    "parent": { "type": "string", "description": "The task this is a part of, by its number or id." },
                    "needs": { "type": "array", "items": { "type": "string" }, "description": "Tasks, by number or id, that have to be done before this one starts. Its bot starts by itself once they are, and reads their reports." }
                },
                "required": ["title"]
            }),
        },
        Tool {
            name: "task_update",
            description: "Change a task: its status (set blocked, with a comment saying why, when you cannot go on), \
                          its fields, or add a comment.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "task": { "type": "string", "description": "The task's number, like #12, or its id." },
                    "status": { "type": "string", "enum": ["todo", "in_progress", "in_review", "blocked", "done", "wont_do"] },
                    "priority": { "type": "string", "enum": ["low", "normal", "high", "urgent"] },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "bot": { "type": "string", "description": "Give it to this bot, by name or id; an empty string takes it from its bot." },
                    "comment": { "type": "string", "description": "A comment to add." },
                    "parent": { "type": "string", "description": "The task this is a part of, by its number or id; an empty string takes it out." },
                    "needs": { "type": "array", "items": { "type": "string" }, "description": "All tasks that have to be done before this one starts, by number or id, in place of those it waited for; an empty list for none." }
                },
                "required": ["task"]
            }),
        },
        Tool {
            name: "task_delete",
            description: "Delete a task for good, with its comments and the chat its bot worked on it in. When you ask \
                          before your steps, the person is asked on a card first. Only when they want it gone: \
                          a task that is done or no longer needed is closed with task_update and stays on the board.",
            input_schema: json!({
                "type": "object",
                "properties": { "task": { "type": "string", "description": "The task's number, like #12, or its id." } },
                "required": ["task"]
            }),
        },
    ]
}

pub(crate) async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        "tasks_list" => tasks_list(app, caller, args).await,
        "task_create" => task_create(app, caller, args).await,
        "task_update" => task_update(app, caller, args).await,
        "task_delete" => task_delete(app, caller, args).await,
        "task_check" => crate::task_checks::call(app, caller).await,
        _ => bail!("There is no tool {name}."),
    }
}

/// A bot of the caller's person a task may be given to, by id or by name; the caller itself too.
async fn task_bot(app: &App, caller: &Caller, name: &str) -> anyhow::Result<protocol::Bot> {
    let name = name.trim();
    let bots: Vec<protocol::Bot> = app.hub.bots(&caller.person).await?.into_iter().filter(|b| b.archived != Some(true)).collect();
    let found: Vec<&protocol::Bot> = match bots.iter().find(|b| b.id == name) {
        Some(b) => vec![b],
        None => bots.iter().filter(|b| b.name.to_lowercase() == name.to_lowercase()).collect(),
    };
    match found.as_slice() {
        [] => bail!("There is no bot {name} to give it to;{} bots_list shows them.", crate::near_names::did_you_mean(name, bots.iter().map(|b| b.name.as_str()))),
        [b] => {
            crate::delegation::check(app, caller, b, protocol::DelegateWay::Task).await?;
            Ok((*b).clone())
        }
        _ => bail!("Several bots are called {name}; give the id from bots_list."),
    }
}

fn task_line(t: &protocol::Task, bots: &[protocol::Bot], numbers: &HashMap<String, u32>) -> String {
    let bot = t.bot.as_ref().map(|id| bots.iter().find(|b| &b.id == id).map_or("a deleted bot", |b| b.name.as_str())).map(|n| format!(", for {n}"));
    let mut line = format!("- #{} {} ({}, {} priority{})", t.number, t.title, t.status.as_str(), t.priority.as_str(), bot.unwrap_or_default());
    if let Some(n) = t.parent.as_ref().and_then(|p| numbers.get(p)) {
        line.push_str(&format!("; part of #{n}"));
    }
    let needs: Vec<String> = t.needs.iter().filter_map(|n| numbers.get(n)).map(|n| format!("#{n}")).collect();
    if !needs.is_empty() {
        line.push_str(&format!("; after {}", needs.join(", ")));
    }
    if let Some(first) = t.description.lines().find(|l| !l.trim().is_empty()) {
        line.push_str(&format!("\n  {}", first.chars().take(160).collect::<String>()));
    }
    if let Some(last) = t.comments.last() {
        let who = if last.bot.is_some() { "bot" } else { "person" };
        line.push_str(&format!("\n  last comment ({who}): {}", last.text.lines().next().unwrap_or("").chars().take(160).collect::<String>()));
    }
    line
}

async fn tasks_list(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let which = args["status"].as_str().unwrap_or("open");
    let mine = args["mine"].as_bool().unwrap_or(false);
    let bots = app.hub.bots(&caller.person).await?;
    let tasks = crate::tasks::list(app, &caller.person).await?;
    let numbers: HashMap<String, u32> = tasks.iter().map(|t| (t.id.clone(), t.number)).collect();
    let lines: Vec<String> = tasks
        .into_iter()
        .filter(|t| match which {
            "all" => true,
            "open" => !matches!(t.status, protocol::TaskStatus::Done | protocol::TaskStatus::WontDo),
            s => t.status.as_str() == s,
        })
        .filter(|t| !mine || t.bot.as_deref() == Some(caller.bot.as_str()))
        .take(100)
        .map(|t| task_line(&t, &bots, &numbers))
        .collect();
    Ok(if lines.is_empty() { "No tasks.".into() } else { lines.join("\n") })
}

fn task_status(value: &Value) -> anyhow::Result<Option<protocol::TaskStatus>> {
    match value.as_str() {
        None => Ok(None),
        Some(s) => match protocol::TaskStatus::parse(s) {
            protocol::TaskStatus::Unknown => bail!("{s} is not a status."),
            status => Ok(Some(status)),
        },
    }
}

fn task_priority(value: &Value) -> anyhow::Result<Option<protocol::TaskPriority>> {
    match value.as_str() {
        None => Ok(None),
        Some(s) => match protocol::TaskPriority::parse(s) {
            protocol::TaskPriority::Unknown => bail!("{s} is not a priority."),
            priority => Ok(Some(priority)),
        },
    }
}

/// A task opened or changed from a task's own chat waits for the person rather than starting a bot, so tasks do
/// not start one another without end.
async fn may_start(app: &App, caller: &Caller) -> bool {
    !crate::tasks::is_task_chat(app, &caller.chat).await
}

/// The id of a task of the person's named by its number or id.
async fn named(app: &App, caller: &Caller, reference: &str) -> anyhow::Result<String> {
    match crate::tasks::get(app, &caller.person, reference).await? {
        Some(t) => Ok(t.id),
        None => bail!("There is no task {reference}; tasks_list shows them."),
    }
}

/// The task the argument `parent` names, empty as given for none; and the ones `needs` does.
async fn links(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<(Option<String>, Option<Vec<String>>)> {
    let parent = match args["parent"].as_str().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(p) => Some(named(app, caller, p).await?),
    };
    let needs = match args["needs"].as_array() {
        None => None,
        Some(list) => {
            let mut ids = vec![];
            for n in list {
                // A number is as good as "#12".
                let n = n.as_str().map(|s| s.trim().to_owned()).or_else(|| n.as_u64().map(|n| n.to_string())).context("needs holds task numbers or ids")?;
                ids.push(named(app, caller, &n).await?);
            }
            Some(ids)
        }
    };
    Ok((parent, needs))
}

async fn task_create(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let bot = match args["bot"].as_str().filter(|b| !b.trim().is_empty()) {
        Some(name) => Some(task_bot(app, caller, name).await?),
        None => None,
    };
    let (parent, needs) = links(app, caller, args).await?;
    let new = protocol::NewTask {
        title: args["title"].as_str().unwrap_or_default().into(),
        description: args["description"].as_str().unwrap_or_default().into(),
        priority: task_priority(&args["priority"])?,
        bot: bot.as_ref().map(|b| b.id.clone()),
        labels: args["labels"].as_array().map(|l| l.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        parent,
        needs: needs.unwrap_or_default(),
    };
    let start = may_start(app, caller).await;
    let task = crate::tasks::create(app, &caller.person, &new, Some(&caller.bot), start).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    // The bot that asked hears what came of it in the chat it asked from.
    if bot.is_some() && !crate::tasks::is_task_chat(app, &caller.chat).await {
        crate::tasks::asked_from(app, &task.id, &caller.chat).await?;
    }
    Ok(match (&bot, task.status) {
        (Some(b), protocol::TaskStatus::InProgress) => format!("Opened task #{} and started {} on it.", task.number, b.name),
        (Some(b), _) if start => format!("Opened task #{} for {}, who starts once the tasks it needs are done.", task.number, b.name),
        (Some(b), _) => format!("Opened task #{} for {}; it waits for the person to start it.", task.number, b.name),
        (None, _) => format!("Opened task #{}.", task.number),
    })
}

async fn task_update(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let reference = args["task"].as_str().context("task is needed")?;
    let Some(task) = crate::tasks::get(app, &caller.person, reference).await? else {
        bail!("There is no task {reference}; tasks_list shows them.");
    };
    let bot = match args["bot"].as_str() {
        None => None,
        Some(name) if name.trim().is_empty() => Some(String::new()),
        Some(name) => Some(task_bot(app, caller, name).await?.id),
    };
    let (parent, needs) = links(app, caller, args).await?;
    let change = protocol::EditTask {
        title: args["title"].as_str().map(str::to_owned),
        description: args["description"].as_str().map(str::to_owned),
        status: task_status(&args["status"])?,
        priority: task_priority(&args["priority"])?,
        bot,
        labels: None,
        parent,
        needs,
        position: None,
    };
    crate::task_checks::hold(app, &task, change.status).await?;
    crate::task_worktrees::hold(app, &task, change.status).await?;
    let start = may_start(app, caller).await;
    let fields = change != protocol::EditTask::default();
    // A comment saved before an edit that is then refused would be saved again when the bot retries.
    if fields {
        crate::tasks::check_edit(app, &caller.person, &task.id, &change).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let mut now = task;
    if let Some(text) = args["comment"].as_str().filter(|t| !t.trim().is_empty()) {
        now = crate::tasks::comment(app, &caller.person, &now.id, text, Some(&caller.bot)).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    if fields {
        now = crate::tasks::edit(app, &caller.person, &now.id, &change, start).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(format!("Task #{} is {} now.", now.number, now.status.as_str()))
}

/// Deletes a task, but only after the person presses to allow it: a bot that misread a request must not be able to
/// take the board's record of the work away, and words written in the chat are not a press.
async fn task_delete(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let reference = args["task"].as_str().context("task is needed")?;
    let Some(task) = crate::tasks::get(app, &caller.person, reference).await? else {
        bail!("There is no task {reference}; tasks_list shows them.");
    };
    let locale = app.locale_of(&caller.person);
    let me = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_else(|| "The bot".into());
    let question = Text::with(Key::TaskDeleteConfirm, [("bot", me), ("number", task.number.to_string()), ("title", task.title.clone())]).render(locale);
    let detail = Text::with(
        if task.chat.is_some() { Key::TaskDeleteDetailChat } else { Key::TaskDeleteDetail },
        [("comments", task.comments.len().to_string())],
    )
    .render(locale);
    let detail = match task.description.lines().find(|l| !l.trim().is_empty()) {
        Some(line) => format!("{}\n\n{detail}", line.chars().take(300).collect::<String>()),
        None => detail,
    };
    // Nobody in the chat can press while a routine, a task or another bot runs the turn the tool is called from;
    // the card says so itself.
    let why = match crate::cards::confirm(app, caller, &question, &detail, Key::TaskDeleteAllow.into(), Key::TaskDeleteDeny.into()).await? {
        crate::cards::Confirmed::Yes => None,
        crate::cards::Confirmed::No => Some("The person kept it.".to_owned()),
        crate::cards::Confirmed::Expired => Some("Nobody answered the card in time.".to_owned()),
        crate::cards::Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing: {w:?}. Words in the chat do not delete a task; call again for a new card if they want it gone.")),
    };
    if let Some(why) = why {
        return Ok(format!("Task #{} was not deleted. {why}", task.number));
    }
    crate::tasks::delete(app, &caller.person, &task.id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(format!("Deleted task #{}, with its comments.", task.number))
}
