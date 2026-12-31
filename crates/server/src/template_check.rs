//! What a team file may hold. Everything is checked before anything is made, with the same checks as what a person
//! makes by hand, so a team is made whole or refused with the part that is wrong.
//!
//! A file comes from anyone, so what it cannot do is a matter of its shape and not of trust: it has no field for an
//! account, a connection's sign-in, a folder, a person or a right over the server, a field it does not have is refused
//! rather than passed over, its rules can only hold a bot back, and a text that looks like a key is refused.

use std::collections::{HashMap, HashSet};

use i18n::{Key, Locale, Text};
use protocol::{DelegateWay, EscalateOn, RoutineSettings, Schedule, TEMPLATE_VERSION, TeamTemplate, TemplateAgent, TemplateRoutine, TemplateRoutineSettings};
use serde_json::Value;

use crate::api::{Failure, bad, check_bot_fields, name};
use crate::notes::Error;

pub const AGENTS_MAX: usize = 12;
const TASKS_MAX: usize = 50;
const ROUTINES_MAX: usize = 30;
const PARAMS_MAX: usize = 10;
const SKILLS_MAX: usize = 20;
const ANSWER_MAX: usize = 200;
/// How large a file may be, as JSON.
const SIZE_MAX: usize = 1_000_000;

/// Reads a team file and checks all of it.
pub fn read(given: Value, locale: Locale) -> Result<TeamTemplate, Failure> {
    // Said first: a file of a later version may hold anything.
    if let Some(version) = given.get("version").and_then(Value::as_u64).filter(|v| *v != u64::from(TEMPLATE_VERSION)) {
        return Err(bad(Text::with(Key::TemplateVersion, [("version", version.to_string()), ("known", TEMPLATE_VERSION.to_string())])));
    }
    if given.to_string().len() > SIZE_MAX {
        return Err(bad(Key::TemplateTooBig));
    }
    let t: TeamTemplate = serde_json::from_value(given.clone()).map_err(|e| bad(Text::with(Key::TemplateUnreadable, [("why", e.to_string())])))?;
    let kept = serde_json::to_value(&t).map_err(anyhow::Error::from)?;
    if let Some(field) = lost(&given, &kept, "") {
        return Err(bad(Text::with(Key::TemplateUnknown, [("field", field)])));
    }
    check(&t, locale)?;
    Ok(t)
}

/// Where `given` says something that reading it lost: a field this server has no place for, or a word it reads as
/// another.
fn lost(given: &Value, kept: &Value, at: &str) -> Option<String> {
    let nothing = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    match (given, kept) {
        (Value::Object(g), Value::Object(k)) => g.iter().find_map(|(name, v)| {
            let at = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
            match k.get(name) {
                Some(kept) => lost(v, kept, &at),
                // A part that says nothing but its defaults is not written again.
                None if nothing(v) => None,
                None => match v {
                    Value::Object(inner) if inner.values().all(nothing) => None,
                    _ => Some(at),
                },
            }
        }),
        (Value::Array(g), Value::Array(k)) if g.len() == k.len() => g.iter().zip(k).enumerate().find_map(|(i, (g, k))| lost(g, k, &format!("{at}[{}]", i + 1))),
        (Value::String(g), Value::String(k)) if g == k => None,
        (Value::Number(_), Value::Number(_)) => None,
        (g, k) if g == k || nothing(g) => None,
        _ => Some(at.to_owned()),
    }
}

/// Names the part a refusal is about.
struct Part<'a> {
    name: &'a str,
    locale: Locale,
}

impl Part<'_> {
    fn no(&self, why: impl Into<Text>) -> Failure {
        bad(Text::with(Key::TemplatePart, [("part", self.name.to_owned()), ("why", why.into().render(self.locale))]))
    }

    fn api<T>(&self, r: Result<T, Failure>) -> Result<T, Failure> {
        r.map_err(|f| self.no(f.2))
    }

    fn checked<T>(&self, r: Result<T, Error>) -> Result<T, Failure> {
        r.map_err(|e| match e {
            Error::Refused(why) => self.no(why),
            Error::Other(e) => e.into(),
        })
    }

    fn missing(&self, what: &str) -> Failure {
        self.no(Text::with(Key::TemplateMissing, [("name", what.to_owned())]))
    }

    fn value(&self, what: &str) -> Failure {
        self.no(Text::with(Key::TemplateValue, [("value", what.chars().take(80).collect::<String>())]))
    }
}

/// The keys of one kind of part, each a plain word used once.
fn keys<'a>(list: impl Iterator<Item = &'a str>) -> Result<HashSet<&'a str>, Failure> {
    let mut out = HashSet::new();
    for key in list {
        let plain = (1..=40).contains(&key.len()) && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !plain || !out.insert(key) {
            return Err(bad(Text::with(Key::TemplateKey, [("key", key.chars().take(60).collect::<String>())])));
        }
    }
    Ok(out)
}

/// Checks a whole team, before its questions are answered and again after.
pub fn check(t: &TeamTemplate, locale: Locale) -> Result<(), Failure> {
    name(&t.name, Key::TemplateNameLength, 80)?;
    let team = Part { name: &t.name, locale };
    if t.description.chars().count() > 500 {
        return Err(team.no(Key::DescriptionLength));
    }
    if !t.group.is_empty() {
        team.api(name(&t.group, Key::GroupNameLength, 60))?;
    }
    if t.agents.is_empty() || t.agents.len() > AGENTS_MAX || t.tasks.len() > TASKS_MAX || t.routines.len() > ROUTINES_MAX || t.params.len() > PARAMS_MAX {
        let max = [("bots", AGENTS_MAX), ("tasks", TASKS_MAX), ("routines", ROUTINES_MAX), ("params", PARAMS_MAX)];
        return Err(bad(Text::with(Key::TemplateSize, max.map(|(k, n)| (k, n.to_string())))));
    }
    keys(t.params.iter().map(|p| p.key.as_str()))?;
    for p in &t.params {
        if p.label.trim().is_empty() || p.label.chars().count() > 200 || p.default.chars().count() > ANSWER_MAX {
            return Err(Part { name: &p.key, locale }.no(Text::with(Key::TemplateAnswerLength, [("max", ANSWER_MAX.to_string())])));
        }
    }
    let agents = keys(t.agents.iter().map(|a| a.key.as_str()))?;
    for a in &t.agents {
        check_agent(a, &agents, &Part { name: &a.name, locale })?;
    }
    check_tasks(t, &agents, locale)?;
    keys(t.routines.iter().map(|r| r.key.as_str()))?;
    check_routines(t, |a| a.engine.clone().unwrap_or_else(|| "claude".into()), locale)?;
    for r in &t.routines {
        let part = Part { name: &r.name, locale };
        if t.routines.iter().filter(|o| o.agent == r.agent).count() as i64 > crate::routines::PER_BOT_MAX {
            return Err(part.no(Text::with(Key::RoutinesPerBot, [("max", crate::routines::PER_BOT_MAX.to_string())])));
        }
    }
    for id in &t.connections {
        if crate::connection_catalog::entry(id).is_none() {
            return Err(team.no(Text::with(Key::TemplateNoService, [("service", id.chars().take(60).collect::<String>())])));
        }
    }
    let whole = serde_json::to_value(t).map_err(anyhow::Error::from)?;
    if let Some(at) = secret_in(&whole, "") {
        return Err(bad(Text::with(Key::TemplateSecret, [("field", at)])));
    }
    Ok(())
}

fn check_agent(a: &TemplateAgent, agents: &HashSet<&str>, part: &Part<'_>) -> Result<(), Failure> {
    let some = |s: &str| Some(s.to_owned());
    part.api(name(&a.name, Key::BotNameLength, 80))?;
    part.api(check_bot_fields(&a.avatar, &a.color, &some(&a.description), &some(&a.instructions), &a.model))?;
    // A kept picture is a file on the server it was drawn on.
    if let Some(avatar) = a.avatar.as_deref().filter(|v| v.starts_with(crate::bot_pictures::PREFIX)) {
        return Err(part.value(avatar));
    }
    if let Some(engine) = a.engine.as_deref() {
        if !matches!(engine, "claude" | "codezal" | "codex") && engine::agents::spec(engine).is_none() {
            return Err(part.no(Text::with(Key::UnknownEngine, [("engine", engine.chars().take(60).collect::<String>())])));
        }
        part.api(crate::api::check_codezal_model(engine, &a.model))?;
    }
    if a.skills.len() + a.new_skills.len() > SKILLS_MAX {
        return Err(part.no(Text::with(Key::TemplateSkillsMax, [("max", SKILLS_MAX.to_string())])));
    }
    let mut had = HashSet::new();
    for skill in &a.skills {
        if crate::catalog::skill(skill, Locale::En).is_none() {
            return Err(part.no(Text::with(Key::TemplateNoSkill, [("skill", skill.chars().take(80).collect::<String>())])));
        }
        if !had.insert(skill.as_str()) {
            return Err(part.value(skill));
        }
    }
    for skill in &a.new_skills {
        crate::skills::check(&skill.name, &skill.description, &skill.body).map_err(|why| part.no(why))?;
        if !had.insert(skill.name.as_str()) {
            return Err(part.value(&skill.name));
        }
    }
    let g = &a.gates;
    if let Some(approval) = g.approval.as_deref().filter(|v| !matches!(*v, "ask" | "auto" | "plan")) {
        return Err(part.no(Text::with(Key::TemplateApproval, [("value", approval.chars().take(40).collect::<String>())])));
    }
    if let Some(reviewer) = g.reviewer.as_deref().filter(|v| !crate::reviewer::known(v)) {
        return Err(part.value(reviewer));
    }
    for rules in [&g.ask, &g.block, &g.second_yes] {
        crate::approvals::clean_rules(rules, false).map_err(|why| part.no(why))?;
    }
    let h = &a.handover;
    let other = |key: &str| key != a.key && agents.contains(key);
    for to in &h.to {
        match (&to.agent, &to.label) {
            (Some(key), None) if other(key) => {}
            (None, Some(label)) if !label.trim().is_empty() => {}
            (Some(key), _) => return Err(part.missing(key)),
            _ => return Err(part.value(to.label.as_deref().unwrap_or_default())),
        }
        if to.ways.contains(&DelegateWay::Unknown) {
            return Err(part.value("ways"));
        }
    }
    if let Some(key) = h.escalate_to.as_deref().filter(|k| !other(k)) {
        return Err(part.missing(key));
    }
    if h.escalate_on.contains(&EscalateOn::Unknown) {
        return Err(part.value("escalateOn"));
    }
    part.api(crate::delegation::check_labels(&h.labels).map(drop))
}

fn check_tasks(t: &TeamTemplate, agents: &HashSet<&str>, locale: Locale) -> Result<(), Failure> {
    let tasks = keys(t.tasks.iter().map(|t| t.key.as_str()))?;
    for task in &t.tasks {
        let part = Part { name: &task.title, locale };
        part.checked(crate::tasks::checked_title(&task.title))?;
        part.checked(crate::tasks::checked_text(&task.description))?;
        if let Some(agent) = task.agent.as_deref().filter(|a| !agents.contains(a)) {
            return Err(part.missing(agent));
        }
        if let Some(other) = task.parent.iter().chain(&task.needs).find(|k| !tasks.contains(k.as_str())) {
            return Err(part.missing(other));
        }
    }
    let circle = |next: HashMap<&str, Vec<&str>>| -> Result<(), Failure> {
        match in_a_circle(&next) {
            None => Ok(()),
            Some(key) => {
                let title = t.tasks.iter().find(|t| t.key == key).map(|t| t.title.clone()).unwrap_or_default();
                Err(bad(Text::with(Key::TemplateCircle, [("task", title)])))
            }
        }
    };
    circle(t.tasks.iter().map(|t| (t.key.as_str(), t.parent.iter().map(String::as_str).collect())).collect())?;
    circle(t.tasks.iter().map(|t| (t.key.as_str(), t.needs.iter().map(String::as_str).collect())).collect())
}

/// A key that leads back to itself, if one does.
fn in_a_circle<'a>(next: &HashMap<&'a str, Vec<&'a str>>) -> Option<&'a str> {
    let mut all: Vec<&str> = next.keys().copied().collect();
    all.sort_unstable();
    all.into_iter().find(|start| {
        let (mut seen, mut todo) = (HashSet::new(), next.get(start).cloned().unwrap_or_default());
        while let Some(key) = todo.pop() {
            if key == *start {
                return true;
            }
            if seen.insert(key) {
                todo.extend(next.get(key).into_iter().flatten());
            }
        }
        false
    })
}

/// Checks the routines for bots on the engines `engine_of` gives: what a step may ask depends on it, and a bot that
/// names none runs on this server's.
pub fn check_routines(t: &TeamTemplate, engine_of: impl Fn(&TemplateAgent) -> String, locale: Locale) -> Result<(), Failure> {
    let agents: HashSet<&str> = t.agents.iter().map(|a| a.key.as_str()).collect();
    for r in &t.routines {
        let part = Part { name: &r.name, locale };
        let agent = t.agents.iter().find(|a| a.key == r.agent).ok_or_else(|| part.missing(&r.agent))?;
        check_routine(r, agent, engine_of(agent), &agents, &part)?;
    }
    Ok(())
}

fn check_routine(r: &TemplateRoutine, agent: &TemplateAgent, engine: String, agents: &HashSet<&str>, part: &Part<'_>) -> Result<(), Failure> {
    part.checked(crate::routine_rules::checked_name(&r.name))?;
    part.checked(crate::routine_rules::checked_prompt(&r.prompt))?;
    // Its one time would have passed by the time the team is made.
    if matches!(r.schedule, Schedule::Once { .. }) {
        return Err(part.no(Key::TemplateOnce));
    }
    crate::schedule::check(&r.schedule).map_err(|why| part.no(why))?;
    let others: HashSet<String> = agents.iter().filter(|k| **k != agent.key).map(|k| (*k).to_owned()).collect();
    let steps = part.checked(crate::routine_rules::shaped_steps(&agent.key, &engine, &r.steps, &others))?;
    let settings = part.checked(crate::routine_rules::checked_settings(&settings_of(&r.settings)))?;
    part.checked(crate::routine_rules::checked_timed(&r.schedule, &settings))?;
    let bot = protocol::Bot { engine: Some(engine), ..Default::default() };
    part.checked(crate::routine_rules::checked_look(&bot, &settings, &steps))
}

/// A routine's settings from those a team file may give.
pub fn settings_of(s: &TemplateRoutineSettings) -> RoutineSettings {
    let s = s.clone();
    RoutineSettings {
        inputs: s.inputs,
        missed: s.missed,
        carry_report: s.carry_report,
        report_only: s.report_only,
        skip_at_limit: s.skip_at_limit,
        model: s.model,
        watch_url: s.watch_url,
        check_url: s.check_url,
        check_holds: s.check_holds,
        check_file: s.check_file,
        hook_filter: s.hook_filter,
        otherwise: s.otherwise,
        gate: s.gate,
        ..Default::default()
    }
}

/// Whether `s` holds what looks like a key, or an address with a password in it.
pub(crate) fn holds_secret(s: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let keyed = s.split(|c| !word(c)).any(crate::redact::looks_like_key);
    let signed_in = s.split("://").skip(1).any(|rest| {
        let host = rest.split(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | ')' | '>')).next().unwrap_or_default();
        host.split_once('@').is_some_and(|(who, _)| who.split_once(':').is_some_and(|(_, password)| !password.is_empty()))
    });
    keyed || signed_in
}

/// Where a text of `v` holds what looks like a key, or an address with a password in it.
fn secret_in(v: &Value, at: &str) -> Option<String> {
    match v {
        Value::String(s) => holds_secret(s).then(|| at.to_owned()),
        Value::Array(list) => list.iter().enumerate().find_map(|(i, v)| secret_in(v, &format!("{at}[{}]", i + 1))),
        Value::Object(o) => o.iter().find_map(|(k, v)| secret_in(v, &if at.is_empty() { k.clone() } else { format!("{at}.{k}") })),
        _ => None,
    }
}

/// The team with its questions answered, checked again as what the answers make of it is what is made.
pub fn fill(t: &TeamTemplate, answers: &HashMap<String, String>, locale: Locale) -> Result<TeamTemplate, Failure> {
    let mut values: Vec<(&str, String)> = vec![];
    for p in &t.params {
        let given = answers.get(&p.key).map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|v| !v.is_empty());
        let value = given.unwrap_or_else(|| p.default.clone());
        if value.is_empty() {
            return Err(bad(Text::with(Key::TemplateAnswer, [("label", p.label.clone())])));
        }
        if value.chars().count() > ANSWER_MAX {
            return Err(Part { name: &p.label, locale }.no(Text::with(Key::TemplateAnswerLength, [("max", ANSWER_MAX.to_string())])));
        }
        values.push((&p.key, value));
    }
    let mut whole = serde_json::to_value(TeamTemplate { params: vec![], ..t.clone() }).map_err(anyhow::Error::from)?;
    put_in(&mut whole, &values);
    let filled: TeamTemplate = serde_json::from_value(whole).map_err(anyhow::Error::from)?;
    check(&filled, locale)?;
    Ok(filled)
}

fn put_in(v: &mut Value, values: &[(&str, String)]) {
    match v {
        Value::String(s) => *s = answered(s, values),
        Value::Array(list) => list.iter_mut().for_each(|v| put_in(v, values)),
        // Words put into a shell command would be read as part of it; a command takes them as an input of its routine.
        Value::Object(o) => o.iter_mut().filter(|(k, _)| *k != "command").for_each(|(_, v)| put_in(v, values)),
        _ => {}
    }
}

/// `text` with every `<<key>>` that is asked replaced, in one pass, so an answer is never read for another.
fn answered(text: &str, values: &[(&str, String)]) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once("<<") {
        out.push_str(before);
        match after.split_once(">>").and_then(|(key, on)| Some((values.iter().find(|(k, _)| *k == key)?, on))) {
            Some(((_, value), on)) => {
                out.push_str(value);
                rest = on;
            }
            None => {
                out.push_str("<<");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn team() -> Value {
        json!({
            "version": 1,
            "name": "Site",
            "agents": [
                { "key": "lead", "name": "Lead", "handover": { "to": [{ "agent": "dev" }] } },
                { "key": "dev", "name": "Dev", "skills": ["change-review"], "gates": { "approval": "ask", "secondYes": ["Bash(git push *)"] } }
            ],
            "tasks": [
                { "key": "plan", "title": "Plan <<project>>", "agent": "lead" },
                { "key": "build", "title": "Build", "agent": "dev", "needs": ["plan"] }
            ],
            "routines": [{ "key": "look", "agent": "lead", "name": "Look", "prompt": "Say {{what}} of <<project>>", "schedule": { "type": "daily", "time": "09:00" },
                           "settings": { "inputs": [{ "name": "what", "value": "the state" }] } }],
            "connections": ["github"],
            "params": [{ "key": "project", "label": "Project" }]
        })
    }

    fn refusal(change: impl FnOnce(&mut Value)) -> String {
        let mut t = team();
        change(&mut t);
        read(t, Locale::En).expect_err("it should be refused").2.render(Locale::En)
    }

    #[test]
    fn a_whole_team_is_read() {
        read(team(), Locale::En).unwrap_or_else(|f| panic!("{}", f.2.render(Locale::En)));
    }

    #[test]
    fn what_a_file_may_not_hold_is_refused_by_name() {
        for (what, value) in [
            ("account", json!("acc-1")),
            ("allowRules", json!(["Bash"])),
            ("projectDir", json!("/etc")),
            ("serverAdmin", json!(["repair"])),
            ("owner", json!("someone")),
        ] {
            let said = refusal(|t| t["agents"][0][what] = value);
            assert!(said.contains(&format!("agents[1].{what}")), "{said}");
        }
        assert!(refusal(|t| t["agents"][1]["gates"]["allow"] = json!(["Bash"])).contains("gates.allow"));
        assert!(refusal(|t| t["routines"][0]["settings"]["hookSecret"] = json!("x")).contains("settings.hookSecret"));
        assert!(refusal(|t| t["routines"][0]["enabled"] = json!(true)).contains("routines[1].enabled"));
        assert!(refusal(|t| t["agents"][0]["handover"]["to"][0]["ways"] = json!(["shout"])).contains("ways"));
        assert!(refusal(|t| t["agents"][1]["gates"]["approval"] = json!("full")).contains("full"));
        assert!(refusal(|t| t["version"] = json!(2)).contains('2'));
    }

    #[test]
    fn a_key_or_a_signed_in_address_is_refused_without_being_repeated() {
        let key = format!("sk-{}", "a1b2c3d4e5f6g7h8");
        let said = refusal(|t| t["agents"][0]["instructions"] = json!(format!("Use token={key}.")));
        assert!(said.contains("agents[1].instructions") && !said.contains(&key), "{said}");
        assert!(refusal(|t| t["agents"][0]["instructions"] = json!("Open https://me:hunter2@example.com/x")).contains("instructions"));
        let mut fine = team();
        fine["agents"][0]["instructions"] = json!("Write to team@example.com, or see https://example.com/@team and ask-first.");
        assert!(read(fine, Locale::En).is_ok());
    }

    #[test]
    fn a_name_that_leads_nowhere_and_a_circle_are_refused() {
        assert!(refusal(|t| t["agents"][1]["skills"] = json!(["no-such-skill"])).contains("no-such-skill"));
        assert!(refusal(|t| t["connections"] = json!(["no-such-app"])).contains("no-such-app"));
        assert!(refusal(|t| t["tasks"][0]["agent"] = json!("nobody")).contains("nobody"));
        assert!(refusal(|t| t["tasks"][0]["needs"] = json!(["later"])).contains("later"));
        assert!(refusal(|t| t["tasks"][0]["needs"] = json!(["build"])).contains("Build"));
        assert!(refusal(|t| t["tasks"][0]["parent"] = json!("plan")).contains("Plan"));
        assert!(refusal(|t| t["agents"][1]["key"] = json!("lead")).contains("lead"));
        assert!(refusal(|t| t["agents"][0]["handover"]["escalateTo"] = json!("lead")).contains("lead"));
        assert!(refusal(|t| t["routines"][0]["schedule"] = json!({ "type": "once", "at": "2027-01-31T09:00" })).contains("Look"));
    }

    #[test]
    fn answers_go_in_once_and_leave_a_routines_own_inputs() {
        let t = read(team(), Locale::En).ok().unwrap();
        let said = |v: &str| HashMap::from([("project".to_owned(), v.to_owned())]);
        let filled = fill(&t, &said(" Blue\n<<project>> "), Locale::En).ok().unwrap();
        assert_eq!(filled.tasks[0].title, "Plan Blue <<project>>");
        assert_eq!(filled.routines[0].prompt, "Say {{what}} of Blue <<project>>");
        assert!(fill(&t, &said("  "), Locale::En).is_err());
        assert_eq!(answered("a << b <<project>> <<other>>", &[("project", "X".into())]), "a << b X <<other>>");
    }
}
