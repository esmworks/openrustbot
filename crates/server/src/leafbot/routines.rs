//! Leaf Bot's routines as this server's: the instruction and schedule, the steps after it, the values it runs with,
//! how it runs, and its flow view. What cannot come over as it was is named in the report; a run's steps come over
//! whole or not at all, as a run that leaves one out does something else.

use super::{Report, Unpacked, millis, str_of};
use crate::hub::ImportRoutine;
use anyhow::Context;
use i18n::Key;
use protocol::{CalendarTrigger, CalendarWhen, CheckKind, FlowNote, FlowPoint, Missed, NumberRule, Otherwise, RoutineCheck, RoutineInput, RoutineSettings, RoutineStep, RunPlace, STEP_END, Schedule, SlackTrigger, StepKind, StepWhen, TableTrigger};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The columns (lower case) of each table that comes over, by whose table and its id: what a table trigger's filter
/// may name.
pub(super) type TableColumns = HashMap<(String, String), Vec<String>>;

/// What a routine needs to know of a bot of the backup.
pub(super) struct BotFact {
    /// The Leaf Bot id of the bot's person.
    pub whose: String,
    pub engine: String,
    pub archived: bool,
}

const STEPS_COMMAND: Key = Key::ImportLostStepsCommand;
const STEPS_EVENT: Key = Key::ImportLostStepsEvent;
const STEPS_CONDITION: Key = Key::ImportLostStepsCondition;
const STEPS_BOT: Key = Key::ImportLostStepsBot;
const STEPS_OTHER: Key = Key::ImportLostStepsOther;
/// What a routine had in Leaf Bot and holds here too, in the settings this server keeps for a routine imported
/// without them.
fn plain_settings() -> RoutineSettings {
    RoutineSettings { missed: Missed::Skip, ..Default::default() }
}

/// Leaf Bot's schedule, when this server can run it as it ran there; otherwise `Unknown`, which never runs until
/// the person gives it a schedule.
pub(super) fn schedule(v: Option<&Value>) -> Schedule {
    let Some(o) = v.and_then(Value::as_object) else { return Schedule::Unknown };
    let text = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
    let number = |k: &str| o.get(k).and_then(Value::as_u64);
    let mapped = match o.get("type").and_then(Value::as_str) {
        Some("hourly") => number("minute").and_then(|m| u8::try_from(m).ok()).map(|minute| Schedule::Hourly { minute }),
        Some("daily") => text("time").map(|time| Schedule::Daily { time }),
        Some("weekdays") => text("time").map(|time| Schedule::Weekdays { time }),
        Some("weekly") => {
            let days = o.get("days").and_then(Value::as_array).map(|d| d.iter().filter_map(|x| x.as_u64()?.try_into().ok()).collect());
            match number("weeks").unwrap_or(1) {
                0 | 1 => days.zip(text("time")).map(|(days, time)| Schedule::Weekly { days, time }),
                // Weeks are counted from the week of its anchor there as here; a count this server does not take is
                // left without a schedule below.
                weeks => days.zip(text("time")).zip(text("anchor")).and_then(|((days, time), from)| Some(Schedule::Weeks { weeks: u8::try_from(weeks).ok()?, days, time, from })),
            }
        }
        Some("monthly") => number("day").and_then(|d| u8::try_from(d).ok()).zip(text("time")).map(|(day, time)| Schedule::Monthly { day, time }),
        // Its days and hours come along; one this server would not take is left without a schedule below.
        Some("interval") => {
            let days = o.get("days").and_then(Value::as_array).map(|d| d.iter().filter_map(|x| x.as_u64()?.try_into().ok()).collect());
            number("minutes").and_then(|m| u32::try_from(m).ok()).map(|minutes| Schedule::Interval { minutes, days, from: text("from"), to: text("to") })
        }
        Some("cron") => text("expr").map(|expr| Schedule::Cron { expr }),
        _ => None,
    };
    // A window whose start comes after its end runs over midnight here; what the earlier app meant by one is not
    // known, so it comes over without a schedule.
    let backwards = |s: &Schedule| match s {
        Schedule::Interval { from: Some(f), to: Some(t), .. } => crate::schedule::parse_time(f).ok() > crate::schedule::parse_time(t).ok(),
        _ => false,
    };
    match mapped {
        Some(s) if crate::schedule::check(&s).is_ok() && !backwards(&s) => s,
        _ => Schedule::Unknown,
    }
}


/// `{{name}}` in a routine's instruction, with the default its inputs gave it.
pub(super) fn fill_inputs(text: &str, inputs: Option<&Value>) -> String {
    let Some(inputs) = inputs.and_then(Value::as_object) else { return text.into() };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        match inputs.get(after[..end].trim()).and_then(Value::as_str) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// The routines that the bot's own person set up (or that predate people), by whose they are: a routine runs in
/// one person's name, and here only on their own bot. Each comes in off, with a chat of its own.
pub(super) fn read_routines(unpacked: &Unpacked, bots: &HashMap<String, BotFact>, tables: &TableColumns, report: &mut Report) -> anyhow::Result<Vec<(String, ImportRoutine)>> {
    let mut routines = vec![];
    for r in unpacked.rows("routines")? {
        let Some((bot, fact)) = str_of(&r, "botId").and_then(|b| bots.get(&b).map(|f| (b, f))) else { continue };
        let whose = fact.whose.clone();
        if str_of(&r, "createdByUserId").is_some_and(|u| u != whose) {
            continue;
        }
        let id = str_of(&r, "id").context("a routine without an id")?;
        let name: String = str_of(&r, "name").unwrap_or_default().trim().chars().take(100).collect();
        let name = if name.is_empty() { "Routine".to_owned() } else { name };
        let written = str_of(&r, "prompt").unwrap_or_default().trim().to_owned();
        // What an import before inputs came over wrote as the instruction, which a second import may fill in.
        let baked_prompt = fill_inputs(&written, r.get("inputs"));
        let mut lost = vec![];
        if written.is_empty() || written.chars().count() > 20_000 {
            lost.push(Key::ImportLostInstruction);
            report.routines_changed.push((name, lost));
            continue;
        }
        let schedule = schedule(r.get("schedule"));
        if schedule == Schedule::Unknown {
            lost.push(Key::ImportLostSchedule);
        }
        let timezone = str_of(&r, "timezone").filter(|tz| crate::schedule::time_zone(tz).is_ok()).unwrap_or_else(|| {
            lost.push(Key::ImportLostTimeZone);
            "UTC".into()
        });
        let set = |k: &str| r.get(k).is_some_and(|v| !v.is_null() && v != &Value::Bool(false) && v.as_str() != Some("") && v.as_array().is_none_or(|a| !a.is_empty()));

        let others: HashSet<String> = bots.iter().filter(|(_, f)| f.whose == whose && !f.archived).map(|(id, _)| id.clone()).collect();
        let steps = match r.get("steps").and_then(Value::as_array).filter(|s| !s.is_empty()) {
            None => vec![],
            Some(old) => steps(old, &bot, &fact.engine, &others, &mut lost).unwrap_or_else(|why| {
                lost.push(why);
                vec![]
            }),
        };
        let own_tables: HashMap<&str, &Vec<String>> = tables.iter().filter(|((w, _), _)| *w == whose).map(|((_, id), c)| (id.as_str(), c)).collect();
        let (settings, inputs_kept) = settings(&r, &own_tables, &mut lost);
        let mut settings = settings;
        let mut steps = steps;
        if !inputs_kept {
            // The values go where the names were, in the steps as in the instruction.
            for step in &mut steps {
                // Not the command: a value written into a command would be shell text, and a command reads
                // `{{name}}` from its environment.
                for text in [&mut step.prompt, &mut step.text, &mut step.question, &mut step.url] {
                    *text = fill_inputs(text, r.get("inputs"));
                }
            }
        }
        if settings.report_only && crate::routines::checked_look_on(&fact.engine, &bot, &settings, &steps).is_err() {
            settings.report_only = false;
            lost.push(Key::ImportLostReportOnly);
        }
        // A connection's tool checked first names a connection, which does not come over.
        if set("check") {
            lost.push(Key::ImportLostCheck);
        }
        // The table, Slack and calendar starts come over in `settings`. A start from mail does not: there it meant mail
        // sent to the bot's own address, and here it means the person's Gmail inbox.
        if set("emailTrigger") {
            lost.push(Key::ImportLostEmailTrigger);
        }
        if ["webhookToken", "slackReaction", "teamsTrigger", "whatsappGroup", "whatsappPeople"].iter().any(|k| set(k)) {
            lost.push(Key::ImportLostTriggers);
        }
        if set("slackChannel") {
            lost.push(Key::ImportLostSlack);
        }
        // The boxes' places name steps, so they go with them.
        let had_steps = r.get("steps").and_then(Value::as_array).is_some_and(|s| !s.is_empty());
        let layout = if had_steps && steps.is_empty() { BTreeMap::new() } else { layout(r.get("flowLayout")) };
        let notes = notes(r.get("flowNotes"), &mut lost);
        if !lost.is_empty() {
            report.routines_changed.push((name.clone(), lost));
        }
        let created_at = millis(r.get("createdAt")).unwrap_or_else(crate::now_ms);
        routines.push((whose, ImportRoutine {
            chat: format!("routine-{id}"),
            id,
            bot,
            name,
            prompt: if inputs_kept { written } else { baked_prompt.clone() },
            baked_prompt,
            schedule,
            timezone,
            last_run_at: millis(r.get("lastRunAt")),
            created_at,
            steps,
            settings,
            layout,
            notes,
        }));
    }
    Ok(routines)
}

/// Leaf Bot's steps as this server's, or why they cannot come over.
fn steps(old: &[Value], own_bot: &str, engine: &str, others: &HashSet<String>, lost: &mut Vec<Key>) -> Result<Vec<RoutineStep>, Key> {
    let ids: Vec<&str> = old.iter().map(|s| s.get("id").and_then(Value::as_str).map_or("", str::trim)).collect();
    let mut out = Vec::with_capacity(old.len());
    let mut model_lost = false;
    for (i, s) in old.iter().enumerate() {
        let Some(s) = s.as_object() else { return Err(STEPS_OTHER) };
        let Some(id) = ids.get(i) else { return Err(STEPS_OTHER) };
        let text = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        // A route back to this step or one before it runs here as it did there, as many times at most.
        let route = |k: &str| -> Result<Option<String>, Key> {
            match s.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                None => Ok(None),
                Some(t) if t != STEP_END && !ids.contains(&t) => Err(STEPS_OTHER),
                Some(t) => Ok(Some(t.to_owned())),
            }
        };
        let number = |k: &str| s.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        let mut step = RoutineStep { id: (*id).to_owned(), next: route("next")?, ..Default::default() };
        match s.get("kind").and_then(Value::as_str) {
            Some("agent") => {
                step.kind = StepKind::Agent;
                step.prompt = text("prompt");
                step.bot = Some(text("bot")).filter(|b| !b.is_empty() && b != own_bot);
                if step.bot.as_ref().is_some_and(|b| !others.contains(b)) {
                    return Err(STEPS_BOT);
                }
                step.on_error = route("onError")?;
                // A step's own model comes over when this bot's engine takes it and the step is the routine's own
                // bot's (another bot runs on its own model).
                let model = text("model");
                if !model.is_empty() {
                    match crate::routine_model::checked(engine, Some(&model), i + 1) {
                        Ok(m) if step.bot.is_none() => step.model = m,
                        _ => model_lost = true,
                    }
                }
            }
            Some("approval") => {
                step.kind = StepKind::Approval;
                step.question = text("question");
                step.days = Some(number("timeoutDays").unwrap_or(7));
                step.on_reject = route("onReject")?;
            }
            Some("notify") => {
                step.kind = StepKind::Notify;
                step.text = text("text");
                step.with_before = s.get("withBefore").and_then(Value::as_bool).unwrap_or(true);
            }
            Some("wait") if s.get("on").and_then(Value::as_str) == Some("time") => {
                step.kind = StepKind::Wait;
                step.minutes = Some(number("minutes").unwrap_or(60));
            }
            Some("wait") => {
                step.kind = StepKind::Wait;
                step.on = Some(match s.get("on").and_then(Value::as_str) {
                    // Its web address does not come over, so what calls it would never reach the step.
                    Some("email") => protocol::WaitOn::Mail,
                    Some("chat") => protocol::WaitOn::Reply,
                    _ => return Err(STEPS_EVENT),
                });
                step.days = Some(number("timeoutDays").unwrap_or(7));
                step.filter = s.get("filter").and_then(Value::as_str).unwrap_or("").trim().to_owned();
            }
            Some("fetch") => {
                step.kind = StepKind::Fetch;
                step.url = text("url");
                step.on_error = route("onError")?;
            }
            Some("extract") => {
                step.kind = StepKind::Extract;
                step.fields = s.get("fields").and_then(Value::as_str).unwrap_or("").to_owned();
                step.on_error = route("onError")?;
            }
            Some("command") => {
                step.kind = StepKind::Command;
                step.command = text("command");
                if step.command.is_empty() || step.command.chars().count() > crate::routine_command::COMMAND_MAX {
                    return Err(STEPS_COMMAND);
                }
                step.timeout_seconds = Some(number("timeoutSeconds").unwrap_or(crate::routine_command::TIMEOUT_DEFAULT).clamp(1, crate::routine_command::TIMEOUT_MAX));
                step.on_error = route("onError")?;
            }
            _ => return Err(STEPS_OTHER),
        }
        if let Some(w) = s.get("when").and_then(Value::as_object) {
            let contains = w.get("contains").and_then(Value::as_str).unwrap_or("").trim().to_owned();
            let filter = w.get("filter").and_then(Value::as_str).unwrap_or("").trim();
            let goto = match w.get("goto").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                Some(t) if t == STEP_END || ids.contains(&t) => Some(t.to_owned()),
                Some(_) => return Err(STEPS_CONDITION),
                None => None,
            };
            let otherwise = match w.get("otherwise").and_then(Value::as_str).unwrap_or("skip") {
                "skip" => Otherwise::Skip,
                "end" => Otherwise::End,
                "goto" if goto.is_some() => Otherwise::Goto,
                _ => return Err(STEPS_CONDITION),
            };
            // None at all ("something reached it") is not said here.
            if contains.is_empty() && filter.is_empty() {
                return Err(STEPS_CONDITION);
            }
            step.when = Some(StepWhen {
                contains,
                filter: filter.to_owned(),
                goto: goto.filter(|_| otherwise == Otherwise::Goto),
                ask: String::new(),
                absent: w.get("absent").and_then(Value::as_bool).unwrap_or(false),
                otherwise,
            });
        }
        out.push(step);
    }
    let shaped = crate::routines::shaped_steps(own_bot, engine, &out, others).map_err(|_| STEPS_OTHER)?;
    if model_lost {
        lost.push(Key::ImportLostStepModel);
    }
    Ok(shaped)
}

/// How the routine ran, and whether its inputs came with it (otherwise their values are written into its
/// instruction). A setting this server would refuse is left out on its own, so the others still come.
fn settings(r: &Map<String, Value>, tables: &HashMap<&str, &Vec<String>>, lost: &mut Vec<Key>) -> (RoutineSettings, bool) {
    let on = |k: &str| r.get(k).and_then(Value::as_bool).unwrap_or(false);
    let text = |k: &str| str_of(r, k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let alone = |one: RoutineSettings| crate::routines::checked_settings(&one).is_ok();
    let mut s = RoutineSettings {
        ends_on: text("endsOn"),
        inputs: r
            .get("inputs")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| RoutineInput { name: k.clone(), value: v.as_str().unwrap_or_default().to_owned() }).collect())
            .unwrap_or_default(),
        missed: if str_of(r, "missed").as_deref() == Some("skip") { Missed::Skip } else { Missed::Run },
        carry_report: on("carryReport"),
        on_startup: on("onStartup"),
        model: text("model"),
        watch_url: text("watchUrl"),
        report_only: on("reportOnly"),
        // Leaf Bot ran a routine in the bot's main conversation unless told otherwise.
        run_in: if r.get("inMain") == Some(&Value::Bool(false)) { RunPlace::Own } else { RunPlace::Chat },
        ..Default::default()
    };
    let mut inputs_kept = true;
    if !alone(RoutineSettings { inputs: s.inputs.clone(), ..Default::default() }) {
        s.inputs.clear();
        inputs_kept = false;
        lost.push(Key::ImportLostInputs);
    }
    if !alone(RoutineSettings { ends_on: s.ends_on.clone(), ..Default::default() }) {
        s.ends_on = None;
        lost.push(Key::ImportLostLastDay);
    }
    if !alone(RoutineSettings { model: s.model.clone(), ..Default::default() }) {
        s.model = None;
        lost.push(Key::ImportLostModel);
    }
    if !alone(RoutineSettings { watch_url: s.watch_url.clone(), ..Default::default() }) {
        s.watch_url = None;
        lost.push(Key::ImportLostWatchUrl);
    }
    // Starts from a table, a Slack channel or the calendar, each kept only when this server takes it as it was set.
    let mut starts = RoutineSettings::default();
    if let Some(id) = text("tableTrigger") {
        let filter = text("tableFilter").unwrap_or_default();
        starts.table = tables.get(id.as_str()).filter(|columns| crate::routine_filter::check(&filter, |f| columns.iter().any(|c| c == f)).is_ok()).map(|_| TableTrigger { table: id, filter });
        if starts.table.is_none() {
            lost.push(Key::ImportLostTriggerFilter);
        }
    }
    if let Some(channel) = text("slackTrigger") {
        starts.slack = Some(SlackTrigger { channel, filter: text("slackFilter").unwrap_or_default(), reactions: false }).filter(|t| alone(RoutineSettings { slack: Some(t.clone()), ..Default::default() }));
        if starts.slack.is_none() {
            lost.push(Key::ImportLostTriggerFilter);
        }
    }
    // The person's own reaction anywhere in the workspace is not a trigger here: a reaction is watched in one channel,
    // from anyone, and holding it to the emoji would stop the channel's messages starting the routine.
    if text("slackReaction").is_some_and(|r| !r.trim().is_empty()) {
        lost.push(Key::ImportLostTriggerFilter);
    }
    if let Some(c) = r.get("calendarTrigger").and_then(Value::as_object) {
        let when = match c.get("when").and_then(Value::as_str) {
            Some("after") => CalendarWhen::After,
            _ => CalendarWhen::Before,
        };
        let minutes = c.get("minutes").and_then(Value::as_u64).and_then(|m| u32::try_from(m).ok()).unwrap_or(15);
        let filter = c.get("filter").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        starts.calendar = Some(CalendarTrigger { when, minutes, filter }).filter(|t| alone(RoutineSettings { calendar: Some(t.clone()), ..Default::default() }));
        if starts.calendar.is_none() {
            lost.push(Key::ImportLostTriggerFilter);
        }
    }
    s.table = starts.table;
    s.slack = starts.slack;
    s.calendar = starts.calendar;
    if let Some(c) = r.get("condition").filter(|c| !c.is_null()) {
        match condition(c, tables) {
            Some((checks, otherwise, again)) if alone(RoutineSettings { checks: checks.clone(), otherwise: otherwise.clone(), ..Default::default() }) => {
                s.checks = checks;
                s.otherwise = otherwise;
                s.check_again_minutes = again;
            }
            _ => lost.push(Key::ImportLostCheck),
        }
    }
    match crate::routines::checked_settings(&s) {
        Ok(s) => (s, inputs_kept),
        Err(_) => {
            lost.push(Key::ImportLostSettings);
            (plain_settings(), false)
        }
    }
}

/// The checks made before a run at its time, its note when they hold it back and how often it looks again; none when
/// one of them cannot be made here as it was there (a connection's tool, a file pattern, a number above or below its
/// average), since the others alone would let runs through that the person held back.
fn condition(v: &Value, tables: &HashMap<&str, &Vec<String>>) -> Option<(Vec<RoutineCheck>, Option<String>, Option<u32>)> {
    let o = v.as_object()?;
    let mut checks = vec![];
    for c in o.get("checks")?.as_array()? {
        let c = c.as_object()?;
        let text = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        let absent = c.get("absent").and_then(Value::as_bool).unwrap_or(false);
        let hours = c.get("withinHours").and_then(Value::as_u64).and_then(|h| u32::try_from(h).ok()).filter(|h| *h > 0);
        let base = RoutineCheck { absent, ask: text("ask"), ..Default::default() };
        checks.push(match c.get("kind").and_then(Value::as_str)? {
            "page" => RoutineCheck { kind: CheckKind::Page, url: text("url"), contains: text("contains"), ..base },
            "email" => RoutineCheck { kind: CheckKind::Mail, filter: text("filter"), hours, ..base },
            "whatsapp" => RoutineCheck { kind: CheckKind::Whatsapp, filter: text("filter"), hours, ..base },
            "table" if tables.contains_key(text("tableId").as_str()) => RoutineCheck { kind: CheckKind::Table, table: text("tableId"), filter: text("filter"), ..base },
            // Files in the bot's own folder, by a name or a pattern, a count and an age; "since midnight" (0 hours)
            // and character classes have no form here.
            "files" if c.get("folder").and_then(Value::as_str).unwrap_or("bot") == "bot"
                && c.get("withinHours").and_then(Value::as_u64) != Some(0)
                && !text("pattern").contains(['[', ']']) =>
            {
                let min = c.get("min").and_then(Value::as_u64).and_then(|m| u32::try_from(m).ok()).filter(|m| *m > 1);
                RoutineCheck { kind: CheckKind::File, path: text("pattern"), min, hours, ..base }
            }
            "number" if c.get("from").and_then(Value::as_str) == Some("page") => {
                let threshold = c.get("threshold").and_then(Value::as_f64)?;
                let mut rule = NumberRule { path: text("path"), ..Default::default() };
                match (c.get("than").and_then(Value::as_str).unwrap_or("value"), c.get("op").and_then(Value::as_str)?) {
                    ("value", "above") => rule.above = Some(threshold),
                    ("value", "below") => rule.below = Some(threshold),
                    ("average", "either") => {
                        rule.away = Some(threshold);
                        rule.readings = c.get("window").and_then(Value::as_u64).and_then(|w| u32::try_from(w).ok());
                    }
                    _ => return None,
                }
                RoutineCheck { kind: CheckKind::Number, url: text("url"), number: Some(rule), ..base }
            }
            _ => return None,
        });
    }
    let otherwise = o.get("otherwise").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    let again = o.get("recheckMinutes").and_then(Value::as_u64).and_then(|m| u32::try_from(m).ok()).filter(|m| *m > 0);
    (!checks.is_empty()).then_some((checks, otherwise, again))
}

/// Where the flow view's boxes sat; places this server would not keep are left to it.
fn layout(v: Option<&Value>) -> BTreeMap<String, FlowPoint> {
    v.and_then(|v| serde_json::from_value(v.clone()).ok())
        .and_then(|l| crate::routines::checked_layout(l).ok())
        .unwrap_or_default()
}

/// The notes written on the flow view.
fn notes(v: Option<&Value>, lost: &mut Vec<Key>) -> Vec<FlowNote> {
    let Some(v) = v.filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) else { return vec![] };
    match serde_json::from_value(v.clone()).ok().and_then(|n| crate::routines::checked_notes(n).ok()) {
        Some(notes) => notes,
        None => {
            lost.push(Key::ImportLostFlowNotes);
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_file_check_comes_over_with_its_pattern_count_and_age_but_not_since_midnight() {
        let tables = HashMap::new();
        let of = |c: Value| condition(&json!({ "checks": [c] }), &tables).map(|(c, _, _)| c);
        let c = of(json!({ "kind": "files", "pattern": "in/*.csv", "min": 3, "withinHours": 24 })).unwrap();
        let c = c.first().unwrap();
        assert_eq!((c.kind, c.path.as_str(), c.min, c.hours), (CheckKind::File, "in/*.csv", Some(3), Some(24)));
        assert!(of(json!({ "kind": "files", "pattern": "in/*.csv", "withinHours": 0 })).is_none());
        assert!(of(json!({ "kind": "files", "pattern": "x", "folder": "group" })).is_none());
    }

    #[test]
    fn only_schedules_that_run_as_they_did_come_over() {
        let s = |v: Value| schedule(Some(&v));
        assert_eq!(s(json!({ "type": "daily", "time": "09:00" })), Schedule::Daily { time: "09:00".into() });
        assert_eq!(s(json!({ "type": "weekly", "days": [1, 3], "time": "08:30" })), Schedule::Weekly { days: vec![1, 3], time: "08:30".into() });
        assert_eq!(
            s(json!({ "type": "weekly", "days": [5], "time": "10:00", "weeks": 2, "anchor": "2026-11-06" })),
            Schedule::Weeks { weeks: 2, days: vec![5], time: "10:00".into(), from: "2026-11-06".into() }
        );
        assert_eq!(s(json!({ "type": "weekly", "days": [5], "time": "10:00", "weeks": 8, "anchor": "2026-11-06" })), Schedule::Unknown);
        assert_eq!(s(json!({ "type": "weekly", "days": [5], "time": "10:00", "weeks": 2 })), Schedule::Unknown);
        assert_eq!(s(json!({ "type": "interval", "minutes": 30 })), Schedule::Interval { minutes: 30, days: None, from: None, to: None });
        assert_eq!(
            s(json!({ "type": "interval", "minutes": 30, "days": [1, 2], "from": "09:00", "to": "17:00" })),
            Schedule::Interval { minutes: 30, days: Some(vec![1, 2]), from: Some("09:00".into()), to: Some("17:00".into()) }
        );
        assert_eq!(s(json!({ "type": "interval", "minutes": 30, "from": "17:00", "to": "09:00" })), Schedule::Unknown);
        assert_eq!(s(json!({ "type": "once", "date": "2026-12-24", "time": "09:00" })), Schedule::Unknown);
        assert_eq!(s(json!({ "type": "unscheduled" })), Schedule::Unknown);
        assert_eq!(s(json!({ "type": "daily", "time": "25:00" })), Schedule::Unknown);
    }

    #[test]
    fn a_routines_inputs_fill_its_instruction() {
        let inputs = json!({ "konu": "İzmir", "x": "1" });
        assert_eq!(fill_inputs("{{konu}} ve {{ x }}, {{yok}} {{", Some(&inputs)), "İzmir ve 1, {{yok}} {{");
        assert_eq!(fill_inputs("sade", None), "sade");
    }

    fn read_on(engine: &str, old: Value) -> (Result<Vec<RoutineStep>, Key>, Vec<Key>) {
        let others: HashSet<String> = ["b-other".to_owned()].into();
        let mut lost = vec![];
        let steps = steps(old.as_array().unwrap(), "b-own", engine, &others, &mut lost);
        (steps, lost)
    }

    fn read(old: Value) -> (Result<Vec<RoutineStep>, Key>, Vec<Key>) {
        read_on("claude", old)
    }

    #[test]
    fn a_command_step_and_an_own_bots_model_come_over_and_what_cannot_stays_behind() {
        let (steps, lost) = read(json!([
            { "id": "draft", "kind": "agent", "prompt": "Yaz", "model": "claude-opus-4-1" },
            { "id": "run", "kind": "command", "command": "wc -c", "timeoutSeconds": 9000, "onError": "tell" },
            { "id": "short", "kind": "command", "command": "ls" },
            { "id": "tell", "kind": "notify", "text": "Bitti" }
        ]));
        let steps = steps.unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        assert_eq!(steps[0].model.as_deref(), Some("claude-opus-4-1"));
        // The timeout is kept, as far as this server gives one.
        assert_eq!((steps[1].kind, steps[1].command.as_str(), steps[1].timeout_seconds, steps[1].on_error.as_deref()), (StepKind::Command, "wc -c", Some(600), Some("tell")));
        assert_eq!(steps[2].timeout_seconds, Some(60));

        // A model the bot's engine cannot take, or on a step that asks another bot, is dropped and reported; the steps stay.
        let (steps, lost) = read_on("codezal", json!([{ "id": "a", "kind": "agent", "prompt": "x", "model": "opus" }]));
        assert_eq!((steps.unwrap()[0].model.clone(), lost), (None, vec![Key::ImportLostStepModel]));
        let (steps, lost) = read(json!([{ "id": "a", "kind": "agent", "prompt": "x", "model": "claude opus" }]));
        assert_eq!((steps.unwrap()[0].model.clone(), lost), (None, vec![Key::ImportLostStepModel]));
        let (steps, _) = read_on("codezal", json!([{ "id": "a", "kind": "agent", "prompt": "x", "model": "openai/gpt-5" }]));
        assert_eq!(steps.unwrap()[0].model.as_deref(), Some("openai/gpt-5"));
    }

    #[test]
    fn table_slack_and_calendar_starts_come_over_when_this_server_takes_them() {
        let row = |v: Value| v.as_object().unwrap().clone();
        let columns = vec!["durum".to_owned()];
        let tables: HashMap<&str, &Vec<String>> = [("tb-pay", &columns)].into();
        let mut lost = vec![];
        let (s, _) = settings(
            &row(json!({
                "tableTrigger": "tb-pay", "tableFilter": "Durum=todo",
                "slackTrigger": "C0123456789", "slackFilter": "text~=down",
                "calendarTrigger": { "when": "after", "minutes": 10, "filter": "title~=müşteri" }
            })),
            &tables,
            &mut lost,
        );
        assert!(lost.is_empty(), "{lost:?}");
        assert_eq!(s.table, Some(TableTrigger { table: "tb-pay".into(), filter: "Durum=todo".into() }));
        assert_eq!(s.slack, Some(SlackTrigger { channel: "C0123456789".into(), filter: "text~=down".into(), reactions: false }));
        assert_eq!(s.calendar, Some(CalendarTrigger { when: CalendarWhen::After, minutes: 10, filter: "title~=müşteri".into() }));

        // A table that did not come over, a column it lacks, a channel this server does not read and a filter field
        // it does not know are each reported, and the other starts stay.
        let mut lost = vec![];
        let (s, _) = settings(
            &row(json!({
                "tableTrigger": "tb-gone", "slackTrigger": "general", "calendarTrigger": { "when": "before", "minutes": 5, "filter": "mood=happy" }
            })),
            &tables,
            &mut lost,
        );
        assert_eq!((s.table, s.slack, s.calendar), (None, None, None));
        assert_eq!(lost, [Key::ImportLostTriggerFilter; 3]);
        let mut lost = vec![];
        let (s, _) = settings(&row(json!({ "tableTrigger": "tb-pay", "tableFilter": "Tutar=1" })), &tables, &mut lost);
        assert_eq!((s.table, lost), (None, vec![Key::ImportLostTriggerFilter]));
    }

    #[test]
    fn steps_come_over_with_their_routes_and_conditions() {
        let (steps, lost) = read(json!([
            { "id": "draft", "kind": "agent", "prompt": "Yaz", "model": "opus", "bot": "b-other", "onError": "tell", "next": "" },
            { "id": "ask", "kind": "approval", "question": "Göndereyim mi?", "timeoutDays": 3, "onReject": "end2",
              "when": { "contains": "taslak", "filter": "", "absent": false, "otherwise": "end" } },
            { "id": "wait", "kind": "wait", "on": "time", "minutes": 30, "filter": "", "timeoutDays": 7 },
            { "id": "page", "kind": "fetch", "url": "https://example.com/{{konu}}" },
            { "id": "pick", "kind": "extract", "fields": "fiyat=data.price" },
            { "id": "tell", "kind": "notify", "text": "Bitti", "next": "end" },
            { "id": "end2", "kind": "notify", "text": "Vazgeçildi", "withBefore": false }
        ]));
        let steps = steps.unwrap();
        assert_eq!(lost, [Key::ImportLostStepModel]);
        assert_eq!(steps.iter().map(|s| s.kind).collect::<Vec<_>>(), [
            StepKind::Agent,
            StepKind::Approval,
            StepKind::Wait,
            StepKind::Fetch,
            StepKind::Extract,
            StepKind::Notify,
            StepKind::Notify
        ]);
        assert_eq!((steps[0].bot.as_deref(), steps[0].on_error.as_deref(), steps[0].next.as_deref()), (Some("b-other"), Some("tell"), None));
        assert_eq!((steps[1].days, steps[1].on_reject.as_deref()), (Some(3), Some("end2")));
        assert_eq!(steps[1].when, Some(StepWhen { contains: "taslak".into(), otherwise: Otherwise::End, ..Default::default() }));
        assert_eq!(steps[2].minutes, Some(30));
        assert_eq!((steps[5].with_before, steps[5].next.as_deref()), (true, Some("end")));
        assert!(!steps[6].with_before);
    }

    #[test]
    fn checks_before_a_run_come_over_all_together_or_not_at_all() {
        let tables = HashMap::new();
        let page = json!({ "kind": "page", "url": "https://example.com/stok", "contains": "var", "absent": false });
        let price = json!({ "kind": "number", "from": "page", "url": "https://example.com/fiyat", "path": "Fiyat:", "op": "either", "than": "average", "threshold": 10, "window": 5 });
        let mail = json!({ "kind": "email", "filter": "from~=bank", "withinHours": 24, "ask": "Is a payment due?" });
        let (checks, otherwise, again) = condition(&json!({ "checks": [page, price, mail], "recheckMinutes": 15, "recheckUntil": "18:00", "otherwise": "Bugün yok." }), &tables).unwrap();
        assert_eq!(checks.len(), 3);
        assert_eq!((checks[0].kind, checks[0].contains.as_str()), (CheckKind::Page, "var"));
        assert_eq!(checks[1].number, Some(NumberRule { path: "Fiyat:".into(), away: Some(10.0), readings: Some(5), ..Default::default() }));
        assert_eq!((checks[2].kind, checks[2].hours, checks[2].ask.as_str()), (CheckKind::Mail, Some(24), "Is a payment due?"));
        assert_eq!((otherwise.as_deref(), again), (Some("Bugün yok."), Some(15)));
        // One check that cannot be made here leaves them all behind.
        let tool = json!({ "kind": "tool", "connectionId": "c1", "tool": "list" });
        assert!(condition(&json!({ "checks": [page, tool] }), &tables).is_none());
        let above_average = json!({ "kind": "number", "from": "page", "url": "https://example.com", "op": "above", "than": "average", "threshold": 5 });
        assert!(condition(&json!({ "checks": [above_average] }), &tables).is_none());
        assert!(condition(&json!({ "checks": [{ "kind": "files", "pattern": "[ab].pdf" }] }), &tables).is_none());
    }

    #[test]
    fn steps_this_server_cannot_run_as_they_ran_stay_behind_whole() {
        let one = |s: Value| read(json!([{ "id": "a", "kind": "notify", "text": "x" }, s])).0;
        assert_eq!(one(json!({ "id": "b", "kind": "command", "command": "  " })), Err(STEPS_COMMAND));
        assert_eq!(one(json!({ "id": "b", "kind": "wait", "on": "telepathy" })), Err(STEPS_EVENT));
        assert_eq!(one(json!({ "id": "b", "kind": "notify", "text": "x", "next": "zz" })), Err(STEPS_OTHER));
        assert_eq!(one(json!({ "id": "b", "kind": "notify", "text": "x", "when": { "contains": "" } })), Err(STEPS_CONDITION));
        assert_eq!(one(json!({ "id": "b", "kind": "notify", "text": "x", "when": { "contains": "ok", "otherwise": "goto", "goto": "zz" } })), Err(STEPS_CONDITION));
        // Waits for an event, routes back and conditions that go elsewhere come over.
        let wait = one(json!({ "id": "b", "kind": "wait", "on": "chat", "timeoutDays": 3, "filter": "ok" })).unwrap();
        assert_eq!((wait[1].on, wait[1].days, wait[1].filter.as_str()), (Some(protocol::WaitOn::Reply), Some(3), "ok"));
        assert_eq!(one(json!({ "id": "b", "kind": "notify", "text": "x", "next": "a" })).unwrap()[1].next.as_deref(), Some("a"));
        let when = one(json!({ "id": "b", "kind": "notify", "text": "x", "when": { "filter": "status=ok", "otherwise": "goto", "goto": "a" } })).unwrap();
        assert_eq!(when[1].when, Some(StepWhen { filter: "status=ok".into(), otherwise: Otherwise::Goto, goto: Some("a".into()), ..Default::default() }));
        assert_eq!(one(json!({ "id": "b", "kind": "agent", "prompt": "x", "bot": "b-gone" })), Err(STEPS_BOT));
        assert_eq!(one(json!({ "id": "b", "kind": "fetch", "url": "ftp://example.com" })), Err(STEPS_OTHER));
        assert_eq!(one(json!({ "kind": "notify", "text": "x" })), Err(STEPS_OTHER));
        // The routine's own bot named on a step is the routine's own.
        assert!(one(json!({ "id": "b", "kind": "agent", "prompt": "x", "bot": "b-own" })).unwrap()[1].bot.is_none());
    }

    #[test]
    fn settings_come_over_and_one_this_server_refuses_stays_behind_alone() {
        let row = |v: Value| v.as_object().unwrap().clone();
        let mut lost = vec![];
        let (s, inputs) = settings(
            &row(json!({ "inputs": { "konu": "İzmir" }, "endsOn": "2027-01-31", "missed": "skip", "carryReport": true, "onStartup": true,
                         "model": "claude-opus-4-1", "watchUrl": "https://example.com/fiyat", "reportOnly": true, "inMain": false })),
            &HashMap::new(),
            &mut lost,
        );
        assert!(inputs && lost.is_empty(), "{lost:?}");
        assert_eq!(s, RoutineSettings {
            ends_on: Some("2027-01-31".into()),
            inputs: vec![RoutineInput { name: "konu".into(), value: "İzmir".into() }],
            missed: Missed::Skip,
            carry_report: true,
            on_startup: true,
            model: Some("claude-opus-4-1".into()),
            watch_url: Some("https://example.com/fiyat".into()),
            report_only: true,
            run_in: RunPlace::Own,
            ..Default::default()
        });

        let mut lost = vec![];
        let (s, inputs) = settings(&row(json!({ "endsOn": "someday", "watchUrl": "ftp://example.com", "missed": "run", "inMain": true })), &HashMap::new(), &mut lost);
        assert!(inputs);
        assert_eq!(lost, [Key::ImportLostLastDay, Key::ImportLostWatchUrl]);
        assert_eq!((s.ends_on, s.watch_url, s.missed, s.run_in), (None, None, Missed::Run, RunPlace::Chat));
    }
}
