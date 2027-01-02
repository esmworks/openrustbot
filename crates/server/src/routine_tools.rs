//! The tools a bot keeps its own routines with: list, read, make, change, run now, stop and delete them, and say that
//! the run it is answering failed. A bot keeps the person's other bots' routines with them too, naming the bot, so it
//! can fix a routine it finds wrong instead of asking that bot to; in a turn the person's own message did not start, a
//! change of another bot's routine waits for their yes on a card, as a change of that bot does. A change of what a routine's runs are let do, its model or lifting its
//! hold to looking only, is made at once in a turn the person's own message started and waits for their yes on a card
//! in any other, as a change of a bot's model does. A change leaves a line in the chat it was asked in,
//! so the person sees it happen where they asked for it; a run asked for in the chat its result goes to starts once the
//! bot has answered, so the run's line comes after the bot's word that it starts it.

use crate::App;
use crate::mcp::{Caller, Tool};
use crate::routine_holds::{Holds, hold_changes};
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
                        {\"type\":\"weeks\",\"weeks\":2,\"days\":[5],\"time\":\"10:00\",\"from\":\"2026-11-06\"} \
                        (every 2 to 4 weeks, counted from the week of `from`), \
                        {\"type\":\"monthly\",\"day\":1,\"time\":\"08:00\"}, {\"type\":\"hourly\",\"minute\":15}, \
                        {\"type\":\"interval\",\"minutes\":30} (5 at least), {\"type\":\"cron\",\"expr\":\"0 9 * * 1-5\"}, \
                        {\"type\":\"once\",\"at\":\"2027-01-31T09:00\"} (one run at that time), \
                        {\"type\":\"manual\"} (no time: it runs only when started, by its address or by what starts it)."
    })
}

fn bot_schema() -> Value {
    json!({
        "type": "string",
        "description": "Another of the person's bots, by name or id from bots_list, to work on its routines. Leave out for your own."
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
        "description": "true: its runs only look and report: they read, also in the person's connections, and every step that would \
                        change something is refused. \
                        Such a routine runs in its own chat."
    })
}

fn ends_on_schema() -> Value {
    json!({
        "type": "string",
        "description": "The last day it runs on, like 2026-12-31, in its time zone. An empty string lets it run on."
    })
}

fn steps_schema() -> Value {
    json!({
        "type": "array",
        "description": "What runs after its prompt, in order, at most 10; all of them at once (routine_read gives the \
                        ones it has as JSON), [] for none. Each step: {\"id\":\"draft\",\"kind\":...}, an id of letters, \
                        digits, - or _. Kinds and their fields: agent {prompt, bot?: another of the person's bots' id, \
                        model?}; notify {text, withBefore: add what the step before gave}; fetch {url: https, {{name}} \
                        only after the host}; extract {fields: name=path lines from the JSON before it}; wait {minutes} \
                        or wait {on: \"webhook\"|\"mail\"|\"reply\", days, filter?} for an event; approval {question, \
                        days, onReject?}; command {command, timeoutSeconds} (a shell command in your computer, where \
                        computer_run runs, not in your working folder, no AI; a \
                        new or changed one goes to the person whole on a card, so at most 600 characters; with it give \
                        why). Any step: next (a step id, an earlier one loops, or \
                        \"end\"), onError (agent, fetch, extract, command), when {contains?, filter?, ask?, absent, \
                        otherwise: \"skip\"|\"end\"|\"goto\", goto?}. {{name}} in a step's text stands for an input."
    })
}

fn settings_schema() -> Value {
    json!({
        "type": "object",
        "description": "How it runs and what else starts it; only the keys given change, null clears one. Keys: \
                        inputs [{name, value}] for {{name}}; missed \"run\"|\"skip\"; carryReport; onStartup; sendTo {app: slack|discord|teams, channel}; watchUrl; watchTool {connection, \
                        tool, arguments}; checkUrl + checkHolds; checkTable {table, filter}; checkFile; checkArrived \
                        [\"mail\",\"whatsapp\",\"waiting\" (a card 12h unanswered),\"failed\" (a turn failed),\"stuck\" (a task 24h in work or blocked)]; checks [...] (see routine_read; {kind: \"command\", command, contains?} \
                        runs in your computer before each time and wakes you only when it ends well, confirmed on a card \
                        like a command step; your working folder is not there, so put its script under /root with \
                        computer_write_file, and let only the code that means work end it well); checkAgainMinutes 5-180; skipAtLimit; \
                        hookFilter; hookPost (the call's words are posted as your message, no AI); email {filter, own, outlook} (the person's Gmail inbox; outlook: their Outlook inbox instead; own: mail to your own address); \
                        table {table, filter}; slack {channel, filter, reactions}; teams {channel, filter}; telegram {chat, filter} (a group your Telegram bot is in, by its -100… number or @username; /id written to the bot there tells the number); calendar \
                        {when: before|after, minutes, filter}; whatsapp {link, chat?, filter, answer, wait}. A filter \
                        is one condition a line: field=value, field!=value, field~=words, field>5, or field alone."
    })
}

fn why_schema() -> Value {
    json!({
        "type": "string",
        "description": "With a command you add or change: one sentence for the person's card on what it does for \
                        them, like \"Skips the mornings with no new invoice, about 20 runs a month.\""
    })
}

fn webhook_schema() -> Value {
    json!({
        "type": "boolean",
        "description": "true gives it a web address that starts a run with the words of each call (a new address each \
                        time); false takes the address away."
    })
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "routines_list",
            description: "List your routines: prompts you run on a schedule. For another bot's, name it in bot. \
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
                          on, and how its last runs went. For another bot's, name it in bot.",
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The routine's id, from routines_list." }, "bot": bot_schema() },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_stop",
            description: "Stop the run of one of your routines that is going or waiting, when the person asks for it. \
                          The routine stays on; only this run ends. For another bot's, name it in bot.",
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
                    "steps": steps_schema(),
                    "settings": settings_schema(),
                    "webhook": webhook_schema(),
                    "why": why_schema(),
                    "enabled": { "type": "boolean", "description": "false makes it off, to turn on later. Default true." },
                    "bot": bot_schema()
                },
                "required": ["name", "prompt", "schedule"]
            }),
        },
        Tool {
            name: "routine_update",
            description: "Change one of your routines: its name, prompt, schedule, time zone, model, whether it only \
                          looks, its last day, whether it is on, its steps, settings and triggers, or its web address. \
                          Give only what changes; read it first with routine_read. For another bot's, name it in bot.",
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
                    "steps": steps_schema(),
                    "settings": settings_schema(),
                    "webhook": webhook_schema(),
                    "why": why_schema(),
                    "bot": bot_schema()
                },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_copy",
            description: "Make a copy of one of your routines, off, with the same prompt, schedule, steps and \
                          settings, to change into a new one. Its web address is not copied.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The routine's id, from routines_list." },
                    "name": { "type": "string", "description": "The copy's name; default: the routine's with (copy)." },
                    "bot": bot_schema()
                },
                "required": ["id"]
            }),
        },
        Tool {
            name: "routine_set",
            description: "While you answer a routine's run: keep named values for the steps after this one, which \
                          read them as {{name}}. One line each, at most 500 characters, 20 values.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "values": { "type": "object", "description": "Names and values, like {\"ticket\":\"ABC-12\"}.", "additionalProperties": { "type": "string" } }
                },
                "required": ["values"]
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
                "properties": {
                    "id": { "type": "string", "description": "The routine's id, from routines_list." },
                    "rehearse": { "type": "boolean", "description": "true: a rehearsal instead, in its trials chat: what it reads is read, every step that would change something is only written down, and no run is recorded." },
                    "bot": bot_schema()
                },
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

/// Whether a call only reads the routines or changes them, and what the change is, for the card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Read,
    Change(&'static str),
}

/// The bot a call works on the routines of: the caller itself, or the bot it names. A change of another bot's routine is
/// made at once in a turn the person's own message started, as a change of that bot is, and waits for their yes on a
/// card in any other, whatever the caller's mode. Each change still leaves its line in the chat it was asked in.
async fn whose(app: &App, caller: &Caller, args: &Value, work: Work) -> anyhow::Result<Whose> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let Some(name) = text_of(args, "bot") else { return Ok(Whose { bot: me, other: false }) };
    let bot = crate::bot_managing::target(app, caller, &name).await?;
    if bot.id == me.id {
        return Ok(Whose { bot: me, other: false });
    }
    crate::bot_managing::may_reach_others(app, caller).await?;
    if let Work::Change(what) = work
        && !crate::cards::person_here(app, caller).await
    {
        let locale = app.locale_of(&caller.person);
        let question = i18n::Text::with(i18n::Key::BotChangeConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
        let routine = text_of(args, "id").or_else(|| text_of(args, "name")).map(|r| format!(": {r}")).unwrap_or_default();
        if let Some(why) = crate::bot_managing::ask_for_other(app, caller, &question, &format!("{what}{routine}")).await? {
            bail!("{}'s routines were not changed. {why}", bot.name);
        }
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
/// Who a change a bot made is written down as: the person it works for, named with the bot that made it.
async fn by_bot(app: &App, caller: &Caller, whose: &Whose) -> protocol::Person {
    let person = app.hub.person(&caller.person).await.ok().flatten().map(|p| p.name).unwrap_or_default();
    let bot = app.hub.bot(&caller.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_else(|| whose.bot.name.clone());
    protocol::Person { id: caller.person.clone(), name: format!("{bot} · {person}") }
}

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
        Some(v) => {
            let schedule = serde_json::from_value(v.clone()).map_err(|e| anyhow::anyhow!("The schedule is not one of the kinds listed: {e}"))?;
            if let Some(key) = unread_key(v, &schedule) {
                let place = if matches!(key.as_str(), "timezone" | "timeZone" | "tz") { "; the time zone goes beside schedule, as timezone" } else { "" };
                bail!("A schedule of this kind takes no {key}{place}. Nothing was saved.");
            }
            Ok(Some(schedule))
        }
        None => Ok(None),
    }
}

/// A key of the schedule as given that its kind does not have. Reading a schedule leaves such a key out without a
/// word, and the routine would then run at other times than the bot told the person.
fn unread_key(given: &Value, read: &protocol::Schedule) -> Option<String> {
    // A kind that is not known is refused by name where the schedule is checked.
    if matches!(read, protocol::Schedule::Unknown) {
        return None;
    }
    let kept = serde_json::to_value(read).ok()?;
    given.as_object()?.iter().find(|(k, v)| !v.is_null() && kept.get(k.as_str()).is_none()).map(|(k, _)| k.clone())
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

/// Settings a bot does not set: the secret a webhook's sender signs with is the person's to paste.
const PERSON_SETTINGS: &[&str] = &["hookSecret"];

/// The settings a call changes, over `settings`, or none when it changes none of them. `settings` in the call names
/// the fields that change, as the API writes them; a field it sets to null goes back to none.
fn settings_change(bot: &protocol::Bot, settings: &protocol::RoutineSettings, args: &Value) -> anyhow::Result<Option<protocol::RoutineSettings>> {
    let model = clearable(args, "model");
    let ends_on = clearable(args, "ends_on");
    let report_only = args["report_only"].as_bool();
    let given = args.get("settings").filter(|v| !v.is_null());
    if model.is_none() && ends_on.is_none() && report_only.is_none() && given.is_none() {
        return Ok(None);
    }
    let mut out = settings.clone();
    if let Some(given) = given {
        let Some(given) = given.as_object() else { bail!("settings is an object of the fields that change.") };
        if let Some(key) = given.keys().find(|k| PERSON_SETTINGS.contains(&k.as_str())) {
            bail!("{key} is set by the person on the routine's page, not by a bot.");
        }
        let mut merged = serde_json::to_value(settings)?;
        let Some(fields) = merged.as_object_mut() else { bail!("the routine's settings did not read as an object") };
        for (k, v) in given {
            fields.insert(k.clone(), v.clone());
        }
        out = serde_json::from_value(merged).map_err(|e| anyhow::anyhow!("The settings do not read: {e}. routine_read shows them as they are kept."))?;
    }
    if let Some(model) = model {
        out.model = model;
    }
    if out.model != settings.model {
        out.model = checked_model(bot, out.model)?;
    }
    if let Some(day) = ends_on {
        out.ends_on = day;
    }
    if let Some(look) = report_only {
        out.report_only = look;
    }
    Ok(Some(out))
}

/// The steps a call gives, all of them at once, or none when it gives none.
fn steps_of(args: &Value) -> anyhow::Result<Option<Vec<protocol::RoutineStep>>> {
    match args.get("steps").filter(|v| !v.is_null()) {
        Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|e| anyhow::anyhow!("The steps do not read: {e}. Each is {{\"id\":…,\"kind\":…}} with its kind's fields.")),
        None => Ok(None),
    }
}

/// Asks the person on a card of its own for the commands `lines` show (`None` is a yes): a command runs as written
/// in the bot's computer, so only the person's yes on the card adds one, whatever the bot's mode or who started the turn.
async fn commands_allowed(app: &App, caller: &Caller, whose: &Whose, routine: &str, lines: &[String]) -> anyhow::Result<Option<String>> {
    if lines.is_empty() {
        return Ok(None);
    }
    if !app.computers.usable().await {
        return Ok(Some("A command runs in the bot's computer, and this server cannot run one now.".into()));
    }
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let question = i18n::Text::with(i18n::Key::RoutineCommandConfirm, [("bot", me.name), ("routine", routine.to_owned()), ("target", whose.bot.name.clone())]).render(app.locale_of(&caller.person));
    let yes = crate::cards::confirm_always(app, caller, &question, &lines.join("\n\n"), i18n::Key::RoutineCommandAllow.into(), i18n::Key::RoutineCommandDeny.into()).await?;
    Ok(match yes {
        crate::cards::Confirmed::Yes => None,
        crate::cards::Confirmed::No => Some("The person did not add the command.".into()),
        crate::cards::Confirmed::Expired => Some("Nobody answered the card in time.".into()),
        crate::cards::Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing yes: {w:?}. Call again for a new card if they want it.")),
    })
}

/// Asks the person on a card for the changes in `holds` (`None` is a yes): those they confirm always on a card of
/// its own whatever the bot's mode, the others only when they do not read the chat now.
async fn allowed(app: &App, caller: &Caller, whose: &Whose, holds: &Holds) -> anyhow::Result<Option<String>> {
    if holds.is_empty() {
        return Ok(None);
    }
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let locale = app.locale_of(&caller.person);
    let question = i18n::Text::with(i18n::Key::BotChangeConfirm, [("bot", me.name), ("target", whose.bot.name.clone())]).render(locale);
    let here = crate::cards::person_here(app, caller).await;
    if !holds.always.is_empty() {
        let mut lines = holds.always.clone();
        if !here {
            lines.extend(holds.away.iter().cloned());
        }
        let yes = crate::cards::confirm_always(app, caller, &question, &lines.join("\n"), i18n::Key::BotChangeAllow.into(), i18n::Key::BotChangeDeny.into()).await?;
        return Ok(match yes {
            crate::cards::Confirmed::Yes => None,
            crate::cards::Confirmed::No => Some("The person did not allow it.".into()),
            crate::cards::Confirmed::Expired => Some("Nobody answered the card in time.".into()),
            crate::cards::Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing yes: {w:?}. Call again for a new card if they want it.")),
        });
    }
    if here {
        return Ok(None);
    }
    crate::bot_managing::ask(app, caller, &question, &holds.away.join("\n")).await
}

/// Whether a step waits for a call to the routine's web address.
fn waits_for_call(steps: &[protocol::RoutineStep]) -> bool {
    steps.iter().any(|s| s.kind == protocol::StepKind::Wait && s.on == Some(protocol::WaitOn::Webhook))
}

/// Gives the routine a web address or takes it away, as `webhook` in the call says; the line that tells the bot.
async fn webhook_change(app: &App, caller: &Caller, routine: Routine, args: &Value) -> anyhow::Result<(Routine, String)> {
    match args.get("webhook").and_then(Value::as_bool) {
        Some(true) => {
            let r = crate::routines::set_webhook(app, &caller.person, routine).await?;
            let path = r.webhook.as_deref().map(|t| crate::routines::webhook_path(&r.id, t)).unwrap_or_default();
            Ok((r, format!(" Its web address is POST {path} on the server; each call starts a run with the call's words.")))
        }
        Some(false) if routine.webhook.is_some() => {
            if waits_for_call(&routine.steps) {
                bail!("A wait step of {} waits for a call to its address; change that step first.", routine.name);
            }
            Ok((crate::routines::clear_webhook(app, &caller.person, routine).await?, " Its web address no longer works.".into()))
        }
        _ => Ok((routine, String::new())),
    }
}

pub async fn create(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change("Make a routine")).await?;
    let schedule = schedule_of(args)?.context("schedule is needed")?;
    // The bot's own routines say its zone best; a bot with none yet takes the zone of the bot that makes it the routine.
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
    let settings = settings_change(&whose.bot, &protocol::RoutineSettings::default(), args)?;
    let steps = steps_of(args)?;
    let new = protocol::NewRoutine {
        name: args["name"].as_str().unwrap_or_default().into(),
        prompt: args["prompt"].as_str().unwrap_or_default().into(),
        schedule,
        timezone,
        enabled: Some(args["enabled"].as_bool().unwrap_or(true)),
        steps,
        settings,
        layout: None,
        notes: None,
    };
    let after = (new.settings.clone().unwrap_or_default(), new.steps.clone().unwrap_or_default());
    let commands = crate::routine_scripting::new_commands(&new.name, (&protocol::RoutineSettings::default(), &[]), (&after.0, &after.1), text_of(args, "why").as_deref())?;
    if !commands.is_empty() {
        let saving = crate::routine_scripting::Saving { name: Some(&new.name), prompt: Some(&new.prompt), schedule: &new.schedule, timezone: &new.timezone, settings: &after.0, steps: &after.1, before: None };
        crate::routine_scripting::checked_first(app, &caller.person, &whose.bot, &saving).await?;
        crate::routine_scripting::fits_card(&new.name, &commands)?;
    }
    if let Some(why) = commands_allowed(app, caller, &whose, &new.name, &commands).await? {
        return Ok(format!("The routine {} was not made. {why}", new.name));
    }
    let holds = hold_changes(&new.name, (&protocol::RoutineSettings::default(), &[]), (&after.0, &after.1));
    if let Some(why) = allowed(app, caller, &whose, &holds).await? {
        return Ok(format!("The routine {} was not made. {why}", new.name));
    }
    let routine = crate::routines::create(app, &caller.person, &whose.bot, &new).await?;
    crate::routine_undo::keep(app, &caller.chat, &caller.person, &routine.id, RoutineChange::Created, None).await;
    crate::access_log::routine(app, Some(&by_bot(app, caller, &whose).await), &routine, None, false).await;
    let (routine, hook) = webhook_change(app, caller, routine, args).await?;
    mark(app, caller, &whose, &routine, RoutineChange::Created).await;
    let next = match (routine.enabled, routine.next_run_at) {
        (false, _) => "it is off".to_owned(),
        (true, Some(at)) => format!("the first run is at {}", iso(at)),
        (true, None) => "nothing is due".to_owned(),
    };
    Ok(format!(
        "Made the routine {}{} (id {}): {} in {}; {next}.{hook}",
        routine.name,
        if whose.other { format!(" for {}", whose.bot.name) } else { String::new() },
        routine.id,
        crate::schedule::describe(&routine.schedule),
        routine.timezone,
    ))
}

pub async fn update(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change("Change a routine")).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let change = EditRoutine {
        name: text_of(args, "name"),
        prompt: text_of(args, "prompt"),
        schedule: schedule_of(args)?,
        timezone: text_of(args, "timezone"),
        enabled: args["enabled"].as_bool(),
        settings: settings_change(&whose.bot, &routine.settings, args)?,
        steps: steps_of(args)?,
        ..Default::default()
    };
    let webhook = args.get("webhook").and_then(Value::as_bool);
    if change == EditRoutine::default() && webhook.is_none() {
        bail!("Nothing to change: give a name, prompt, schedule, timezone, enabled, model, report_only, ends_on, steps, settings or webhook.");
    }
    let settings_after = change.settings.as_ref().unwrap_or(&routine.settings);
    let steps_after = change.steps.as_deref().unwrap_or(&routine.steps);
    // Said before anything is saved, so a refused call changes nothing.
    if webhook == Some(false) && routine.webhook.is_some() && waits_for_call(steps_after) {
        bail!("A wait step of {} waits for a call to its address; change that step first.", routine.name);
    }
    let commands = crate::routine_scripting::new_commands(&routine.name, (&routine.settings, &routine.steps), (settings_after, steps_after), text_of(args, "why").as_deref())?;
    if !commands.is_empty() {
        let schedule = change.schedule.as_ref().unwrap_or(&routine.schedule);
        let timezone = change.timezone.as_deref().unwrap_or(&routine.timezone);
        let saving = crate::routine_scripting::Saving { name: change.name.as_deref(), prompt: change.prompt.as_deref(), schedule, timezone, settings: settings_after, steps: steps_after, before: Some(&routine) };
        crate::routine_scripting::checked_first(app, &caller.person, &whose.bot, &saving).await?;
        crate::routine_scripting::fits_card(&routine.name, &commands)?;
    }
    if let Some(why) = commands_allowed(app, caller, &whose, &routine.name, &commands).await? {
        return Ok(format!("The routine {} was not changed. {why}", routine.name));
    }
    let holds = hold_changes(&routine.name, (&routine.settings, &routine.steps), (settings_after, steps_after));
    if let Some(why) = allowed(app, caller, &whose, &holds).await? {
        return Ok(format!("The routine {} was not changed. {why}", routine.name));
    }
    let before = routine.clone();
    let mut passed = String::new();
    if let Some(text) = change.prompt.as_deref().filter(|p| p.trim() != before.prompt) {
        use crate::behaviour_cases::proposals::{Proposal, Verdict, check, for_bot};
        let target = protocol::CaseTarget { kind: protocol::CaseKind::Routine, of: Some(before.id.clone()) };
        match check(app, &Proposal { person: &caller.person, bot: &whose.bot, target, text, card: false }).await? {
            Verdict::Back { why, .. } => return Ok(format!("The routine {} was not changed. {why}", before.name)),
            Verdict::Go(evidence) => passed = for_bot(evidence.as_ref()),
        }
    }
    let routine = if change == EditRoutine::default() { routine } else { crate::routines::edit(app, &caller.person, routine, &change).await? };
    crate::routine_undo::keep(app, &caller.chat, &caller.person, &routine.id, RoutineChange::Updated, Some(&before)).await;
    crate::access_log::routine(app, Some(&by_bot(app, caller, &whose).await), &routine, Some(&before), false).await;
    let (routine, hook) = webhook_change(app, caller, routine, args).await?;
    mark(app, caller, &whose, &routine, RoutineChange::Updated).await;
    let state = match (routine.enabled, routine.next_run_at) {
        (false, _) => "it is off".to_owned(),
        (true, Some(at)) => format!("the next run is at {}", iso(at)),
        (true, None) => "nothing is due".to_owned(),
    };
    Ok(format!(
        "Changed the routine {}: {} in {}; {state}.{hook}{passed}",
        routine.name,
        crate::schedule::describe(&routine.schedule),
        routine.timezone,
    ))
}

pub async fn copy(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change("Copy a routine")).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let copy = crate::routine_copy::copy(app, &caller.person, &routine, text_of(args, "name")).await?;
    crate::routine_undo::keep(app, &caller.chat, &caller.person, &copy.id, RoutineChange::Created, None).await;
    crate::access_log::routine(app, Some(&by_bot(app, caller, &whose).await), &copy, None, false).await;
    mark(app, caller, &whose, &copy, RoutineChange::Created).await;
    Ok(format!("Made {} (id {}), a copy of {}; it is off until it is turned on.", copy.name, copy.id, routine.name))
}

/// The most values a run keeps with `routine_set`.
const SET_MAX: usize = 20;

pub async fn set(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let Some(run) = answering_run(app, caller).await? else {
        bail!("You are not answering a routine's run here; routine_set keeps values for a run's later steps.");
    };
    let Some(given) = args.get("values").and_then(Value::as_object).filter(|v| !v.is_empty()) else { bail!("Give values as names and words.") };
    let mut values = vec![];
    for (name, value) in given {
        let Some(value) = value.as_str().map(str::trim) else { bail!("The value of {name} is not words.") };
        if value.contains('\n') || value.chars().count() > crate::routines::INPUT_VALUE_MAX {
            bail!("The value of {name} is one line of {} characters at most.", crate::routines::INPUT_VALUE_MAX);
        }
        values.push(protocol::RoutineInput { name: name.trim().to_owned(), value: value.to_owned() });
    }
    let kept = crate::routine_copy::keep_values(app, &run, &values, SET_MAX).await?;
    Ok(format!("Kept {} for the steps after this one; they read each as {{{{name}}}}.", kept.join(", ")))
}

pub async fn delete(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change("Delete a routine")).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    crate::routines::delete(app, &caller.person, &routine.id).await?;
    crate::routine_undo::keep(app, &caller.chat, &caller.person, &routine.id, RoutineChange::Deleted, Some(&routine)).await;
    crate::access_log::routine(app, Some(&by_bot(app, caller, &whose).await), &routine, None, true).await;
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
    let whose = whose(app, caller, args, Work::Change("Run a routine now")).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    if args.get("rehearse").and_then(Value::as_bool) == Some(true) {
        let start = protocol::StartTrial { kind: protocol::TrialKind::Rehearsal, ..Default::default() };
        let trial = crate::routine_trials::start_trial(app, &caller.person, &routine, &start).await?;
        return Ok(format!(
            "A rehearsal of {} started in its trials chat (trial {}); nothing it would change is done. The person sees \
             it on the routine's page.",
            routine.name, trial.id
        ));
    }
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
            if let Err(e) = crate::routines::run_now(&app, &owner, &routine, &[], None).await {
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
    crate::routines::run_now(app, &caller.person, &routine, &[], None).await?;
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
pub(crate) async fn answering_run(app: &App, caller: &Caller) -> anyhow::Result<Option<String>> {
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
    match crate::run_place::chat_for_run(app, &caller.person, &r).await {
        Ok(place) if place == r.chat => out.push_str("\nIts runs write in its own chat."),
        Ok(_) => out.push_str("\nIts runs write in the bot's main chat with the person."),
        Err(e) => tracing::warn!(routine = r.id, "cannot tell where a routine's runs write: {e:#}"),
    }
    let mut starts = vec![];
    if r.webhook.is_some() {
        starts.push("a call to its web address");
    }
    if r.settings.email.is_some() {
        starts.push("each new mail that passes its filter");
    }
    if r.settings.telegram.is_some() {
        starts.push("each message of a Telegram group that passes its filter");
    }
    if r.settings.on_startup {
        starts.push("each start of the server");
    }
    if !starts.is_empty() {
        out.push_str(&format!("\nIt also runs on {}.", starts.join(", ")));
    }
    if let Some(token) = &r.webhook {
        out.push_str(&format!("\nIts web address: POST {}", crate::routines::webhook_path(&r.id, token)));
    }
    if !r.steps.is_empty() {
        let bots = app.hub.bots(&caller.person).await?;
        out.push_str("\nSteps after its prompt, in order:");
        for (n, step) in r.steps.iter().enumerate() {
            out.push_str(&format!("\n{}. {}", n + 1, step_line(step, &bots)));
        }
        out.push_str(&format!("\nSteps as routine_update takes them: {}", serde_json::to_string(&r.steps)?));
    }
    // The settings as routine_update takes them; the sender's signing secret is the person's, so only that it is set.
    let mut settings = serde_json::to_value(&r.settings)?;
    if let Some(fields) = settings.as_object_mut() {
        if fields.remove("hookSecret").is_some_and(|v| !v.is_null()) {
            out.push_str("\nIts address checks the sender's signature (the secret is set on its page).");
        }
        fields.retain(|_, v| !(v.is_null() || v == &json!(false) || v == &json!([]) || v == &json!("")));
    }
    out.push_str(&format!("\nSettings as routine_update takes them: {settings}"));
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
    out.push_str(&crate::routine_mend::pending(app, &r).await.unwrap_or_default());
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
        StepKind::Wait => match step.on {
            Some(on) => format!("wait for {}: up to {} days", serde_json::to_value(on).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(), step.days.unwrap_or(7)),
            None => format!("wait: {} minutes", step.minutes.unwrap_or_default()),
        },
        StepKind::Approval => format!("approval: {}", first(&step.question)),
        StepKind::Command => format!("command: {}", first(&step.command)),
        StepKind::Unknown => "a kind of step this server does not know".to_owned(),
    }
}

pub async fn stop(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let whose = whose(app, caller, args, Work::Change("Stop a routine's run")).await?;
    let routine = routine_of(app, caller, &whose, args).await?;
    let going = crate::routines::going(app, &routine.id).await?;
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
    // Only the run's own turn or command is stopped: the chat may be answering the person, or another run.
    let turn = app.hub.running_turn(&chat).await;
    let its_turn = match &turn {
        Some(turn) => sqlx::query_scalar::<_, String>("SELECT run FROM routine_run_turns WHERE turn = ?").bind(turn).fetch_optional(&app.hub.read).await?.as_deref() == Some(run.id.as_str()),
        None => false,
    };
    if its_turn {
        let row = app.hub.chat(&chat).await?.context("the run's chat is gone")?;
        app.runners.send(&row, crate::runner::Command::Stop).await;
    }
    if crate::routine_command::stop_run(&run.id) || its_turn {
        return Ok(format!("Asked the run of {} to stop; it ends as stopped in a moment.", routine.name));
    }
    bail!("{}'s run is between steps that cannot be stopped part way; ask again in a moment.", routine.name)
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
