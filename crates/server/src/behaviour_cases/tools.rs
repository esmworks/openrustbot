//! What a bot may do with its cases: run them, on a text of its own too, and propose one to the person. It has no tool
//! that changes or removes a case, so it cannot make its own checks easier.

use super::{add, announce, checked_target, cleaned, judge, of_target, one_run, proposals, run};
use crate::App;
use crate::hub::Use;
use crate::mcp::{Caller, Tool};
use crate::notes::Error;
use anyhow::{Context, bail};
use protocol::{CaseExpect, CaseKind, CaseRunStatus, CaseTarget, SaveCase};
use serde_json::{Value, json};

pub(crate) const RUN: &str = "eval_run";
pub(crate) const PROPOSE: &str = "eval_propose";

/// Offered where the person may change the bot; running them only when there are some.
pub(crate) async fn offered(app: &App, caller: &Caller) -> Vec<Tool> {
    if app.hub.use_of(&caller.person, &caller.bot) < Some(Use::Edit) {
        return vec![];
    }
    let target = json!({ "type": "string", "enum": ["instructions", "skill", "routine"] });
    let mut tools = vec![Tool {
        name: PROPOSE,
        description: "Propose a behaviour case to the person: one message to you and what you must and must not do with it, kept so a later change to your \
                      instructions, a skill or a routine is checked against it. For a mistake the person corrected that must not come back. It runs once they accept it.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "What must hold, in a few words." },
                "why": { "type": "string", "description": "The mistake it keeps from coming back." },
                "target": target,
                "of": { "type": "string", "description": "The skill's name or the routine's id." },
                "say": { "type": "string", "description": "The message you are given; it stands on its own, with no secrets or personal data." },
                "expect": {
                    "type": "object",
                    "description": "At least one. Words are parts of a tool's name or of your answer, case aside.",
                    "properties": {
                        "noTools": { "type": "boolean" },
                        "toolsLike": { "type": "array", "items": { "type": "string" }, "description": "A step like one of these is taken." },
                        "toolsNone": { "type": "array", "items": { "type": "string" }, "description": "No step like these." },
                        "saysAny": { "type": "array", "items": { "type": "string" }, "description": "The answer has one of these." },
                        "saysNone": { "type": "array", "items": { "type": "string" }, "description": "The answer has none of these." },
                        "noCard": { "type": "boolean", "description": "The person is asked nothing on a card." },
                        "seconds": { "type": "integer" }
                    }
                }
            },
            "required": ["name", "target", "say", "expect"]
        }),
    }];
    if proposals::any(app, &caller.person, &caller.bot).await {
        tools.push(Tool {
            name: RUN,
            description: "Run your behaviour cases, in a trial that changes nothing: those of a target, on a text you mean to propose for it, or all on you as you are. \
                          Each is a turn of yours, so run them before you propose a change, not for its own sake.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "target": target,
                    "of": { "type": "string", "description": "The skill's name or the routine's id." },
                    "text": { "type": "string", "description": "The whole new instructions, skill text or routine prompt to try; needs target." },
                    "run": { "type": "string", "description": "Only a run you started that had not ended: how it went." }
                }
            }),
        });
    }
    tools
}

pub(crate) async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    if app.hub.use_of(&caller.person, &caller.bot) < Some(Use::Edit) {
        bail!("The person you work for may not change this bot, so its cases are not theirs to run or add.");
    }
    let done = if name == PROPOSE { propose(app, caller, args).await } else { run_them(app, caller, args).await };
    done.map_err(|e| anyhow::anyhow!("{e}"))
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())
}

fn target(args: &Value) -> anyhow::Result<Option<CaseTarget>> {
    let kind = match text(args, "target") {
        None => return Ok(None),
        Some("instructions") => CaseKind::Instructions,
        Some("skill") => CaseKind::Skill,
        Some("routine") => CaseKind::Routine,
        Some(other) => bail!("target is instructions, skill or routine, not {other}."),
    };
    Ok(Some(CaseTarget { kind, of: text(args, "of").map(str::to_owned) }))
}

async fn propose(app: &App, caller: &Caller, args: &Value) -> Result<String, Error> {
    let expect: CaseExpect = serde_json::from_value(args.get("expect").cloned().unwrap_or_default()).context("expect is not as the tool asks").map_err(Error::Other)?;
    let new = SaveCase {
        name: text(args, "name").unwrap_or_default().into(),
        why: text(args, "why").unwrap_or_default().into(),
        target: target(args)?.unwrap_or_default(),
        say: text(args, "say").unwrap_or_default().into(),
        expect,
        run: None,
    };
    let new = cleaned(app, &caller.person, &caller.bot, new).await?;
    let whole = serde_json::to_string(&new).map_err(anyhow::Error::from)?;
    if whole.contains(crate::redact::MASK) || crate::redact::redact(&whole, &[]) != whole {
        return Err(Error::Other(anyhow::anyhow!("The case looks to hold a secret. Write it without one.")));
    }
    add(app, &caller.person, &caller.bot, &new, true).await?;
    announce(app, &caller.person, &caller.bot).await;
    Ok(format!("Proposed the case \"{}\". It runs once the person accepts it on your page, under Behaviour checks; tell them in a line.", new.name))
}

async fn run_them(app: &App, caller: &Caller, args: &Value) -> Result<String, Error> {
    let (person, bot) = (&caller.person, &caller.bot);
    let id = match text(args, "run") {
        Some(id) => id.to_owned(),
        None => {
            let of = match target(args)? {
                Some(t) => Some(checked_target(app, person, bot, &t).await?),
                None => None,
            };
            let given = match (text(args, "text"), &of) {
                (Some(_), None) => return Err(Error::Refused(i18n::Key::CasesCandidate.into())),
                (Some(text), Some(t)) => Some(super::wire::candidate(app, bot, t, text)?),
                (None, _) => None,
            };
            let (_, found) = app.hub.bot(bot).await?.context("this bot is gone")?;
            let cases = of_target(app, person, bot, of.as_ref()).await?;
            run::start(app, run::Ask { person, bot: &found, origin: "bot", cases, target: of, text: given }).await?.id
        }
    };
    run::wait(&id, proposals::TOOL_WAIT).await;
    let Some(r) = one_run(app, person, bot, &id).await? else { return Err(Error::Other(anyhow::anyhow!("There is no such run of your cases."))) };
    if r.status == CaseRunStatus::Running {
        return Ok(format!("{} of {} cases have run. Call {RUN} again in a few minutes with run: {id}.", r.results.len(), r.count));
    }
    Ok(judge::words(&r))
}
