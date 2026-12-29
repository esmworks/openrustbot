//! A team file written from bots there already, to make the same team again or on another server. What belongs to this
//! server or its person is left out and said: accounts, sign-ins, folders, what a routine listens to, the rules that let
//! a step through unasked, and rights over the server. Chats and what a bot remembers are not looked at.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use i18n::{Key, Locale, Text};
use protocol::{
    Bot, ExportTemplate, ExportedTemplate, Person, Routine, RoutineSettings, Schedule, TEMPLATE_VERSION, TaskStatus, TeamTemplate, TemplateAgent, TemplateDelegate, TemplateGates, TemplateHandover,
    TemplateRoutine, TemplateRoutineSettings, TemplateSkill, TemplateTask,
};

use crate::api::{Body, Failure, bad, body, locale_of, own_bot};
use crate::{App, template_check};

/// A key made of a name's letters, unlike those in `used`.
fn key_of(name: &str, or: &str, used: &mut HashSet<String>) -> String {
    let base: String = crate::skills::folder_name(name).unwrap_or_else(|| or.into()).chars().take(32).collect();
    let base = base.trim_end_matches('-').to_owned();
    let mut key = base.clone();
    let mut n = 2;
    while !used.insert(key.clone()) {
        key = format!("{base}-{n}");
        n += 1;
    }
    key
}

/// One bot as a team's file says it, without whom it gives work to, and what of it was left out.
pub(crate) async fn agent_of(app: &App, bot: &Bot, key: String, locale: Locale) -> anyhow::Result<(TemplateAgent, Vec<String>)> {
    let mut left = vec![];
    let mut leave = |what: Key| left.push(Text::with(what, [("bot", bot.name.clone())]).render(locale));
    let avatar = bot.avatar.clone().filter(|a| !a.is_empty());
    let picture = avatar.as_deref().is_some_and(|a| a.starts_with(crate::bot_pictures::PREFIX));
    if picture {
        leave(Key::TemplateLeftPicture);
    }
    if bot.project_dir.is_some() || !bot.locked_dirs.is_empty() {
        leave(Key::TemplateLeftFolder);
    }
    if !bot.allow_rules.is_empty() {
        leave(Key::TemplateLeftAllow);
    }
    let (data, id) = (app.config.data_dir.clone(), bot.id.clone());
    let have = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<protocol::SkillText>> {
        crate::skills::list(&data, &id)?.into_iter().filter(|s| !s.unreadable).filter_map(|s| crate::skills::get(&data, &id, &s.name).transpose()).collect()
    })
    .await??;
    let (mut skills, mut new_skills) = (vec![], vec![]);
    for s in have {
        // One as the catalog has it is named, so the bot made elsewhere gets it in that person's language.
        let known = [Locale::Tr, Locale::En].into_iter().filter_map(|l| crate::catalog::skill(&s.name, l)).any(|c| c.body.trim() == s.body.trim());
        if known {
            skills.push(s.name);
        } else if crate::skills::check(&s.name, &s.description, &s.body).is_ok() {
            new_skills.push(TemplateSkill { name: s.name, description: s.description, body: s.body });
        }
    }
    let approval = bot.approval.clone().filter(|a| matches!(a.as_str(), "ask" | "auto" | "plan"));
    let gates = TemplateGates {
        approval,
        reviewer: bot.reviewer.clone().filter(|r| !r.is_empty()),
        ask: bot.ask_rules.clone(),
        block: bot.block_rules.clone(),
        second_yes: crate::second_yes::rules(app, &bot.id).await?,
    };
    let agent = TemplateAgent {
        key,
        name: bot.name.clone(),
        description: bot.description.clone().unwrap_or_default(),
        instructions: bot.instructions.clone().unwrap_or_default(),
        avatar: avatar.filter(|_| !picture),
        color: bot.color.clone().filter(|c| !c.is_empty()),
        browser: bot.browser == Some(true),
        skills,
        new_skills,
        // The engine tests run on is on no other server.
        engine: bot.engine.clone().filter(|e| e != "script"),
        model: bot.model.clone().filter(|m| !m.is_empty() && bot.engine.as_deref() != Some("script")),
        gates,
        handover: TemplateHandover::default(),
    };
    Ok((agent, left))
}

/// Whom the bot gives work to, among the bots of the team; the rest are left out, and a bot held to a list stays held.
async fn handover_of(app: &App, bot: &str, keys: &HashMap<String, String>) -> anyhow::Result<TemplateHandover> {
    let rule = crate::delegation::of(app, bot).await?;
    let to = rule
        .to
        .into_iter()
        .filter_map(|t| {
            let agent = match &t.bot {
                Some(id) => Some(keys.get(id)?.clone()),
                None => None,
            };
            Some(TemplateDelegate { agent, label: t.label, ways: t.ways, ask_first: t.ask_first })
        })
        .collect();
    let escalate = rule.escalate.and_then(|e| Some((keys.get(&e.bot)?.clone(), e.on)));
    let (escalate_to, escalate_on) = escalate.map_or((None, vec![]), |(to, on)| (Some(to), on));
    Ok(TemplateHandover { labels: rule.labels, limited: rule.limited, to, escalate_to, escalate_on })
}

fn settings_of(s: &RoutineSettings) -> TemplateRoutineSettings {
    let s = s.clone();
    TemplateRoutineSettings {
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
    }
}

/// A routine as the file says it, or why it is left out.
pub(crate) fn routine_of(r: &Routine, keys: &HashMap<String, String>, key: String) -> Result<(TemplateRoutine, bool), Key> {
    if matches!(r.schedule, Schedule::Once { .. } | Schedule::Unknown) {
        return Err(Key::TemplateLeftOnce);
    }
    let agent = keys.get(&r.bot).cloned().unwrap_or_default();
    let mut steps = r.steps.clone();
    for step in &mut steps {
        if let Some(id) = step.bot.as_deref().filter(|b| !b.is_empty()) {
            step.bot = Some(keys.get(id).cloned().ok_or(Key::TemplateLeftStep)?);
        }
    }
    let settings = settings_of(&r.settings);
    // What the file has no place for is what belongs here: an inbox, a channel, a table, a signing secret.
    let whole = template_check::settings_of(&settings) == r.settings;
    Ok((TemplateRoutine { key, agent, name: r.name.clone(), prompt: r.prompt.clone(), schedule: r.schedule.clone(), steps, settings }, whole))
}

pub async fn export(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, headers: HeaderMap, b: Body<ExportTemplate>) -> Result<Json<ExportedTemplate>, Failure> {
    Ok(Json(write(&app, &me, body(b)?, locale_of(&headers)).await?))
}

pub(crate) async fn write(app: &App, me: &Person, given: ExportTemplate, locale: Locale) -> Result<ExportedTemplate, Failure> {
    let (mut agents, mut left, mut used, mut keys, mut bots) = (vec![], vec![], HashSet::new(), HashMap::new(), vec![]);
    for id in &given.bots {
        if keys.contains_key(id) || bots.len() == template_check::AGENTS_MAX {
            continue;
        }
        let bot = own_bot(app, me, id).await?;
        keys.insert(bot.id.clone(), key_of(&bot.name, "bot", &mut used));
        bots.push(bot);
    }
    for bot in &bots {
        let (mut agent, mut without) = agent_of(app, bot, keys.get(&bot.id).cloned().unwrap_or_default(), locale).await?;
        agent.handover = handover_of(app, &bot.id, &keys).await?;
        agents.push(agent);
        left.append(&mut without);
    }
    let mut routines = vec![];
    if given.routines {
        let mut used = HashSet::new();
        for r in crate::routines::list(app, &me.id).await?.iter().filter(|r| keys.contains_key(&r.bot)) {
            let named = |key: Key| Text::with(key, [("routine", r.name.clone())]).render(locale);
            match routine_of(r, &keys, key_of(&r.name, "routine", &mut used)) {
                Ok((routine, whole)) => {
                    if !whole {
                        left.push(named(Key::TemplateLeftStarts));
                    }
                    routines.push(routine);
                }
                Err(why) => left.push(named(why)),
            }
        }
    }
    let mut tasks = vec![];
    if given.tasks {
        let mut used = HashSet::new();
        let mut all = crate::tasks::list(app, &me.id).await?;
        all.reverse();
        all.retain(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::WontDo));
        let mut with: HashSet<String> = all.iter().filter(|t| t.bot.as_ref().is_some_and(|b| keys.contains_key(b))).map(|t| t.id.clone()).collect();
        // The task theirs are part of comes along, whoever it is given to: without it they would hang apart.
        loop {
            let up: Vec<String> = all.iter().filter(|t| with.contains(&t.id)).filter_map(|t| t.parent.clone()).filter(|p| !with.contains(p) && all.iter().any(|t| t.id == *p)).collect();
            if up.is_empty() {
                break;
            }
            with.extend(up);
        }
        let open: Vec<_> = all.into_iter().filter(|t| with.contains(&t.id)).map(|t| (key_of(&t.title, "task", &mut used), t)).collect();
        let task_keys: HashMap<&str, &String> = open.iter().map(|(key, t)| (t.id.as_str(), key)).collect();
        let other = |id: &String| task_keys.get(id.as_str()).map(|k| (*k).clone());
        for (key, t) in &open {
            tasks.push(TemplateTask {
                key: key.clone(),
                title: t.title.clone(),
                description: t.description.clone(),
                agent: t.bot.as_ref().and_then(|b| keys.get(b)).cloned(),
                priority: Some(t.priority),
                labels: t.labels.clone(),
                parent: t.parent.as_ref().and_then(other),
                needs: t.needs.iter().filter_map(other).collect(),
            });
        }
    }
    let connections = named_connections(app, me, &bots, locale).await?;
    let template = TeamTemplate {
        version: TEMPLATE_VERSION,
        name: given.name.trim().to_owned(),
        description: given.description.trim().to_owned(),
        group: String::new(),
        params: vec![],
        agents,
        tasks,
        routines,
        connections,
    };
    template_check::check(&template, locale).map_err(|f| bad(f.2))?;
    Ok(ExportedTemplate { template, left })
}

/// The catalog's services that the bots work with, only by their names.
async fn named_connections(app: &App, me: &Person, bots: &[Bot], locale: Locale) -> Result<Vec<String>, Failure> {
    let all = crate::connections::list(app, me, locale).await?;
    let mut out: Vec<String> = vec![];
    for bot in bots {
        for c in &all.connections {
            // One given to all bots says nothing of these.
            if let Some(id) = c.catalog.as_ref().filter(|id| !out.contains(id) && crate::connection_catalog::entry(id).is_some())
                && !c.all_bots
                && c.bots.contains(&bot.id)
            {
                out.push(id.clone());
            }
        }
    }
    Ok(out)
}
