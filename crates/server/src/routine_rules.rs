//! What a routine may hold, checked as it is saved: its name, prompt, steps, inputs, settings, and the layout and
//! notes of its flow. A routine runs unattended, so what could not run is refused when the person saves it, not found
//! failing at its time.

use crate::App;
use i18n::{Key, Text};
use crate::notes::Error;
use protocol::{Missed, Otherwise, RoutineInput, RoutineSettings, RoutineStep, STEP_END, StepKind};
use crate::routine_scheduler::CHECK_AGAIN;
use crate::routines::{INPUT_VALUE_MAX, PROMPT_MAX, QUESTION_MAX, STEPS_MAX, TEXT_MAX};

const NAME_MAX: usize = 100;
/// A routine's inputs, at most.
const INPUTS_MAX: usize = 20;
const MODEL_MAX: usize = 200;
/// The longest a wait step waits, and an approval step waits for its answer.
const WAIT_DAYS_MAX: u32 = 30;

pub(crate) fn checked_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX {
        return Err(Error::Refused(Text::with(Key::RoutineNameLength, [("max", NAME_MAX.to_string())])));
    }
    Ok(name.into())
}

pub(crate) fn checked_prompt(prompt: &str) -> Result<String, Error> {
    let prompt = prompt.trim();
    if prompt.is_empty() || prompt.chars().count() > PROMPT_MAX {
        return Err(Error::Refused(Text::with(Key::RoutinePromptLength, [("max", PROMPT_MAX.to_string())])));
    }
    Ok(prompt.into())
}

fn step_problem(key: Key, n: usize) -> Error {
    Error::Refused(Text::with(key, [("step", n.to_string())]))
}

/// The steps as they are saved, or why they cannot be. A route may go back to a step before it; a run counts the
/// times it does and ends after [`protocol::routine_parts::BACKS_MAX`], so a loop always ends.
pub(crate) async fn checked_steps(app: &App, owner: &str, own_bot: &str, steps: &[RoutineStep]) -> Result<Vec<RoutineStep>, Error> {
    // The other bots a step may ask: the owner's own, not archived.
    let mut others = std::collections::HashSet::new();
    for id in steps.iter().filter_map(|s| s.bot.as_deref().map(str::trim)).filter(|b| !b.is_empty() && *b != own_bot) {
        if let Some((whose, b)) = app.hub.bot(id).await?
            && whose == owner
            && b.archived != Some(true)
        {
            others.insert(id.to_owned());
        }
    }
    let engine = app.hub.bot(own_bot).await?.and_then(|(_, b)| b.engine).unwrap_or_default();
    shaped_steps(own_bot, &engine, steps, &others)
}

/// The steps as they are saved, or why they cannot be, with the other bots a step may ask given and the engine of
/// the routine's own bot (which a step's model has to suit).
pub(crate) fn shaped_steps(own_bot: &str, engine: &str, steps: &[RoutineStep], others: &std::collections::HashSet<String>) -> Result<Vec<RoutineStep>, Error> {
    if steps.len() > STEPS_MAX {
        return Err(Error::Refused(Text::with(Key::RoutineStepsMax, [("max", STEPS_MAX.to_string())])));
    }
    let ids: Vec<String> = steps.iter().map(|s| s.id.trim().to_owned()).collect();
    for (i, id) in ids.iter().enumerate() {
        let ok = (1..=40).contains(&id.chars().count())
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && id != STEP_END
            && !ids.iter().take(i).any(|earlier| earlier == id);
        if !ok {
            return Err(Error::Refused(Key::RoutineStepId.into()));
        }
    }
    // A route names a step of the routine, an earlier one or itself to go back; `end` only after a step that ended
    // well.
    let route = |i: usize, target: &Option<String>, end_ok: bool| -> Result<Option<String>, Error> {
        match target.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(STEP_END) if end_ok => Ok(Some(STEP_END.into())),
            Some(t) if ids.iter().any(|id| id == t) => Ok(Some(t.to_owned())),
            Some(_) => Err(step_problem(Key::RoutineStepRoute, i + 1)),
        }
    };
    let filter_ok = |filter: &str, n: usize| -> Result<String, Error> {
        let filter = filter.trim();
        crate::routine_filter::check(filter, |_| true).map_err(|why| Error::Refused(Text::with(Key::RoutineStepFilter, [("step", n.to_string()), ("why", why)])))?;
        Ok(filter.to_owned())
    };
    let mut out = Vec::with_capacity(steps.len());
    for (i, (s, id)) in steps.iter().zip(&ids).enumerate() {
        let n = i + 1;
        let mut step = RoutineStep { id: id.clone(), kind: s.kind, ..Default::default() };
        match s.kind {
            StepKind::Agent => {
                step.prompt = s.prompt.trim().to_owned();
                if step.prompt.is_empty() || step.prompt.chars().count() > PROMPT_MAX {
                    return Err(step_problem(Key::RoutineStepEmpty, n));
                }
                step.bot = match s.bot.as_deref().map(str::trim).filter(|b| !b.is_empty() && *b != own_bot) {
                    None => None,
                    Some(id) if others.contains(id) => Some(id.to_owned()),
                    Some(_) => return Err(step_problem(Key::RoutineStepBot, n)),
                };
                // A model is the routine's own bot's: another bot runs on its own.
                step.model = crate::routine_model::checked(engine, s.model.as_deref(), n)?;
                if step.model.is_some() && step.bot.is_some() {
                    return Err(step_problem(Key::RoutineStepModelBot, n));
                }
                step.on_error = route(i, &s.on_error, false)?;
            }
            StepKind::Notify => {
                step.text = s.text.trim().to_owned();
                step.with_before = s.with_before;
                if step.text.is_empty() && !step.with_before || step.text.chars().count() > TEXT_MAX {
                    return Err(step_problem(Key::RoutineStepEmpty, n));
                }
            }
            StepKind::Fetch => {
                step.url = s.url.trim().to_owned();
                if !crate::fetch::url_ok(&step.url) {
                    return Err(step_problem(Key::RoutineStepUrl, n));
                }
                step.on_error = route(i, &s.on_error, false)?;
            }
            StepKind::Extract => {
                step.fields = s.fields.trim().to_owned();
                if step.fields.chars().count() > 2000 || !crate::fetch::fields(&step.fields).is_some_and(|f| (1..=INPUTS_MAX).contains(&f.len())) {
                    return Err(step_problem(Key::RoutineStepFields, n));
                }
                step.on_error = route(i, &s.on_error, false)?;
            }
            StepKind::Command => {
                step.command = s.command.trim().to_owned();
                if step.command.is_empty() || step.command.chars().count() > crate::routine_command::COMMAND_MAX || step.command.contains('\0') {
                    return Err(Error::Refused(Text::with(Key::RoutineStepCommand, [("step", n.to_string()), ("max", crate::routine_command::COMMAND_MAX.to_string())])));
                }
                let seconds = s.timeout_seconds.unwrap_or(crate::routine_command::TIMEOUT_DEFAULT);
                if !(1..=crate::routine_command::TIMEOUT_MAX).contains(&seconds) {
                    return Err(Error::Refused(Text::with(Key::RoutineStepTimeout, [("step", n.to_string()), ("max", crate::routine_command::TIMEOUT_MAX.to_string())])));
                }
                step.timeout_seconds = Some(seconds);
                step.on_error = route(i, &s.on_error, false)?;
            }
            StepKind::Wait if s.on.is_some() => {
                // An event wait waits days at most, as an approval does, and takes only the events its filter passes.
                if s.on == Some(protocol::WaitOn::Unknown) {
                    return Err(step_problem(Key::RoutineStepKind, n));
                }
                step.on = s.on;
                let days = s.days.unwrap_or(7);
                if !(1..=WAIT_DAYS_MAX).contains(&days) {
                    return Err(Error::Refused(Text::with(Key::RoutineStepDays, [("step", n.to_string()), ("max", WAIT_DAYS_MAX.to_string())])));
                }
                step.days = Some(days);
                step.filter = filter_ok(&s.filter, n)?;
            }
            StepKind::Wait => {
                let minutes = s.minutes.unwrap_or(60);
                if !(1..=WAIT_DAYS_MAX * 24 * 60).contains(&minutes) {
                    return Err(Error::Refused(Text::with(Key::RoutineStepMinutes, [("step", n.to_string()), ("max", WAIT_DAYS_MAX.to_string())])));
                }
                step.minutes = Some(minutes);
            }
            StepKind::Approval => {
                step.question = s.question.trim().to_owned();
                if step.question.is_empty() || step.question.chars().count() > QUESTION_MAX {
                    return Err(step_problem(Key::RoutineStepEmpty, n));
                }
                let days = s.days.unwrap_or(7);
                if !(1..=WAIT_DAYS_MAX).contains(&days) {
                    return Err(Error::Refused(Text::with(Key::RoutineStepDays, [("step", n.to_string()), ("max", WAIT_DAYS_MAX.to_string())])));
                }
                step.days = Some(days);
                step.on_reject = route(i, &s.on_reject, false)?;
            }
            StepKind::Unknown => return Err(step_problem(Key::RoutineStepKind, n)),
        }
        if let Some(when) = &s.when {
            let contains = when.contains.trim().to_owned();
            let ask = when.ask.trim().to_owned();
            let filter = filter_ok(&when.filter, n)?;
            if (contains.is_empty() && ask.is_empty() && filter.is_empty()) || when.otherwise == Otherwise::Unknown {
                return Err(step_problem(Key::RoutineStepWhen, n));
            }
            if ask.chars().count() > crate::routine_ask::ASK_MAX {
                return Err(Error::Refused(Text::with(Key::RoutineStepAsk, [("step", n.to_string()), ("max", crate::routine_ask::ASK_MAX.to_string())])));
            }
            let goto = match when.otherwise {
                Otherwise::Goto => Some(route(i, &when.goto, false)?.ok_or_else(|| step_problem(Key::RoutineStepRoute, n))?),
                _ => None,
            };
            step.when = Some(protocol::StepWhen { contains, filter, goto, ask, absent: when.absent, otherwise: when.otherwise });
        }
        step.next = route(i, &s.next, true)?;
        out.push(step);
    }
    Ok(out)
}

/// Whether `name` may be written as `{{name}}`: a letter or `_` first, then letters, digits and `_`.
pub(crate) fn input_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 40
}

/// Inputs as they are kept, or why they cannot be.
fn checked_inputs(inputs: &[RoutineInput]) -> Result<Vec<RoutineInput>, Error> {
    let bad = || Error::Refused(Text::with(Key::RoutineInputs, [("max", INPUTS_MAX.to_string()), ("len", INPUT_VALUE_MAX.to_string())]));
    if inputs.len() > INPUTS_MAX {
        return Err(bad());
    }
    let mut out: Vec<RoutineInput> = Vec::with_capacity(inputs.len());
    for i in inputs {
        let name = i.name.trim();
        if !input_name_ok(name) || out.iter().any(|o| o.name == name) || i.value.chars().count() > INPUT_VALUE_MAX {
            return Err(bad());
        }
        out.push(RoutineInput { name: name.to_owned(), value: i.value.clone() });
    }
    Ok(out)
}

/// The settings as they are kept, or why they cannot be.
/// Refuses a watched page or a check on a routine that has no times: they are read only at its times, so they
/// would be kept and never looked at, and the person would believe their runs are held back by them.
pub(crate) fn checked_timed(schedule: &protocol::Schedule, s: &RoutineSettings) -> Result<(), Error> {
    let looks = s.watch_url.is_some()
        || s.watch_tool.is_some()
        || s.check_url.is_some()
        || s.check_table.is_some()
        || s.check_file.is_some()
        || !s.check_arrived.is_empty()
        || !s.checks.is_empty();
    if matches!(schedule, protocol::Schedule::Manual {}) && looks {
        return Err(Error::Refused(Key::RoutineUntimedLooks.into()));
    }
    Ok(())
}

pub(crate) fn checked_settings(s: &RoutineSettings) -> Result<RoutineSettings, Error> {
    let ends_on = match s.ends_on.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        None => None,
        Some(d) => match d.parse::<jiff::civil::Date>() {
            Ok(date) => Some(date.to_string()),
            Err(_) => return Err(Error::Refused(Key::RoutineEndsOn.into())),
        },
    };
    if s.missed == Missed::Unknown {
        return Err(Error::Refused(Key::RoutineMissed.into()));
    }
    let model = s.model.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(str::to_owned);
    let watch_url = s.watch_url.as_deref().map(str::trim).filter(|u| !u.is_empty()).map(str::to_owned);
    if watch_url.as_deref().is_some_and(|u| !crate::fetch::url_ok(u) || u.contains(['{', '}'])) {
        return Err(Error::Refused(Key::RoutineWatchUrl.into()));
    }
    let watch_tool = match &s.watch_tool {
        None => None,
        Some(w) => {
            let (connection, tool) = (w.connection.trim(), w.tool.trim());
            let arguments = w.arguments.trim();
            let arguments_ok = arguments.is_empty() || arguments.len() <= 4000 && serde_json::from_str::<serde_json::Value>(arguments).is_ok_and(|v| v.is_object());
            if connection.is_empty() || connection.len() > 100 || tool.is_empty() || tool.len() > 200 || !arguments_ok || watch_url.is_some() {
                return Err(Error::Refused(Key::RoutineWatchTool.into()));
            }
            Some(protocol::WatchedTool { connection: connection.to_owned(), tool: tool.to_owned(), arguments: arguments.to_owned() })
        }
    };
    let check_url = s.check_url.as_deref().map(str::trim).filter(|u| !u.is_empty()).map(str::to_owned);
    if check_url.as_deref().is_some_and(|u| !crate::fetch::url_ok(u) || u.contains(['{', '}'])) {
        return Err(Error::Refused(Key::RoutineCheckUrl.into()));
    }
    let check_holds = s.check_holds.as_deref().map(str::trim).filter(|w| !w.is_empty() && check_url.is_some()).map(|w| w.chars().take(200).collect());
    let check_table = match &s.check_table {
        Some(t) => Some(crate::routine_triggers::checked_table(t)?),
        None => None,
    };
    let check_file = crate::routine_checks::checked_file(s.check_file.as_deref()).ok_or_else(|| Error::Refused(Key::RoutineCheckFile.into()))?;
    let check_arrived = crate::routine_checks::checked_arrivals(&s.check_arrived).ok_or_else(|| Error::Refused(Key::RoutineCheckArrived.into()))?;
    let checks = check_url.is_some() || check_table.is_some() || check_file.is_some() || !check_arrived.is_empty() || !s.checks.is_empty();
    let check_again_minutes = s.check_again_minutes.filter(|m| *m > 0 && checks).map(|m| m.clamp(CHECK_AGAIN.0, CHECK_AGAIN.1));
    if model.as_ref().is_some_and(|m| m.chars().count() > MODEL_MAX) {
        return Err(Error::Refused(Text::with(Key::RoutineModelLength, [("max", MODEL_MAX.to_string())])));
    }
    let triggers = crate::routine_triggers::checked(s)?;
    let send_to = match &s.send_to {
        None => None,
        Some(place) => {
            let channel = place.channel.trim();
            if crate::chatapp::Kind::parse(&place.app).is_none() || channel.is_empty() || channel.len() > 200 || channel.contains(char::is_whitespace) {
                return Err(Error::Refused(Key::RoutineSendTo.into()));
            }
            Some(protocol::ResultPlace { app: place.app.clone(), channel: channel.to_owned() })
        }
    };
    let hook_filter = s.hook_filter.as_deref().map(str::trim).filter(|f| !f.is_empty()).map(str::to_owned);
    if let Some(filter) = &hook_filter {
        crate::routine_filter::check(filter, |_| true).map_err(|why| Error::Refused(Text::with(Key::RoutineTriggerFilter, [("why", why)])))?;
    }
    let checks = crate::routine_conditions::checked(&s.checks)?;
    let otherwise = s.otherwise.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned);
    if otherwise.as_ref().is_some_and(|o| o.chars().count() > OTHERWISE_MAX) {
        return Err(Error::Refused(Text::with(Key::RoutineOtherwiseLength, [("max", OTHERWISE_MAX.to_string())])));
    }
    Ok(RoutineSettings {
        ends_on,
        inputs: checked_inputs(&s.inputs)?,
        missed: s.missed,
        carry_report: s.carry_report,
        on_startup: s.on_startup,
        model,
        watch_url,
        watch_tool,
        check_url,
        check_holds,
        check_table,
        check_file,
        check_arrived,
        check_again_minutes,
        report_only: s.report_only,
        skip_at_limit: s.skip_at_limit,
        hook_filter,
        send_to,
        hook_secret: s.hook_secret.as_deref().map(str::trim).filter(|k| !k.is_empty()).map(|k| k.chars().take(300).collect()),
        // Runs write in the bot's main chat; an older app's ask for a chat apart is taken as that.
        run_in: protocol::RunPlace::Chat,
        email: triggers.email,
        table: triggers.table,
        slack: triggers.slack,
        teams: triggers.teams,
        telegram: triggers.telegram,
        calendar: triggers.calendar,
        whatsapp: triggers.whatsapp,
        hook_post: s.hook_post, hold_repeats: s.hold_repeats,
        checks,
        otherwise,
        gate: s.gate,
    })
}

/// The longest note a routine writes when a check held its time back.
const OTHERWISE_MAX: usize = 2000;

/// The furthest right or down a box or note of the flow view may sit, and the most boxes it places.
const FLOW_MAX: i32 = 20_000;
const LAYOUT_MAX: usize = 64;
/// The most notes a flow view holds, what each says, and how big one may be.
const NOTES_MAX: usize = 30;
const NOTE_TEXT_MAX: usize = 2000;
const NOTE_W: (i32, i32) = (160, 480);
const NOTE_H: (i32, i32) = (96, 480);
const FLOW_ID_MAX: usize = 64;

/// Where the flow view's boxes sit: a box's spot is kept on the canvas, and so many boxes at most.
pub(crate) fn checked_layout(layout: std::collections::BTreeMap<String, protocol::FlowPoint>) -> Result<std::collections::BTreeMap<String, protocol::FlowPoint>, Error> {
    let bad = layout.len() > LAYOUT_MAX
        || layout.iter().any(|(k, p)| k.is_empty() || k.chars().count() > FLOW_ID_MAX || !(0..=FLOW_MAX).contains(&p.x) || !(0..=FLOW_MAX).contains(&p.y));
    if bad {
        return Err(Error::Refused(Key::RoutineFlowLayout.into()));
    }
    Ok(layout)
}

/// The flow view's notes: each with its own id, on the canvas, of a size a note can be, and not too long.
pub(crate) fn checked_notes(notes: Vec<protocol::FlowNote>) -> Result<Vec<protocol::FlowNote>, Error> {
    if notes.len() > NOTES_MAX {
        return Err(Error::Refused(Text::with(Key::RoutineFlowNotes, [("max", NOTES_MAX.to_string())])));
    }
    let mut seen = std::collections::HashSet::new();
    for n in &notes {
        let bad = n.id.is_empty()
            || n.id.chars().count() > FLOW_ID_MAX
            || !seen.insert(n.id.as_str())
            || !(0..=FLOW_MAX).contains(&n.x)
            || !(0..=FLOW_MAX).contains(&n.y)
            || !(NOTE_W.0..=NOTE_W.1).contains(&n.w)
            || !(NOTE_H.0..=NOTE_H.1).contains(&n.h)
            || n.text.chars().count() > NOTE_TEXT_MAX;
        if bad {
            return Err(Error::Refused(Key::RoutineFlowNote.into()));
        }
    }
    // A colour this version does not know is kept as the one it shows.
    Ok(notes.into_iter().map(|n| protocol::FlowNote { color: if n.color == protocol::NoteColor::Unknown { protocol::NoteColor::Yellow } else { n.color }, ..n }).collect())
}

/// Whether a routine that only looks can be held to it: its bot's engine asks before each step, and no step asks
/// another bot, whose turn would not be held.
pub(crate) fn checked_look(bot: &protocol::Bot, settings: &RoutineSettings, steps: &[RoutineStep]) -> Result<(), Error> {
    checked_look_on(bot.engine.as_deref().unwrap_or_default(), &bot.id, settings, steps)
}

/// As [`checked_look`], for a bot of engine `engine` and id `bot`.
pub(crate) fn checked_look_on(engine: &str, bot: &str, settings: &RoutineSettings, steps: &[RoutineStep]) -> Result<(), Error> {
    if !settings.report_only {
        return Ok(());
    }
    if !crate::approvals::can_ask(engine) {
        return Err(Error::Refused(Text::with(Key::RoutineReportOnlyEngine, [("engine", engine.to_owned())])));
    }
    if steps.iter().any(|s| s.kind == StepKind::Agent && s.bot.as_deref().is_some_and(|b| b != bot)) {
        return Err(Error::Refused(Key::RoutineReportOnlyBot.into()));
    }
    // A command is not held to looking: it could change anything its computer reaches.
    if steps.iter().any(|s| s.kind == StepKind::Command) || settings.checks.iter().any(|c| c.kind == protocol::CheckKind::Command) {
        return Err(Error::Refused(Key::RoutineReportOnlyCommand.into()));
    }
    Ok(())
}
