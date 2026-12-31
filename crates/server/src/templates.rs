//! Whole teams made at once from a file: bots, the tasks and routines they start with and their rules. What is made is
//! made the way a person makes it, by the same calls, and is an ordinary bot, task or routine from then on: nothing
//! here runs a team, and nothing remembers one but the line that lets a request be sent again.
//!
//! Nothing starts by itself: routines come switched off and no task is begun. What a file may hold is
//! `template_check`'s to say, and writing one from bots there already `template_export`'s.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use i18n::{Key, Locale, Text};
use protocol::{
    CreateBot, DelegateTo, Delegation, EditTask, ErrorCode, Escalation, NewRoutine, NewTask, Person, TeamTemplate, TemplateAgent, TemplateEntry, TemplateMade, TemplateRoutine, Templates, UpdateBot,
    UseTemplate,
};
use serde_json::Value;

use crate::api::{Body, Failure, bad, body, locale_of, who_is};
use crate::{App, template_check, templates_ready};

type Who = axum::Extension<Person>;

/// How many files of their own a person keeps.
const OWN_MAX: i64 = 50;
/// How long the line of a making is kept: a request is sent again within minutes, not weeks.
const RUN_KEEP_MS: i64 = 30 * 86_400_000;

/// One team is made at a time, so a request sent twice at once does not make two.
static MAKING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

fn gone() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::TemplateGone.into())
}

async fn own(app: &App, me: &Person) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as("SELECT id, template FROM team_templates WHERE owner = ? ORDER BY created_at DESC, id").bind(&me.id).fetch_all(&app.hub.read).await?)
}

async fn list(State(app): State<Arc<App>>, axum::Extension(me): Who, headers: HeaderMap) -> Result<Json<Templates>, Failure> {
    let mut templates: Vec<TemplateEntry> =
        own(&app, &me).await?.into_iter().filter_map(|(id, text)| Some(TemplateEntry { id, own: true, template: serde_json::from_str(&text).ok()? })).collect();
    templates.extend(templates_ready::all(locale_of(&headers)).into_iter().map(|(id, template)| TemplateEntry { id, own: false, template }));
    Ok(Json(Templates { templates }))
}

/// Keeps a team file, once: the same file given again is the one kept already.
async fn keep(State(app): State<Arc<App>>, axum::Extension(me): Who, headers: HeaderMap, b: Body<Value>) -> Result<Json<TemplateEntry>, Failure> {
    let template = template_check::read(body(b)?, locale_of(&headers))?;
    let text = serde_json::to_string(&template).map_err(anyhow::Error::from)?;
    let mut w = app.hub.writer().await;
    let same: Option<String> = sqlx::query_scalar("SELECT id FROM team_templates WHERE owner = ? AND template = ?").bind(&me.id).bind(&text).fetch_optional(&mut *w).await.map_err(anyhow::Error::from)?;
    if let Some(id) = same {
        return Ok(Json(TemplateEntry { id, own: true, template }));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM team_templates WHERE owner = ?").bind(&me.id).fetch_one(&mut *w).await.map_err(anyhow::Error::from)?;
    if count >= OWN_MAX {
        return Err(bad(Text::with(Key::TemplateFull, [("max", OWN_MAX.to_string())])));
    }
    let id = crate::new_id();
    sqlx::query("INSERT INTO team_templates (id, owner, template, created_at) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&me.id)
        .bind(&text)
        .bind(crate::now_ms())
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(TemplateEntry { id, own: true, template }))
}

async fn forget(State(app): State<Arc<App>>, axum::Extension(me): Who, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let done = sqlx::query("DELETE FROM team_templates WHERE id = ? AND owner = ?").bind(&id).bind(&me.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 { Err(gone()) } else { Ok(StatusCode::NO_CONTENT) }
}

async fn instantiate(State(app): State<Arc<App>>, axum::Extension(me): Who, Path(id): Path<String>, headers: HeaderMap, b: Body<UseTemplate>) -> Result<Json<TemplateMade>, Failure> {
    let given = body(b)?;
    let locale = locale_of(&headers);
    // On its own task: an app that goes away would otherwise cut it between making a bot and writing down that it did,
    // and the request sent again would make that bot twice.
    let made = tokio::spawn(async move { Box::pin(make(&app, &me, &id, given, locale)).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(made))
}

/// A making: the team as it is made, and what was made of it so far, by the kind and key of each part.
struct Run {
    owner: String,
    id: String,
    team: TeamTemplate,
    timezone: String,
    made: BTreeMap<String, String>,
}

/// The mark of a part that was made and needs nothing more.
const DONE: &str = "done";

impl Run {
    async fn begun(app: &App, me: &Person, id: &str, template: &str) -> Result<Option<Run>, Failure> {
        let row: Option<(String, String, String, String)> =
            sqlx::query_as("SELECT template, filled, timezone, made FROM template_runs WHERE owner = ? AND run = ?").bind(&me.id).bind(id).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
        let Some((of, filled, timezone, made)) = row else { return Ok(None) };
        if of != template {
            return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::TemplateRun.into()));
        }
        let (team, made) = (serde_json::from_str(&filled).map_err(anyhow::Error::from)?, serde_json::from_str(&made).map_err(anyhow::Error::from)?);
        Ok(Some(Run { owner: me.id.clone(), id: id.into(), team, timezone, made }))
    }

    async fn begin(app: &App, me: &Person, id: &str, template: &str, team: TeamTemplate, timezone: String) -> anyhow::Result<Run> {
        let now = crate::now_ms();
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM template_runs WHERE created_at < ?").bind(now - RUN_KEEP_MS).execute(&mut *w).await?;
        sqlx::query("INSERT INTO template_runs (owner, run, template, filled, timezone, made, created_at) VALUES (?, ?, ?, ?, ?, '{}', ?)")
            .bind(&me.id)
            .bind(id)
            .bind(template)
            .bind(serde_json::to_string(&team)?)
            .bind(&timezone)
            .bind(now)
            .execute(&mut *w)
            .await?;
        Ok(Run { owner: me.id.clone(), id: id.into(), team, timezone, made: BTreeMap::new() })
    }

    async fn note(&mut self, app: &App, part: String, what: &str) -> anyhow::Result<()> {
        self.made.insert(part, what.into());
        sqlx::query("UPDATE template_runs SET made = ? WHERE owner = ? AND run = ?")
            .bind(serde_json::to_string(&self.made)?)
            .bind(&self.owner)
            .bind(&self.id)
            .execute(&mut *app.hub.writer().await)
            .await?;
        Ok(())
    }

    fn has(&self, part: &str) -> bool {
        self.made.contains_key(part)
    }

    fn id_of(&self, kind: &str, key: &str) -> Option<String> {
        self.made.get(&format!("{kind}:{key}")).cloned()
    }

    /// The bot made from `key`, while it is there and the person's.
    async fn bot(&self, app: &App, key: &str) -> anyhow::Result<Option<protocol::Bot>> {
        let Some(id) = self.id_of("bot", key) else { return Ok(None) };
        Ok(app.hub.bot(&id).await?.filter(|(owner, _)| *owner == self.owner).map(|(_, bot)| bot))
    }
}

/// The engine a bot of the team would run on, and whether the one it names is not on this server.
async fn engine_of(app: &App, agent: &TemplateAgent) -> anyhow::Result<(String, bool)> {
    let missing = agent.engine.as_deref().is_some_and(|e| engine::agents::spec(e).is_some_and(|spec| !app.config.agents.installed(spec)));
    if let Some(named) = agent.engine.as_deref().filter(|_| !missing) {
        return Ok((named.to_owned(), false));
    }
    let own = match app.config.engine {
        crate::EngineChoice::Script => "script",
        crate::EngineChoice::Claude(_) => "claude",
    };
    let chosen = if agent.model.is_none() || missing { crate::usage::new_bot_default(app).await? } else { None };
    Ok((chosen.map_or_else(|| own.to_owned(), |(engine, _)| engine), missing))
}

/// Fits the team to this server, and says where it could not be as written.
pub(crate) async fn fit(app: &App, me: &Person, team: &mut TeamTemplate, locale: Locale) -> Result<Vec<String>, Failure> {
    let mut notes = vec![];
    let alone = !crate::second_yes::possible(app, &me.id).await?;
    let mut engines = HashMap::new();
    for agent in &mut team.agents {
        let (engine, missing) = engine_of(app, agent).await?;
        engines.insert(agent.key.clone(), engine);
        if missing {
            let named = agent.engine.take().unwrap_or_default();
            agent.model = None;
            notes.push(Text::with(Key::TemplateNoteEngine, [("bot", agent.name.clone()), ("engine", named)]).render(locale));
        }
        // A step no second person could ever allow would be refused for good; it is still not let through unasked.
        if alone && !agent.gates.second_yes.is_empty() {
            agent.gates.ask.append(&mut agent.gates.second_yes);
            notes.push(Text::with(Key::TemplateNoteSecond, [("bot", agent.name.clone())]).render(locale));
        }
    }
    template_check::check_routines(team, |a| engines.get(&a.key).cloned().unwrap_or_default(), locale)?;
    Ok(notes)
}

async fn make(app: &Arc<App>, me: &Person, id: &str, given: UseTemplate, locale: Locale) -> Result<TemplateMade, Failure> {
    let run_id = given.run.trim();
    if !(8..=64).contains(&run_id.len()) || !run_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(bad(Key::TemplateRun));
    }
    let _one = MAKING.lock().await;
    let (mut run, notes) = match Run::begun(app, me, run_id, id).await? {
        Some(mut run) => {
            let notes = fit(app, me, &mut run.team, locale).await?;
            (run, notes)
        }
        None => {
            let kept = own(app, me).await?.into_iter().find(|(have, _)| have == id).map(|(_, text)| serde_json::from_str(&text)).transpose().map_err(anyhow::Error::from)?;
            let template = kept.or_else(|| templates_ready::one(id, locale)).ok_or_else(gone)?;
            let answers = given.params.into_iter().map(|a| (a.key, a.value)).collect();
            let filled = template_check::fill(&template, &answers, locale)?;
            let timezone = given.timezone.filter(|t| !t.is_empty()).unwrap_or_else(|| "UTC".into());
            crate::schedule::time_zone(&timezone).map_err(bad)?;
            // Fitted before it is begun, so what this server refuses leaves nothing behind.
            let mut team = filled.clone();
            let notes = fit(app, me, &mut team, locale).await?;
            let mut run = Run::begin(app, me, run_id, id, filled, timezone).await?;
            run.team = team;
            (run, notes)
        }
    };
    if !run.has(DONE) {
        let team = run.team.clone();
        let who = crate::bot_versions::By::team(&me.id, &team.name);
        crate::bot_versions::by(who, make_bots(app, me, &mut run, &team)).await?;
        make_tasks(app, me, &mut run, &team).await?;
        for routine in &team.routines {
            make_routine(app, me, &mut run, routine).await?;
        }
        run.note(app, DONE.into(), "").await?;
        crate::access_log::record(app, Some(&who_is(me)), "template.used", id, Some(&team.name), &[]).await;
    }
    let mut made = TemplateMade { notes, ..Default::default() };
    for agent in &run.team.agents {
        made.bots.extend(run.bot(app, &agent.key).await?);
    }
    let ids = |kind: &str| -> HashSet<&String> { run.made.iter().filter(|(k, _)| k.starts_with(kind)).map(|(_, id)| id).collect() };
    let (tasks, routines) = (ids("task:"), ids("routine:"));
    made.tasks = crate::tasks::list(app, &me.id).await?.into_iter().rev().filter(|t| tasks.contains(&t.id)).collect();
    made.routines = crate::routines::list(app, &me.id).await?.into_iter().filter(|r| routines.contains(&r.id)).collect();
    Ok(made)
}

async fn make_bots(app: &Arc<App>, me: &Person, run: &mut Run, team: &TeamTemplate) -> Result<(), Failure> {
    let group = match team.group.trim() {
        "" => None,
        name => {
            // A group of theirs with the name is the one meant; a second beside it would tell nobody anything.
            let have = app.hub.groups(&me.id).await?.into_iter().find(|g| g.name == name && !app.hub.is_space(&g.id) && app.hub.group_owner(&g.id).as_deref() == Some(me.id.as_str()));
            Some(match have {
                Some(g) => g.id,
                None => app.hub.create_group(&me.id, name, None).await?.id,
            })
        }
    };
    for agent in &team.agents {
        let bot = match run.bot(app, &agent.key).await? {
            Some(bot) => bot,
            None => {
                let some = |s: &str| Some(s.to_owned()).filter(|s| !s.is_empty());
                let new = CreateBot {
                    name: agent.name.clone(),
                    group: group.clone(),
                    avatar: agent.avatar.clone(),
                    color: agent.color.clone(),
                    description: some(&agent.description),
                    instructions: some(&agent.instructions),
                    model: agent.model.clone(),
                    engine: agent.engine.clone(),
                    set_up: false,
                };
                let made = Box::pin(crate::api::make_bot(app, me, new)).await?;
                run.made.remove(&format!("rules:{}", agent.key));
                run.made.remove(&format!("handover:{}", agent.key));
                run.note(app, format!("bot:{}", agent.key), &made.bot.id).await?;
                made.bot
            }
        };
        let rules = format!("rules:{}", agent.key);
        if !run.has(&rules) {
            give_rules(app, me, &bot, agent).await?;
            run.note(app, rules, "").await?;
        }
    }
    // Once every bot is there, as each may name any other.
    for agent in team.agents.iter().filter(|a| !a.handover.is_empty()) {
        let part = format!("handover:{}", agent.key);
        let Some(bot) = run.bot(app, &agent.key).await?.filter(|_| !run.has(&part)) else { continue };
        let h = &agent.handover;
        let rule = Delegation {
            labels: h.labels.clone(),
            limited: h.limited,
            to: h.to.iter().map(|t| DelegateTo { bot: t.agent.as_deref().and_then(|a| run.id_of("bot", a)), label: t.label.clone(), ways: t.ways.clone(), ask_first: t.ask_first }).collect(),
            escalate: h.escalate_to.as_deref().and_then(|a| run.id_of("bot", a)).map(|bot| Escalation { bot, on: h.escalate_on.clone() }),
        };
        crate::delegation::save(app, me, &bot, rule).await?;
        run.note(app, part, "").await?;
    }
    Ok(())
}

/// Gives a bot just made its skills and what it asks before it does.
async fn give_rules(app: &App, me: &Person, bot: &protocol::Bot, agent: &TemplateAgent) -> Result<(), Failure> {
    let locale = app.locale_of(&me.id);
    let skills: Vec<(String, String, String)> = agent
        .skills
        .iter()
        .filter_map(|name| crate::catalog::skill(name, locale))
        .map(|s| (s.name, s.description, s.body))
        .chain(agent.new_skills.iter().map(|s| (s.name.clone(), s.description.clone(), s.body.clone())))
        .collect();
    let (data, id) = (app.config.data_dir.clone(), bot.id.clone());
    tokio::task::spawn_blocking(move || skills.iter().try_for_each(|(name, description, body)| crate::skills::put(&data, &id, name, description, body))).await.map_err(anyhow::Error::from)??;
    let g = &agent.gates;
    let rules = |list: &[String]| -> Result<Option<Vec<String>>, Failure> { Ok(if list.is_empty() { None } else { Some(crate::approvals::clean_rules(list, false).map_err(bad)?) }) };
    let change = UpdateBot {
        browser: agent.browser.then_some(true),
        approval: g.approval.clone(),
        reviewer: g.reviewer.clone(),
        ask_rules: rules(&g.ask)?,
        block_rules: rules(&g.block)?,
        ..Default::default()
    };
    if change != UpdateBot::default() {
        app.hub.update_bot(&bot.id, &change).await?;
    }
    if !g.second_yes.is_empty() {
        crate::second_yes::set_rules(app, &bot.id, &me.id, &g.second_yes).await?;
    }
    Ok(())
}

async fn make_tasks(app: &App, me: &Person, run: &mut Run, team: &TeamTemplate) -> Result<(), Failure> {
    // A task is made after the one it is part of; what it waits for is written once all are there, as a task may
    // wait for one of its own parts.
    let mut left: Vec<_> = team.tasks.iter().collect();
    while !left.is_empty() {
        let (ready, later): (Vec<_>, Vec<_>) = left.into_iter().partition(|t| t.parent.as_deref().is_none_or(|p| run.id_of("task", p).is_some()));
        if ready.is_empty() {
            return Err(anyhow::anyhow!("a team's tasks are part of each other in a circle").into());
        }
        for t in ready {
            if run.id_of("task", &t.key).is_some() {
                continue;
            }
            let new = NewTask {
                title: t.title.clone(),
                description: t.description.clone(),
                priority: t.priority,
                bot: t.agent.as_deref().and_then(|a| run.id_of("bot", a)),
                labels: t.labels.clone(),
                parent: t.parent.as_deref().and_then(|p| run.id_of("task", p)),
                needs: vec![],
            };
            let task = crate::tasks::create(app, &me.id, &new, None, false).await?;
            run.note(app, format!("task:{}", t.key), &task.id).await?;
        }
        left = later;
    }
    // A new task goes on top of its column, which would show the last of them first.
    let top = crate::tasks::list(app, &me.id).await?.iter().filter(|t| run.made.values().any(|id| *id == t.id)).map(|t| t.position).fold(f64::INFINITY, f64::min);
    for (i, t) in team.tasks.iter().enumerate() {
        let part = format!("order:{}", t.key);
        let Some(id) = run.id_of("task", &t.key).filter(|_| !run.has(&part)) else { continue };
        // One the person deleted meanwhile is left out rather than made again under their hands.
        if crate::tasks::get(app, &me.id, &id).await?.is_some() {
            let needs: Vec<String> = t.needs.iter().filter_map(|n| run.id_of("task", n)).collect();
            let waits = !needs.is_empty();
            let place = top + i as f64 / (team.tasks.len() + 1) as f64;
            crate::tasks::edit(app, &me.id, &id, &EditTask { position: Some(place), needs: waits.then_some(needs), ..Default::default() }, false).await?;
            if waits && t.agent.is_some() {
                crate::task_links::put_off(app, &id, true).await?;
            }
        }
        run.note(app, part, "").await?;
    }
    Ok(())
}

async fn make_routine(app: &App, me: &Person, run: &mut Run, r: &TemplateRoutine) -> Result<(), Failure> {
    if run.id_of("routine", &r.key).is_some() {
        return Ok(());
    }
    let Some(bot) = run.bot(app, &r.agent).await? else { return Ok(()) };
    let mut steps = r.steps.clone();
    for step in &mut steps {
        step.bot = step.bot.as_deref().filter(|key| *key != r.agent).and_then(|key| run.id_of("bot", key));
    }
    let new = NewRoutine {
        name: r.name.clone(),
        prompt: r.prompt.clone(),
        schedule: r.schedule.clone(),
        timezone: run.timezone.clone(),
        enabled: Some(false),
        steps: Some(steps),
        settings: Some(template_check::settings_of(&r.settings)),
        layout: None,
        notes: None,
    };
    let routine = crate::routines::create(app, &me.id, &bot, &new).await?;
    run.note(app, format!("routine:{}", r.key), &routine.id).await?;
    crate::access_log::routine(app, Some(&who_is(me)), &routine, None, false).await;
    Ok(())
}

pub fn routes() -> axum::Router<Arc<App>> {
    use axum::routing::{delete, get, post};
    axum::Router::new()
        .route("/api/templates", get(list).post(keep))
        .route("/api/templates/export", post(crate::template_export::export))
        .route("/api/templates/{id}", delete(forget))
        .route("/api/templates/{id}/instantiate", post(instantiate))
}
