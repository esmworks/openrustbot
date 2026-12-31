//! Brings a bot in line with the same bot on another server, from the description that server wrote and the person's
//! app carried here. The description is read as a stranger's team file is, and every part is changed as the person
//! would change it on the bot's page, with the same checks and records, so this can do nothing they could not.
//!
//! What holds a bot back only grows: rules are added and none is taken away, and what it asks before it does changes
//! only to something stricter, as a server may have its reasons for holding a bot tighter than another does. What is
//! only here stays: skills and routines of this bot alone, its accounts, connections, folders and rights are not
//! looked at. Asked without `seen` it says what would change, and done with it only if that is still so.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use i18n::{Key, Locale, Text};
use protocol::{
    Bot, BotChange, BotChanges, BotPart, Delegation, EditRoutine, ErrorCode, NewRoutine, Person, Routine, RoutineSettings, RoutineStep, TeamTemplate, TemplateAgent, TemplateRoutine, TemplateRoutineSettings, UpdateBot,
};
use serde_json::Value;

use crate::access::Caller;
use crate::api::{Body, Failure, bad, body, change_bot, locale_of, own_bot, who_is};
use crate::{App, template_check, template_export, templates};

/// One at a time, so two answers to the same question do not make a routine twice.
static MATCHING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// What is to be done, and the same said to the person.
#[derive(Default)]
struct Plan {
    changes: Vec<BotChange>,
    notes: Vec<String>,
    bot: UpdateBot,
    /// Name, description and body.
    skills: Vec<(String, String, String)>,
    second_yes: Option<Vec<String>>,
    labels: Option<Delegation>,
    routines: Vec<(Option<Routine>, TemplateRoutine)>,
    /// What the words leave out of the routines, so that a change of it is noticed too.
    exact: Vec<String>,
}

impl Plan {
    fn change(&mut self, part: BotPart, name: Option<&str>, before: Option<String>, after: Option<String>) {
        let some = |s: Option<String>| s.filter(|s| !s.is_empty());
        self.changes.push(BotChange { part, name: name.map(Into::into), before: some(before), after: some(after), ..Default::default() });
    }

    /// A text of the bot's page: what is there now, what comes, and the change when they differ.
    fn text(&mut self, part: BotPart, now: Option<&String>, comes: &str) -> Option<String> {
        let now = now.map_or("", String::as_str);
        (now.trim() != comes.trim()).then(|| {
            self.change(part, None, Some(now.to_owned()), Some(comes.to_owned()));
            comes.to_owned()
        })
    }
}

/// Whether `comes` holds a bot back more than `now`. A plan approved first and asking step by step hold it in ways that
/// cannot be told apart by strength, so neither takes the other's place.
fn stricter(now: Option<&str>, comes: Option<&str>) -> bool {
    matches!((now, comes), (None | Some("full"), Some("auto" | "ask" | "plan")) | (Some("auto"), Some("ask")))
}

/// The rules there with those that come and are missing; none when nothing is missing.
fn joined(now: &[String], comes: &[String]) -> Option<Vec<String>> {
    let new: Vec<String> = comes.iter().filter(|r| !now.contains(r)).cloned().collect();
    (!new.is_empty()).then(|| [now.to_vec(), new].concat())
}

/// What a routine does, in words a person can compare; when it starts goes beside them.
fn words(r: &TemplateRoutine) -> String {
    let steps = r.steps.iter().map(|s| {
        let says = [&s.prompt, &s.url, &s.fields, &s.question, &s.command, &s.text].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        if says.is_empty() { serde_json::to_value(s.kind).ok().and_then(|k| k.as_str().map(str::to_owned)).unwrap_or_default() } else { says }
    });
    std::iter::once(r.prompt.clone()).chain(steps.map(|s| format!("• {s}"))).collect::<Vec<_>>().join("\n")
}

/// The routine's settings with what the description says; what it has no place for, such as a mailbox, stays.
fn settings_with(now: &RoutineSettings, comes: &TemplateRoutineSettings) -> RoutineSettings {
    let c = template_check::settings_of(comes);
    RoutineSettings {
        inputs: c.inputs,
        missed: c.missed,
        carry_report: c.carry_report,
        report_only: c.report_only,
        skip_at_limit: c.skip_at_limit,
        model: c.model,
        watch_url: c.watch_url,
        check_url: c.check_url,
        check_holds: c.check_holds,
        check_file: c.check_file,
        hook_filter: c.hook_filter,
        otherwise: c.otherwise,
        gate: c.gate,
        ..now.clone()
    }
}

/// The steps for a routine of this bot. One that asks "another bot" can only mean the bot itself here, as a team of one
/// has no other.
fn steps_of(r: &TemplateRoutine) -> Vec<RoutineStep> {
    r.steps.iter().cloned().map(|s| RoutineStep { bot: None, ..s }).collect()
}

async fn plan(app: &App, me: &Person, bot: &Bot, mut team: TeamTemplate, locale: Locale) -> Result<Plan, Failure> {
    let missing = |a: &TemplateAgent| a.engine.is_none();
    let mut p = Plan { notes: templates::fit(app, me, &mut team, locale).await?, ..Default::default() };
    let [agent] = team.agents.as_slice() else { return Err(bad(Key::BotMatchOne)) };
    let note = |key: Key, of: (&'static str, String)| Text::with(key, [of]).render(locale);

    if agent.name.trim() != bot.name.trim() {
        p.bot.name = p.text(BotPart::Name, Some(&bot.name), &agent.name);
    }
    p.bot.description = p.text(BotPart::Description, bot.description.as_ref(), &agent.description);
    if bot.instructions_doc.is_some() {
        if bot.instructions.as_deref().unwrap_or_default().trim() != agent.instructions.trim() {
            p.notes.push(Text::from(Key::BotMatchDoc).render(locale));
        }
    } else {
        p.bot.instructions = p.text(BotPart::Instructions, bot.instructions.as_ref(), &agent.instructions);
    }
    // A picture is a file of the server it is on, so a bot without a drawn face to give leaves this one's.
    p.bot.avatar = agent.avatar.clone().filter(|a| bot.avatar.as_ref() != Some(a));
    p.bot.color = agent.color.clone().filter(|c| bot.color.as_ref() != Some(c));
    if p.bot.avatar.is_some() || p.bot.color.is_some() {
        p.change(BotPart::Face, None, None, None);
    }
    let model = agent.model.clone().unwrap_or_default();
    if !missing(agent) && (agent.engine != bot.engine || model != bot.model.clone().unwrap_or_default()) {
        let said = |engine: &Option<String>, model: &str| [engine.as_deref().unwrap_or_default(), model].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
        p.change(BotPart::Engine, None, Some(said(&bot.engine, bot.model.as_deref().unwrap_or_default())), Some(said(&agent.engine, &model)));
        p.bot.engine = agent.engine.clone().filter(|e| bot.engine.as_ref() != Some(e));
        p.bot.model = Some(model);
    }
    if agent.browser && bot.browser != Some(true) {
        p.change(BotPart::Browser, None, None, None);
        p.bot.browser = Some(true);
    }

    let g = &agent.gates;
    let now = bot.approval.as_deref();
    if stricter(now, g.approval.as_deref()) {
        p.change(BotPart::Approval, None, now.map(Into::into), g.approval.clone());
        p.bot.approval = g.approval.clone();
    } else if now.unwrap_or("full") != g.approval.as_deref().unwrap_or("full") {
        p.notes.push(Text::from(Key::BotMatchStricter).render(locale));
    }
    if let Some(reviewer) = g.reviewer.clone().filter(|_| bot.reviewer.as_deref().unwrap_or_default().is_empty()) {
        p.change(BotPart::Reviewer, None, None, Some(reviewer.clone()));
        p.bot.reviewer = Some(reviewer);
    }
    let clean = |list: &[String]| crate::approvals::clean_rules(list, false).map_err(bad);
    let second = crate::second_yes::rules(app, &bot.id).await?;
    p.bot.ask_rules = joined(&bot.ask_rules, &clean(&g.ask)?);
    p.bot.block_rules = joined(&bot.block_rules, &clean(&g.block)?);
    p.second_yes = joined(&second, &clean(&g.second_yes)?);
    for (was, will) in [(&bot.ask_rules, p.bot.ask_rules.clone()), (&bot.block_rules, p.bot.block_rules.clone()), (&second, p.second_yes.clone())] {
        if let Some(will) = will {
            p.change(BotPart::Rules, None, Some(was.join("\n")), Some(will.join("\n")));
        }
    }

    let rule = crate::delegation::of(app, &bot.id).await?;
    let labels = crate::delegation::check_labels(&agent.handover.labels)?;
    if labels != rule.labels {
        p.change(BotPart::Labels, None, Some(rule.labels.join(", ")), Some(labels.join(", ")));
        p.labels = Some(Delegation { labels, ..rule });
    }

    skills(app, me, bot, agent, &mut p, note).await?;

    let have: Vec<Routine> = crate::routines::list(app, &me.id).await?.into_iter().filter(|r| r.bot == bot.id).collect();
    let keys = HashMap::from([(bot.id.clone(), agent.key.clone())]);
    let mut seen = HashSet::new();
    for r in &team.routines {
        let same: Vec<&Routine> = have.iter().filter(|h| h.name == r.name).collect();
        // Nothing but its name says which routine there is which here.
        if !seen.insert(&r.name) || same.len() > 1 {
            p.notes.push(note(Key::BotMatchTwice, ("routine", r.name.clone())));
            continue;
        }
        let comes = TemplateRoutine { steps: steps_of(r), ..r.clone() };
        match same.first() {
            None => p.routine(None, None, comes, locale),
            Some(h) => {
                let now = template_export::routine_of(h, &keys, r.key.clone()).ok().map(|(now, _)| TemplateRoutine { steps: steps_of(&now), ..now });
                if now.as_ref() != Some(&comes) {
                    p.routine(Some(h), now, comes, locale);
                }
            }
        }
    }
    Ok(p)
}

async fn skills(app: &App, me: &Person, bot: &Bot, agent: &TemplateAgent, p: &mut Plan, note: impl Fn(Key, (&'static str, String)) -> String) -> Result<(), Failure> {
    let locale = app.locale_of(&me.id);
    let read = |name: &str| {
        let (data, id, name) = (app.config.data_dir.clone(), bot.id.clone(), name.to_owned());
        tokio::task::spawn_blocking(move || crate::skills::get(&data, &id, &name))
    };
    for name in &agent.skills {
        let Some(comes) = crate::catalog::skill(name, locale) else { continue };
        let now = read(name).await.map_err(anyhow::Error::from)??;
        // The catalog's skill in any language is the same skill.
        let same = now.as_ref().is_some_and(|n| [Locale::Tr, Locale::En].into_iter().filter_map(|l| crate::catalog::skill(name, l)).any(|c| c.body.trim() == n.body.trim()));
        if !same {
            p.skill(app, bot, now, (comes.name, comes.description, comes.body), &note).await?;
        }
    }
    for s in &agent.new_skills {
        let now = read(&s.name).await.map_err(anyhow::Error::from)??;
        if now.as_ref().is_none_or(|n| n.body.trim() != s.body.trim() || n.description.trim() != crate::skills::clean_description(&s.description).trim()) {
            p.skill(app, bot, now, (s.name.clone(), s.description.clone(), s.body.clone()), &note).await?;
        }
    }
    Ok(())
}

impl Plan {
    async fn skill(&mut self, app: &App, bot: &Bot, now: Option<protocol::SkillText>, (name, description, body): (String, String, String), note: impl Fn(Key, (&'static str, String)) -> String) -> Result<(), Failure> {
        if crate::skill_layers::locked(app, &bot.id, &name).await? {
            self.notes.push(note(Key::BotMatchLocked, ("skill", name)));
            return Ok(());
        }
        let whole = |description: &str, body: &str| format!("{}\n\n{}", description.trim(), body.trim());
        self.change(BotPart::Skill, Some(&name), now.map(|n| whole(&n.description, &n.body)), Some(whole(&description, &body)));
        self.skills.push((name, description, body));
        Ok(())
    }

    /// `now` is the routine there as a description has it; none for one that no description can hold.
    fn routine(&mut self, have: Option<&Routine>, now: Option<TemplateRoutine>, comes: TemplateRoutine, locale: Locale) {
        let mut after = words(&comes);
        if have.is_some() && now.as_ref().is_none_or(|n| n.settings != comes.settings) {
            after = format!("{after}\n\n{}", Text::from(Key::BotMatchSettings).render(locale));
        }
        self.changes.push(BotChange {
            part: BotPart::Routine,
            name: Some(comes.name.clone()),
            before: now.as_ref().map(words).or_else(|| have.map(|h| h.prompt.clone())),
            after: Some(after),
            schedule_before: have.map(|h| h.schedule.clone()),
            schedule_after: Some(comes.schedule.clone()),
        });
        self.exact.push(serde_json::to_string(&(&now, &comes)).unwrap_or_default());
        self.routines.push((have.cloned(), comes));
    }

    /// The same words as long as the same would be done.
    fn seen(&self) -> anyhow::Result<String> {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(serde_json::to_vec(&(&self.changes, &self.exact))?);
        Ok(digest.iter().take(16).map(|b| format!("{b:02x}")).collect())
    }

    /// The bot's page first, as it is what this server may still refuse; asked again after a failure, what was done
    /// is no longer a change.
    async fn make(self, app: &App, me: &Person, caller: &Caller, bot: &Bot, timezone: Option<String>) -> Result<(), Failure> {
        if self.bot != UpdateBot::default() {
            change_bot(app, me, caller, &bot.id, self.bot).await?;
        }
        if let Some(rules) = self.second_yes {
            crate::second_yes::set_rules(app, &bot.id, &me.id, &rules).await?;
        }
        if let Some(rule) = self.labels {
            crate::delegation::save(app, me, bot, rule).await?;
        }
        for (name, description, body) in self.skills {
            let description = crate::skills::check(&name, &description, &body).map_err(bad)?;
            crate::skill_history::put(app, &bot.id, &name, &description, &body, crate::skill_history::By::Person(&me.id)).await?;
        }
        let timezone = timezone.filter(|t| crate::schedule::time_zone(t).is_ok()).unwrap_or_else(|| "UTC".into());
        for (have, r) in self.routines {
            let before = have.clone();
            let routine = match have {
                Some(have) => {
                    let settings = settings_with(&have.settings, &r.settings);
                    let change = EditRoutine { prompt: Some(r.prompt), schedule: Some(r.schedule), steps: Some(r.steps), settings: Some(settings), ..Default::default() };
                    crate::routines::edit(app, &me.id, have, &change).await?
                }
                None => {
                    let new = NewRoutine {
                        name: r.name,
                        prompt: r.prompt,
                        schedule: r.schedule,
                        timezone: timezone.clone(),
                        enabled: Some(false),
                        steps: Some(r.steps),
                        settings: Some(template_check::settings_of(&r.settings)),
                        layout: None,
                        notes: None,
                    };
                    crate::routines::create(app, &me.id, bot, &new).await?
                }
            };
            crate::access_log::routine(app, Some(&who_is(me)), &routine, before.as_ref(), false).await;
        }
        Ok(())
    }
}

/// `POST /api/bots/{bot}/match`, with a [`protocol::MatchBot`].
pub async fn route(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    headers: HeaderMap,
    Path(bot): Path<String>,
    b: Body<Value>,
) -> Result<Json<BotChanges>, Failure> {
    let given = body(b)?;
    let locale = locale_of(&headers);
    let word = |field: &str| given.get(field).and_then(Value::as_str).map(str::to_owned);
    let bot = own_bot(&app, &me, &bot).await?;
    crate::bot_links::check(&app, &bot, word("link").as_deref().unwrap_or_default()).await?;
    // Read from what was sent and not through its type, which would pass over a field this server does not know.
    let team = template_check::read(given.get("template").cloned().unwrap_or_default(), locale)?;
    let name = team.name.clone();
    let _one = MATCHING.lock().await;
    let plan = Box::pin(plan(&app, &me, &bot, team, locale)).await?;
    let mut out = BotChanges { changes: plan.changes.clone(), notes: plan.notes.clone(), seen: plan.seen()?, done: false };
    if let Some(seen) = word("seen") {
        if seen != out.seen {
            return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Text::with(Key::BotMatchChanged, [("bot", bot.name.clone())])));
        }
        let who = crate::bot_versions::By::team(&me.id, &name);
        Box::pin(crate::bot_versions::by(who, plan.make(&app, &me, &caller, &bot, word("timezone")))).await?;
        out.done = true;
    }
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_bot_asks_only_grows() {
        assert!(stricter(None, Some("auto")) && stricter(Some("full"), Some("ask")) && stricter(Some("auto"), Some("ask")));
        assert!(!stricter(Some("ask"), Some("auto")) && !stricter(Some("ask"), None) && !stricter(Some("plan"), Some("ask")) && !stricter(Some("auto"), Some("plan")));
        let rule = |r: &str| r.to_owned();
        assert_eq!(joined(&[rule("a"), rule("b")], &[rule("b")]), None);
        assert_eq!(joined(&[rule("a")], &[rule("b"), rule("a")]), Some(vec![rule("a"), rule("b")]));
    }
}
