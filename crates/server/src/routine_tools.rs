//! The tools a bot keeps its own routines with: list, read, make, change, run now, stop and delete them, and say that
//! the run it is answering failed. A manager bot keeps the other bots' routines with them too, naming the bot, so it
//! can fix a routine it finds wrong instead of asking that bot to. It reads another manager's as well, but changes
//! only those of the bots that are not managers. A change of what a routine's runs are let do, its model or lifting its
//! hold to looking only, is made at once in a turn the person's own message started and waits for their yes on a card
//! in any other, as a change of a bot's model does. A change leaves a line in the chat it was asked in,
//! so the person sees it happen where they asked for it; a run asked for in the chat its result goes to starts once the
//! bot has answered, so the run's line comes after the bot's word that it starts it.

use crate::App;
use crate::mcp::{Caller, Tool};
use crate::tools::iso;
use anyhow::{Context, bail};
use protocol::{ChatEvent, EditRoutine, Routine, RoutineChange};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

/// How long a run asked for in a chat waits for the answer that asked for it to end before it gives up.
const WAIT_FOR_ANSWER: Duration = Duration::from_secs(3 * 3600);
/// How often that wait looks.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// A run's last runs `routine_read` shows.
const RUNS_SHOWN: i64 = 5;
/// The most of a reason a bot gives with `routine_failed` that is kept.
const REASON_MAX: usize = 500;

/// Why a run's bot said with `routine_failed` that its run failed, by run, until its step ends. Kept in memory: a
/// server that stops while a run goes closes the run as left over.
static SAID_FAILED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// The reason the run's bot gave for its failing, taken once its step ends.
pub(crate) fn take_said_failed(run: &str) -> Option<String> {
    SAID_FAILED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(run)
}

fn schedule_schema() -> Value {
    json!({
        "type": "object",
        "description": "One of: {\"type\":\"daily\",\"time\":\"09:00\"}, {\"type\":\"weekdays\",\"time\":\"09:00\"}, \
                        {\"type\":\"weekly\",\"days\":[1,4],\"time\":\"18:30\"} (0 is Sunday), \
                        {\"type\":\"monthly\",\"day\":1,\"time\":\"08:00\"}, {\"type\":\"hourly\",\"minute\":15}, \
                        {\"type\":\"interval\",\"minutes\":30} (5 at least), {\"type\":\"cron\",\"expr\":\"0 9 * * 1-5\"}, \
                        {\"type\":\"once\",\"at\":\"2027-01-31T09:00\"} (one run at that time), \
                        {\"type\":\"manual\"} (no time: it runs only when started, by its address or by what starts it)."
    })
}

fn bot_schema() -> Value {
    json!({
        "type": "string",
        "description": "Manager only: another bot's name or id, from bots_list, to work on its routines. Leave out for your own."
    })
}

fn model_schema() -> Value {
    json!({
        "type": "string",
        "description": "The model its runs use instead of the bot's, from models_list; for a codezal bot provider/model. \
                        An empty string goes back to the bot's model. A routine with a model of its own runs in its own chat."
    })
}

fn report_only_schema() -> Value {
    json!({
        "type": "boolean",
        "description": "true: its runs only look and report, and every step that would change something is refused. \
                        Such a routine runs in its own chat."
    })
}

fn ends_on_schema() -> Value {
    json!({
        "type": "string",
        "description": "The last day it runs on, like 2026-12-31, in its time zone. An empty string lets it run on."
    })
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "routines_list",
            description: "List your routines: prompts you run on a schedule. A manager lists another bot's with bot. \
                          The list shows each prompt's first line; routine_read gives the whole prompt, to read before \
                          you change it, as routine_update replaces the whole prompt.",
            input_schema: json!({
                "type": "object",
                "properties": { "bot": bot_schema() }
            }),
        },
        Tool {
            name: "routine_read",
            description: "Read one of your routines: its prompt, steps, schedule, model, where it runs, whether it is \
                          on, and how its last runs went. A manager reads another bot's with bot.",
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The routine's id, from routines_list." }, "bot": bot_schema() },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_stop",
            description: "Stop the run of one of your routines that is going or waiting, when the person asks for it. \
                          The routine stays on; only this run ends. A manager stops another bot's with bot.",
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The routine's id, from routines_list." }, "bot": bot_schema() },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_failed",
            description: "While you answer a routine's run: say that the run failed, when you could not do what it asks \
                          (a page would not open, a service refused, what it needs is missing). The run is shown as \
                          failed with your reason and its steps after this one do not run. End your answer after it.",
            input_schema: json!({
                "type": "object",
                "properties": { "reason": { "type": "string", "description": "What went wrong, in a sentence the person understands." } },
                "required": ["reason"]
            }),
        },
        Tool {
            name: "routine_create",
            description: "Set up a routine: a prompt you will run on a schedule (a morning summary, a weekly report). \
                          Each run is a turn of its own, in the person's main chat with you (or the routine's own chat \
                          when it keeps its runs apart); you get the prompt, not this conversation. Write the prompt so it \
                          stands on its own.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "prompt": { "type": "string", "description": "What to do on each run." },
                    "schedule": schedule_schema(),
                    "timezone": { "type": "string", "description": "The person's IANA time zone, like Europe/Istanbul. When left out: the zone of your other routines, else UTC." },
                    "model": model_schema(),
                    "report_only": report_only_schema(),
                    "ends_on": ends_on_schema(),
                    "bot": bot_schema()
                },
                "required": ["name", "prompt", "schedule"]
            }),
        },
        Tool {
            name: "routine_update",
            description: "Change one of your routines: its name, prompt, schedule, time zone, model, whether it only \
                          looks, its last day, or whether it is on. Give only what changes. A manager changes another \
                          bot's with bot.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The routine's id, from routines_list." },
                    "name": { "type": "string" },
                    "prompt": { "type": "string", "description": "What to do on each run." },
                    "schedule": schedule_schema(),
                    "timezone": { "type": "string" },
                    "enabled": { "type": "boolean", "description": "false pauses it; true turns it back on." },
                    "model": model_schema(),
                    "report_only": report_only_schema(),
                    "ends_on": ends_on_schema(),
                    "bot": bot_schema()
                },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_run",
            description: "Run one of your routines now, outside its schedule, when the person asks for it. Do not do \
                          its work yourself: the run is a turn of its own with the routine's prompt. When it runs in \
                          this chat it starts once you have answered, so say that it starts and end your answer; its \
                          result comes here after it.",
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The routine's id, from routines_list." }, "bot": bot_schema() },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_delete",
            description: "Delete one of your routines. Its chat stays.",
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The routine's id, from routines_list." }, "bot": bot_schema() },
                "required": ["id"]
            }),
        },
    ]
}

/// The caller's bot's routines.
pub(crate) async fn own_routines(app: &App, caller: &Caller) -> anyhow::Result<Vec<Routine>> {
    routines_of(app, caller, &caller.bot).await
}

/// The person's routines of one bot.
async fn routines_of(app: &App, caller: &Caller, bot: &str) -> anyhow::Result<Vec<Routine>> {
    Ok(crate::routines::list(app, &caller.person).await?.into_iter().filter(|r| r.bot == bot).collect())
}

/// Whether a call only reads the routines or changes them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Read,
    Change,
}

/// The bot a call works on the routines of: the caller itself, or the bot it names. Only a manager names another, and
/// it needs no card for it: the person made it a manager to look after the other bots, and each change still leaves its
/// line in the manager's chat. Another manager's routines are read, but their changes are left to the person, as its
/// settings are.
async fn whose(app: &App, caller: &Caller, args: &Value, work: Work) -> anyhow::Result<Whose> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let Some(name) = text_of(args, "bot") else { return Ok(Whose { bot: me, other: false }) };
    let bot = crate::bot_managing::target(app, caller, &name).await?;
    if bot.id == me.id {
        return Ok(Whose { bot: me, other: false });
    }
    if me.manager != Some(true) {
        bail!("Only a manager bot works on another bot's routines; leave bot out for your own, or ask {} with bot_ask.", bot.name);
    }
    if bot.manager == Some(true) && work == Work::Change {
        bail!("{} is a manager too; only the person changes another manager's routines.", bot.name);
    }
    Ok(Whose { bot, other: true })
}

/// The bot whose routines a call works on, and whether it is another than the caller.
struct Whose {
    bot: protocol::Bot,
    other: bool,
}

async fn routine_of(app: &App, caller: &Caller, whose: &Whose, args: &Value) -> anyhow::Result<Routine> {
    let id = args["id"].as_str().context("id is needed")?;
    match routines_of(app, caller, &whose.bot.id).await?.into_iter().find(|r| r.id == id) {
        Some(r) => Ok(r),
        None if whose.other => bail!("{} has no routine {id}; routines_list with bot shows them.", whose.bot.name),
        None => bail!("You have no routine {id}; routines_list shows them."),
    }
}

/// Leaves the line that the routine was made, changed or deleted in the chat the bot was asked in. The change is made
/// whether or not the line can be written.
async fn mark(app: &App, caller: &Caller, whose: &Whose, routine: &Routine, change: RoutineChange) {
    let done = match change {
        RoutineChange::Created => "made",
        RoutineChange::Updated => "changed",
        _ => "deleted",
    };
    let text = if whose.other {
        format!("Routine {done}: {} ({})", routine.name, whose.bot.name)
    } else {
        format!("Routine {done}: {}", routine.name)
    };
    let event = ChatEvent::Routine { routine: routine.id.clone(), name: routine.name.clone(), change };
    if let Err(e) = app.hub.add_mark(&caller.chat, &text, event).await {
        tracing::warn!(chat = caller.chat, "cannot show a routine's change in the chat: {e:#}");
    }
}

/// One line that tells a routine apart: its name, id, schedule, whether it is on, and what it runs on.
pub(crate) fn summary(r: &Routine) -> String {
    let next = match (r.enabled, r.next_run_at) {
        (false, _) => "off".to_owned(),
        (true, Some(at)) => format!("next {}", iso(at)),
        (true, None) => "nothing due".to_owned(),
    };
    let mut line = format!("{} (id {}): {} in {}; {next}", r.name, r.id, crate::schedule::describe(&r.schedule), r.timezone);
    if let Some(model) = r.settings.model.as_deref().filter(|m| !m.trim().is_empty()) {
        line.push_str(&format!("; model {model}"));
    }
    if r.settings.report_only {
        line.push_str("; only looks");
    }
    if let Some(day) = &r.settings.ends_on {
        line.push_str(&format!("; last day {day}"));
    }
    line
}

pub async fn list(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Read).await?;
    let lines: Vec<String> = routines_of(app, caller, &whose.bot.id)
        .await?
        .into_iter()
        .map(|r| format!("- {}\n  {}", summary(&r), r.prompt.lines().next().unwrap_or("")))
        .collect();
    Ok(match (lines.is_empty(), whose.other) {
        (false, _) => lines.join("\n"),
        (true, true) => format!("{} has no routines.", whose.bot.name),
        (true, false) => "You have no routines.".into(),
    })
}

fn schedule_of(args: &Value) -> anyhow::Result<Option<protocol::Schedule>> {
    match args.get("schedule").filter(|v| !v.is_null()) {
        Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|e| anyhow::anyhow!("The schedule is not one of the kinds listed: {e}")),
        None => Ok(None),
    }
}

fn text_of(args: &Value, key: &str) -> Option<String> {
    args[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
}

/// What a call gives for a setting that an empty string clears: absent, cleared (`Some(None)`) or set.
fn clearable(args: &Value, key: &str) -> Option<Option<String>> {
    args.get(key).and_then(Value::as_str).map(|t| Some(t.trim().to_owned()).filter(|t| !t.is_empty()))
}

/// A routine's model as it is kept, or why it cannot be: written as the bot's own is, and for a codezal bot as
/// `provider/model`.
fn checked_model(bot: &protocol::Bot, model: Option<String>) -> anyhow::Result<Option<String>> {
    let Some(model) = model else { return Ok(None) };
    let engine = bot.engine.as_deref().unwrap_or_default();
    if engine == "script" {
        bail!("{} runs a script, not a model, so its routines take no model.", bot.name);
    }
    let codezal = engine == "codezal";
    let shape_ok = model.chars().count() <= crate::routine_model::MODEL_MAX
        && !model.chars().any(char::is_whitespace)
        && (!codezal || engine::codezal::split_model(&model).is_some());
    if !shape_ok {
        let shape = if codezal { "provider/model, " } else { "" };
        bail!("{model} is not a model {} can run on: give one from models_list, as {shape}with no spaces.", bot.name);
    }
    Ok(Some(model))
}

/// The settings a call changes, over `settings`, or none when it changes none of them.
fn settings_change(bot: &protocol::Bot, settings: &protocol::RoutineSettings, args: &Value) -> anyhow::Result<Option<protocol::RoutineSettings>> {
    let model = clearable(args, "model");
    let ends_on = clearable(args, "ends_on");
    let report_only = args["report_only"].as_bool();
    if model.is_none() && ends_on.is_none() && report_only.is_none() {
        return Ok(None);
    }
    let mut settings = settings.clone();
    if let Some(model) = model {
        settings.model = checked_model(bot, model)?;
    }
    if let Some(day) = ends_on {
        settings.ends_on = day;
    }
    if let Some(look) = report_only {
        settings.report_only = look;
    }
    Ok(Some(settings))
}

/// What a call changes of what a routine's runs are let do, in words for the person's card; empty when nothing.
fn hold_changes(name: &str, before: &protocol::RoutineSettings, after: &protocol::RoutineSettings) -> Vec<String> {
    let mut lines = vec![];
    if after.model != before.model {
        lines.push(format!("Routine {name}: model {}", after.model.as_deref().unwrap_or("of the bot")));
    }
    if before.report_only && !after.report_only {
        lines.push(format!("Routine {name}: its runs may change things again, not only look"));
    }
    lines
}

/// Asks the person on a card for the changes in `lines` when they do not read the chat now; `None` is a yes.
async fn allowed(app: &App, caller: &Caller, whose: &Whose, lines: &[String]) -> anyhow::Result<Option<String>> {
    if lines.is_empty() || crate::cards::person_here(app, caller).await {
        return Ok(None);
    }
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let locale = app.locale_of(&caller.person);
    let question = i18n::Text::with(i18n::Key::BotChangeConfirm, [("bot", me.name), ("target", whose.bot.name.clone())]).render(locale);
    crate::bot_managing::ask(app, caller, &question, &lines.join("\n")).await
}

/// Where a routine's runs write, as its bot is told after a change.
fn place_note(r: &Routine) -> String {
    if r.settings.run_in == protocol::RunPlace::Own || crate::run_place::runs_in_own_chat(&r.settings, &r.steps) {
        " It runs in its own chat.".into()
    } else {
        String::new()
    }
}

pub async fn create(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change).await?;
    let schedule = schedule_of(args)?.context("schedule is needed")?;
    // The bot's own routines say its zone best; a bot with none yet takes the manager's.
    let timezone = match text_of(args, "timezone") {
        Some(tz) => tz,
        None => match routines_of(app, caller, &whose.bot.id).await?.last() {
            Some(r) => r.timezone.clone(),
            None => match own_routines(app, caller).await?.last() {
                Some(r) => r.timezone.clone(),
                None => crate::usage::zone_name(app).await,
            },
        },
    };
    let new = protocol::NewRoutine {
        name: args["name"].as_str().unwrap_or_default().into(),
        prompt: args["prompt"].as_str().unwrap_or_default().into(),
        schedule,
        timezone,
        enabled: Some(true),
        steps: None,
        settings: settings_change(&whose.bot, &protocol::RoutineSettings::default(), args)?,
        layout: None,
        notes: None,
    };
    if let Some(settings) = &new.settings
        && let Some(why) = allowed(app, caller, &whose, &hold_changes(&new.name, &protocol::RoutineSettings::default(), settings)).await?
    {
        return Ok(format!("The routine {} was not made. {why}", new.name));
    }
    let routine = crate::routines::create(app, &caller.person, &whose.bot, &new).await?;
    mark(app, caller, &whose, &routine, RoutineChange::Created).await;
    let next = routine.next_run_at.map_or_else(|| "nothing is due".to_owned(), |at| format!("the first run is at {}", iso(at)));
    Ok(format!(
        "Made the routine {}{} (id {}): {} in {}; {next}.{}",
        routine.name,
        if whose.other { format!(" for {}", whose.bot.name) } else { String::new() },
        routine.id,
        crate::schedule::describe(&routine.schedule),
        routine.timezone,
        place_note(&routine)
    ))
}

pub async fn update(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let change = EditRoutine {
        name: text_of(args, "name"),
        prompt: text_of(args, "prompt"),
        schedule: schedule_of(args)?,
        timezone: text_of(args, "timezone"),
        enabled: args["enabled"].as_bool(),
        settings: settings_change(&whose.bot, &routine.settings, args)?,
        ..Default::default()
    };
    let nothing = change.name.is_none()
        && change.prompt.is_none()
        && change.schedule.is_none()
        && change.timezone.is_none()
        && change.enabled.is_none()
        && change.settings.is_none();
    if nothing {
        bail!("Nothing to change: give a name, prompt, schedule, timezone, enabled, model, report_only or ends_on.");
    }
    if let Some(settings) = &change.settings
        && let Some(why) = allowed(app, caller, &whose, &hold_changes(&routine.name, &routine.settings, settings)).await?
    {
        return Ok(format!("The routine {} was not changed. {why}", routine.name));
    }
    let routine = crate::routines::edit(app, &caller.person, routine, &change).await?;
    mark(app, caller, &whose, &routine, RoutineChange::Updated).await;
    let state = match (routine.enabled, routine.next_run_at) {
        (false, _) => "it is off".to_owned(),
        (true, Some(at)) => format!("the next run is at {}", iso(at)),
        (true, None) => "nothing is due".to_owned(),
    };
    Ok(format!(
        "Changed the routine {}: {} in {}; {state}.{}",
        routine.name,
        crate::schedule::describe(&routine.schedule),
        routine.timezone,
        place_note(&routine)
    ))
}

pub async fn delete(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    crate::routines::delete(app, &caller.person, &routine.id).await?;
    mark(app, caller, &whose, &routine, RoutineChange::Deleted).await;
    Ok(format!("Deleted the routine {}.", routine.name))
}

/// Whether a run of the routine still goes.
async fn run_going(app: &App, routine: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_runs WHERE routine = ? AND status IN ('running', 'waiting'))")
        .bind(routine)
        .fetch_one(&app.hub.read)
        .await?)
}

/// Whether `turn` is a routine run's turn.
async fn turn_of_run(app: &App, turn: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(turn).fetch_one(&app.hub.read).await?)
}

pub async fn run(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let answering = app.hub.running_turn(&caller.chat).await;
    // A run that starts runs could keep two routines starting each other for ever.
    if let Some(turn) = &answering
        && turn_of_run(app, turn).await?
    {
        bail!("This is a routine's run, and a run does not start another routine. Say so in your answer instead.");
    }
    if run_going(app, &routine.id).await? {
        bail!("{} is running already; its result comes when it ends.", routine.name);
    }
    if app.hub.bot(&routine.bot).await?.is_some_and(|(_, b)| b.paused == Some(true)) {
        if whose.other {
            bail!("{} is paused, so the routine does not run; the person can resume it.", whose.bot.name);
        }
        bail!("You are paused, so the routine does not run; the person can resume you.");
    }
    let place = crate::run_place::chat_for_run(app, &caller.person, &routine).await?;
    if place == caller.chat
        && let Some(turn) = answering
    {
        let Some(app) = app.runners.app() else { bail!("The server is stopping.") };
        let (chat, owner, name) = (caller.chat.clone(), caller.person.clone(), routine.name.clone());
        tokio::spawn(async move {
            let waited = tokio::time::timeout(WAIT_FOR_ANSWER, async {
                while app.hub.running_turn(&chat).await.as_deref() == Some(turn.as_str()) {
                    tokio::time::sleep(LOOK_EVERY).await;
                }
            })
            .await;
            if waited.is_err() {
                return tracing::warn!(chat, routine = routine.id, "a routine asked to run waited too long for the answer that asked for it");
            }
            if let Err(e) = crate::routines::run_now(&app, &owner, &routine, &[]).await {
                // The bot has said it starts, so the chat says it did not.
                tracing::warn!(chat, routine = routine.id, "a routine asked to run in its chat did not start: {e}");
                let _ = app.hub.add_system_message(&chat, &format!("The routine {} did not start: {e}", routine.name)).await;
            }
        });
        return Ok(format!(
            "{} starts in this chat as soon as your answer ends, and its result comes here. Say that it starts and end \
             your answer; do not do its work yourself.",
            name
        ));
    }
    crate::routines::run_now(app, &caller.person, &routine, &[]).await?;
    Ok(if place == caller.chat {
        format!("{} started in this chat; its result comes here.", routine.name)
    } else if place == routine.chat {
        format!("{} started in its own chat; its result is written there.", routine.name)
    } else if whose.other {
        format!("{} started in {}'s main chat with the person; its result is written there.", routine.name, whose.bot.name)
    } else {
        format!("{} started in your main chat with the person; its result is written there.", routine.name)
    })
}

/// The run whose turn the bot is answering now in its chat, if it is a run's turn.
async fn answering_run(app: &App, caller: &Caller) -> anyhow::Result<Option<String>> {
    let Some(turn) = app.hub.running_turn(&caller.chat).await else { return Ok(None) };
    Ok(sqlx::query_scalar("SELECT run FROM routine_run_turns WHERE turn = ?").bind(turn).fetch_optional(&app.hub.read).await?)
}

pub async fn read(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Read).await?;
    let r = routine_of(app, caller, &whose, args).await?;
    let state = match (r.enabled, r.next_run_at) {
        (false, _) => "off".to_owned(),
        (true, Some(at)) => format!("on; next run {}", iso(at)),
        (true, None) => "on; nothing due".to_owned(),
    };
    let mut out = format!(
        "{} (id {}): {} in {}; {state}.\nPrompt:\n{}",
        r.name,
        r.id,
        crate::schedule::describe(&r.schedule),
        r.timezone,
        r.prompt.trim()
    );
    if let Some(model) = r.settings.model.as_deref().filter(|m| !m.trim().is_empty()) {
        out.push_str(&format!("\nModel: {model}, instead of the bot's."));
    }
    if r.settings.report_only {
        out.push_str("\nIt only looks and reports: every step that would change something is refused.");
    }
    if let Some(day) = &r.settings.ends_on {
        out.push_str(&format!("\nLast day it runs on: {day}."));
    }
    let place = if r.settings.run_in == protocol::RunPlace::Own || crate::run_place::runs_in_own_chat(&r.settings, &r.steps) {
        "its own chat"
    } else {
        "the bot's main chat with the person"
    };
    out.push_str(&format!("\nIts runs write in {place}."));
    let mut starts = vec![];
    if r.webhook.is_some() {
        starts.push("a call to its web address");
    }
    if r.settings.email.is_some() {
        starts.push("each new mail that passes its filter");
    }
    if r.settings.on_startup {
        starts.push("each start of the server");
    }
    if !starts.is_empty() {
        out.push_str(&format!("\nIt also runs on {}.", starts.join(", ")));
    }
    if !r.steps.is_empty() {
        let bots = app.hub.bots(&caller.person).await?;
        out.push_str("\nSteps after its prompt, in order:");
        for (n, step) in r.steps.iter().enumerate() {
            out.push_str(&format!("\n{}. {}", n + 1, step_line(step, &bots)));
        }
    }
    let runs = crate::routines::runs(app, &r.id, RUNS_SHOWN).await?;
    if runs.is_empty() {
        out.push_str("\nIt has not run yet.");
    } else {
        out.push_str("\nLast runs, newest first:");
        for run in runs {
            let status = serde_json::to_value(run.status).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            let quiet = if run.outcome == Some(protocol::RunOutcome::Quiet) { " (nothing to report)" } else { "" };
            out.push_str(&format!("\n- {}: {status}{quiet}", iso(run.started_at)));
            if let Some(why) = run.reason.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
                out.push_str(&format!(": {}", why.lines().next().unwrap_or(why)));
            }
        }
    }
    Ok(out)
}

/// One step of a routine, in a line: its kind and what it does.
fn step_line(step: &protocol::RoutineStep, bots: &[protocol::Bot]) -> String {
    use protocol::StepKind;
    let first = |text: &str| text.lines().next().unwrap_or("").chars().take(200).collect::<String>();
    match step.kind {
        StepKind::Agent => {
            let who = match step.bot.as_deref() {
                Some(id) => format!("asks {}", bots.iter().find(|b| b.id == id).map_or(id, |b| b.name.as_str())),
                None => "the bot works".to_owned(),
            };
            let model = step.model.as_deref().map(|m| format!(" on {m}")).unwrap_or_default();
            format!("agent: {who}{model}: {}", first(&step.prompt))
        }
        StepKind::Notify => format!("notify: {}", first(&step.text)),
        StepKind::Fetch => format!("fetch: {}", step.url),
        StepKind::Extract => format!("extract: {} values", step.fields.lines().filter(|l| !l.trim().is_empty()).count()),
        StepKind::Wait => format!("wait: {} minutes", step.minutes.unwrap_or_default()),
        StepKind::Approval => format!("approval: {}", first(&step.question)),
        StepKind::Command => format!("command: {}", first(&step.command)),
        StepKind::Unknown => "a kind of step this server does not know".to_owned(),
    }
}

pub async fn stop(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let going = crate::routines::runs(app, &routine.id, 1).await?.into_iter().next().filter(|r| matches!(r.status, protocol::RunStatus::Running | protocol::RunStatus::Waiting));
    let Some(run) = going else { bail!("{} has no run going.", routine.name) };
    if answering_run(app, caller).await?.as_deref() == Some(run.id.as_str()) {
        bail!("This answer is that run: end it, and say why if it failed (routine_failed).");
    }
    let why = "Stopped by its bot when the person asked.";
    if run.status == protocol::RunStatus::Waiting {
        if crate::routines::stop_waiting(app, &run.id, why).await? {
            return Ok(format!("Stopped the run of {} that waited.", routine.name));
        }
        bail!("{}'s run went on just now; ask again to stop it.", routine.name);
    }
    let chat = run.chat.clone().unwrap_or_else(|| routine.chat.clone());
    let row = app.hub.chat(&chat).await?.context("the run's chat is gone")?;
    app.runners.send(&row, crate::runner::Command::Stop).await;
    crate::routine_command::stop_in_chat(app, &chat).await;
    Ok(format!("Asked the run of {} to stop; it ends as stopped in a moment.", routine.name))
}

pub async fn failed(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let reason: String = args["reason"].as_str().map(str::trim).unwrap_or_default().chars().take(REASON_MAX).collect();
    if reason.is_empty() {
        bail!("Give the reason the run failed.");
    }
    let Some(run) = answering_run(app, caller).await? else {
        bail!("You are not answering a routine's run here; say what went wrong in your answer instead.");
    };
    SAID_FAILED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(run, reason);
    Ok("The run will be shown as failed with your reason once your answer ends. End your answer now.".into())
}
