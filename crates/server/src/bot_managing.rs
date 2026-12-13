//! A bot changing its own settings and skills, and a manager bot looking after the person's other bots once they are
//! made: changing one, archiving one, giving one a skill, and seeing which models a bot can be given. Every change goes
//! through the same checks as the app's own bot page. A bot asked by the person to change something should not have to
//! send them to that page, so a change is made at once in a turn the person's own message started. New instructions
//! are the exception: they change what the bot does for good, and words it read elsewhere could have asked for them, so
//! the person sees them on a card first. In a turn a routine, a task or another bot started, nobody reads the chat, so
//! a change of what the bot runs on, whom it reports to or its skills waits for a card as well. Another manager is left
//! to the person.

use crate::App;
use crate::cards::{self, Confirmed};
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde::Deserialize;
use serde_json::{Value, json};

/// How much of new instructions the card shows.
const INSTRUCTIONS_SHOWN: usize = 600;

/// At most this many models of one provider are listed, so the answer stays readable.
const MODELS_LISTED: usize = 40;

pub fn tools(manager: bool) -> Vec<Tool> {
    let mut tools = vec![
        Tool {
            name: "models_list",
            description: "List the engines and models a bot can be given, for bot_update.",
            input_schema: json!({"type": "object", "properties": {}}),
        },
        Tool {
            name: "bot_update",
            description: "Change your own settings when the person asks: name, description, model, effort, engine, \
                color; a manager changes another of the person's bots too. Give only the fields to change; an empty string \
                clears description, model, effort or reports_to. When you ask before your steps, new instructions are shown to the person on a card first. \
                Another manager cannot be changed. Read the bot with bot_read first: new instructions replace the old \
                whole, so start from the ones it has. Call models_list before you change a model.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot": {"type": "string", "description": "Your own name for yourself; for a manager, another bot's name or id from bots_list."},
                    "name": {"type": "string", "maxLength": 80},
                    "description": {"type": "string", "maxLength": 500},
                    "instructions": {"type": "string", "maxLength": 20000, "description": "The whole new instructions; they replace the old."},
                    "engine": {"type": "string", "enum": ["claude", "codezal", "codex"]},
                    "model": {"type": "string", "description": "A model from models_list; for codezal, provider/model."},
                    "effort": {"type": "string", "enum": protocol::EFFORTS},
                    "color": {"type": "string", "description": "#rrggbb"},
                    "reports_to": {"type": "string", "description": "Manager only: the manager bot it reports to, by name or id; empty for none."}
                },
                "required": ["bot"]
            }),
        },
        Tool {
            name: "bot_skill",
            description: "Take a catalog skill for yourself, or drop one of yours; a manager gives another bot one of its \
                own skills or a catalog skill, or takes one away. A skill given is copied into the bot by its name; a skill \
                of that name the bot has is replaced.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot": {"type": "string", "description": "Your own name for yourself; for a manager, another bot's name or id."},
                    "skill": {"type": "string", "description": "The skill's name, as in your skills or the catalog."},
                    "on": {"type": "boolean", "description": "true gives it, false takes it away."}
                },
                "required": ["bot", "skill", "on"]
            }),
        },
    ];
    if manager {
        tools.push(Tool {
            name: "bot_archive",
            description: "Archive one of the person's bots (manager): it takes no more messages and its routines stop. The \
                person can bring it back from the archive. A manager cannot be archived.",
            input_schema: json!({
                "type": "object",
                "properties": {"bot": {"type": "string", "description": "The bot's name or id, from bots_list."}},
                "required": ["bot"]
            }),
        });
    }
    tools
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "models_list" | "bot_update" | "bot_archive" | "bot_skill")
}

// A field the tool does not take is refused by name, rather than passed over as if it had been set.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    bot: String,
    name: Option<String>,
    description: Option<String>,
    instructions: Option<String>,
    engine: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    color: Option<String>,
    reports_to: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Skill {
    bot: String,
    skill: String,
    on: bool,
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    if me.manager != Some(true) && name == "bot_archive" {
        bail!("Only a manager bot archives other bots; the person can make this bot one.");
    }
    let given = |e: serde_json::Error| anyhow::anyhow!("The arguments are not as the tool asks: {e}");
    match name {
        "models_list" => models_list(app, caller).await,
        "bot_update" => update(app, caller, &me, serde_json::from_value(args.clone()).map_err(given)?).await,
        "bot_archive" => {
            let bot = args.get("bot").and_then(Value::as_str).context("Give the bot.")?;
            archive(app, caller, bot).await
        }
        "bot_skill" => skill(app, caller, &me, serde_json::from_value(args.clone()).map_err(given)?).await,
        other => bail!("unknown tool {other}"),
    }
}

/// One of the person's bots that is not archived, by id or name; the caller itself too.
pub(crate) async fn target(app: &App, caller: &Caller, name: &str) -> anyhow::Result<protocol::Bot> {
    let name = name.trim();
    let bots: Vec<protocol::Bot> = app.hub.bots(&caller.person).await?.into_iter().filter(|b| b.archived != Some(true)).collect();
    let found: Vec<&protocol::Bot> = match bots.iter().find(|b| b.id == name) {
        Some(b) => vec![b],
        None => bots.iter().filter(|b| b.name.to_lowercase() == name.to_lowercase()).collect(),
    };
    match found.as_slice() {
        [] => bail!("There is no bot {name}; bots_list shows them."),
        [b] => Ok((*b).clone()),
        _ => bail!("Several bots are called {name}; give the id from bots_list."),
    }
}

/// The person the bot works for, as the app's page would act for them. They act as a member: a manager bot never
/// reaches what only the server's administrators may change.
async fn acting(app: &App, caller: &Caller) -> anyhow::Result<(protocol::Person, crate::access::Caller)> {
    let person = app.hub.person(&caller.person).await?.context("the person is gone")?;
    let access = crate::access::Caller { person: person.clone(), role: protocol::account::Role::Member, session: None, expires_at: None };
    Ok((person, access))
}

/// Asks the person on a card; `None` is a yes, otherwise what to tell the bot.
pub(crate) async fn ask(app: &App, caller: &Caller, question: &str, detail: &str) -> anyhow::Result<Option<String>> {
    ask_with(app, caller, question, detail, Key::BotChangeAllow, Key::BotChangeDeny).await
}

/// [`ask`], with the card's two answers named for what is asked.
async fn ask_with(app: &App, caller: &Caller, question: &str, detail: &str, yes: Key, no: Key) -> anyhow::Result<Option<String>> {
    Ok(match cards::confirm(app, caller, question, detail, yes.into(), no.into()).await? {
        Confirmed::Yes => None,
        Confirmed::No => Some("The person did not allow it.".into()),
        Confirmed::Expired => Some("Nobody answered the card in time.".into()),
        Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing yes: {w:?}. Call again for a new card if they want it.")),
    })
}

async fn models_list(app: &App, caller: &Caller) -> anyhow::Result<String> {
    let locale = app.locale_of(&caller.person);
    let shown = |list: protocol::ModelList| -> String {
        if let Some(error) = list.error.filter(|_| list.models.is_empty()) {
            return error;
        }
        let mut ids: Vec<String> = list.models.iter().take(MODELS_LISTED).map(|m| if m.id.is_empty() { "(empty: the default)".into() } else { m.id.clone() }).collect();
        if list.models.len() > MODELS_LISTED {
            ids.push("…".into());
        }
        ids.join(", ")
    };
    let mut lines = vec![];
    let claude = crate::models::claude(app, locale).await;
    if !claude.models.is_empty() || claude.error.is_some() {
        lines.push(format!("- claude: {}", shown(claude)));
    }
    let codex = crate::models::codex(app, locale).await;
    if !codex.models.is_empty() {
        lines.push(format!("- codex: {}", shown(codex)));
    }
    let keys = app.hub.provider_keys(&caller.person).await?;
    for (id, name) in engine::codezal::PROVIDERS.iter().filter(|(id, _)| keys.contains_key(*id)) {
        let list = crate::models::provider(app, &caller.person, id, name, locale).await;
        lines.push(format!("- codezal, {name}: give the model as {id}/<model>: {}", shown(list)));
    }
    if keys.is_empty() {
        lines.push("- codezal: no provider has an API key saved; the person adds one in the settings.".into());
    }
    Ok(lines.join("\n"))
}

async fn update(app: &App, caller: &Caller, me: &protocol::Bot, c: Change) -> anyhow::Result<String> {
    let locale = app.locale_of(&caller.person);
    let refused = |f: crate::api::Failure| anyhow::anyhow!(f.2.render(locale));
    let bot = target(app, caller, &c.bot).await?;
    let itself = bot.id == me.id;
    if !itself && me.manager != Some(true) {
        bail!("Only a manager bot changes another bot; give your own name to change yourself, or ask {} with bot_ask.", bot.name);
    }
    if c.reports_to.is_some() && me.manager != Some(true) {
        bail!("Only a manager sets whom a bot reports to; the person does it on the bot's page.");
    }
    if !itself && bot.manager == Some(true) {
        bail!("{} is a manager too; only the person changes another manager.", bot.name);
    }
    // These run commands without a sandbox, so only the person puts a bot on one, from the bot's page.
    if c.engine.as_deref().is_some_and(|e| !matches!(e, "claude" | "codezal" | "codex")) {
        bail!("A manager puts a bot on claude, codezal or codex; the other agents are the person's to choose.");
    }
    let reports_to = match c.reports_to.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(m) => {
            let manager = target(app, caller, m).await?;
            if manager.manager != Some(true) {
                bail!("{} is not a manager.", manager.name);
            }
            Some(manager.id)
        }
    };
    if let Some(n) = &c.name {
        crate::api::name(n, Key::BotNameLength, 80).map_err(refused)?;
    }
    crate::api::check_bot_fields(&None, &c.color, &c.description, &c.instructions, &c.model).map_err(refused)?;
    let change = protocol::UpdateBot {
        name: c.name,
        description: c.description,
        instructions: c.instructions,
        engine: c.engine,
        model: c.model,
        effort: c.effort,
        color: c.color,
        reports_to,
        ..Default::default()
    };
    if change == protocol::UpdateBot::default() {
        bail!("Give at least one field to change.");
    }
    // See the module's notes for when a change waits for a card.
    let runs_on = change.engine.is_some() || change.model.is_some() || change.effort.is_some() || change.reports_to.is_some();
    if change.instructions.is_some() || (runs_on && !cards::person_here(app, caller).await) {
        let mut lines = vec![];
        if let Some(n) = &change.name {
            lines.push(format!("Name: {n}"));
        }
        if let Some(i) = &change.instructions {
            let start: String = i.trim().chars().take(INSTRUCTIONS_SHOWN).collect();
            let more = if i.trim().chars().count() > INSTRUCTIONS_SHOWN { "…" } else { "" };
            lines.push(format!("Instructions: {start}{more}"));
        }
        for (what, v) in [("Engine", &change.engine), ("Model", &change.model), ("Effort", &change.effort)] {
            if let Some(v) = v {
                lines.push(format!("{what}: {}", if v.is_empty() { "default" } else { v }));
            }
        }
        if let Some(m) = &c.reports_to {
            lines.push(format!("Reports to: {}", if m.trim().is_empty() { "nobody" } else { m.trim() }));
        }
        let question = Text::with(Key::BotChangeConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
        if let Some(why) = ask(app, caller, &question, &lines.join("\n")).await? {
            return Ok(format!("{} was not changed. {why}", bot.name));
        }
    }
    let (person, access) = acting(app, caller).await?;
    let updated = crate::api::change_bot(app, &person, &access, &bot.id, change).await.map_err(refused)?;
    Ok(format!("{} updated.", updated.name))
}

async fn archive(app: &App, caller: &Caller, name: &str) -> anyhow::Result<String> {
    let locale = app.locale_of(&caller.person);
    let bot = target(app, caller, name).await?;
    if bot.manager == Some(true) {
        bail!("A manager cannot be archived by a bot; the person archives it.");
    }
    let (person, access) = acting(app, caller).await?;
    let change = protocol::UpdateBot { archived: Some(true), ..Default::default() };
    crate::api::change_bot(app, &person, &access, &bot.id, change).await.map_err(|f| anyhow::anyhow!(f.2.render(locale)))?;
    Ok(format!("{} archived. The person can bring it back from the archive.", bot.name))
}

async fn skill(app: &App, caller: &Caller, me: &protocol::Bot, s: Skill) -> anyhow::Result<String> {
    let locale = app.locale_of(&caller.person);
    let bot = target(app, caller, &s.bot).await?;
    let itself = bot.id == me.id;
    if !itself && bot.manager == Some(true) {
        bail!("{} is a manager too; only the person changes another manager.", bot.name);
    }
    if !itself && me.manager != Some(true) {
        bail!("Only a manager bot gives another bot a skill; give your own name for yourself.");
    }
    // See the module's notes for when a change waits for a card; only taking a catalog skill for itself never does.
    let card = !cards::person_here(app, caller).await;
    let (person, _) = acting(app, caller).await?;
    crate::api::usable_bot(app, &person, &bot.id, crate::hub::Use::Edit).await.map_err(|f| anyhow::anyhow!(f.2.render(locale)))?;
    let data = app.config.data_dir.clone();
    let wanted = s.skill.trim().to_lowercase();
    if !s.on {
        let (d, id, n) = (data, bot.id.clone(), wanted.clone());
        if !tokio::task::spawn_blocking(move || crate::skills::exists(&d, &id, &n)).await? {
            bail!("{} has no skill {wanted}.", bot.name);
        }
        let question = Text::with(Key::BotChangeConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
        if card && let Some(why) = ask(app, caller, &question, &format!("Take away the skill {wanted}")).await? {
            return Ok(format!("{} keeps the skill. {why}", bot.name));
        }
        let (d, id, n) = (app.config.data_dir.clone(), bot.id.clone(), wanted.clone());
        tokio::task::spawn_blocking(move || crate::skills::remove(&d, &id, &n)).await??;
        return Ok(format!("The {wanted} skill is off for {}.", bot.name));
    }
    // The manager's own skill first, as that is the one it knows; then the catalog's.
    let (d, own_id, n) = (data.clone(), me.id.clone(), wanted.clone());
    let own = tokio::task::spawn_blocking(move || crate::skills::get(&d, &own_id, &n)).await??;
    let (name, description, body) = match (own, crate::catalog::skill(&wanted, locale)) {
        (Some(o), _) => (o.name, o.description, o.body),
        (None, Some(c)) => (c.name, c.description, c.body),
        (None, None) => {
            let (d, own_id) = (data.clone(), me.id.clone());
            let mine: Vec<String> = tokio::task::spawn_blocking(move || crate::skills::list(&d, &own_id)).await??.into_iter().map(|s| s.name).collect();
            let catalog: Vec<String> = crate::catalog::catalog(locale).skills.into_iter().map(|s| s.name).collect();
            bail!("There is no skill {wanted}. Yours: {}. In the catalog: {}.", if mine.is_empty() { "none".into() } else { mine.join(", ") }, catalog.join(", "));
        }
    };
    if itself && crate::skills::folder_name(&name).is_some_and(|f| crate::skills::exists(&data, &me.id, &f)) {
        return Ok(format!("You have the {name} skill already."));
    }
    // A catalog skill a bot takes for itself is only instructions that come with the app, which the person can take
    // away; a card for it asks the person about a step of the work they gave, so none is shown.
    if itself {
        let (id, n) = (me.id.clone(), name.clone());
        tokio::task::spawn_blocking(move || crate::skills::put(&data, &id, &n, &description, &body)).await??;
        return Ok(format!("The {name} skill is on for you."));
    }
    // A skill of the same name may be one the person wrote or changed; the card says it goes.
    let replaces = crate::skills::folder_name(&name).is_some_and(|f| crate::skills::exists(&data, &bot.id, &f));
    let detail = if replaces { format!("{description}\n\nThis replaces the {name} skill {} has now.", bot.name) } else { description.clone() };
    let question = Text::with(Key::BotSkillConfirm, [("bot", me.name.clone()), ("target", bot.name.clone()), ("skill", name.clone())]).render(locale);
    if card && let Some(why) = ask_with(app, caller, &question, &detail, Key::BotSkillAllow, Key::BotSkillDeny).await? {
        return Ok(format!("{} did not get the skill. {why}", bot.name));
    }
    let (id, n) = (bot.id.clone(), name.clone());
    tokio::task::spawn_blocking(move || crate::skills::put(&data, &id, &n, &description, &body)).await??;
    Ok(format!("The {name} skill is on for {}.", bot.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field the tools offer is taken: refusing unknown fields must not refuse one of their own.
    #[test]
    fn every_field_the_tools_offer_is_taken() {
        for tool in tools(true) {
            let properties = tool.input_schema["properties"].as_object().cloned().unwrap_or_default();
            let args: serde_json::Map<String, Value> =
                properties.iter().map(|(k, v)| (k.clone(), if v["type"] == "boolean" { Value::Bool(true) } else { Value::String("x".into()) })).collect();
            let args = Value::Object(args);
            let taken = match tool.name {
                "bot_update" => serde_json::from_value::<Change>(args).map(|_| ()),
                "bot_skill" => serde_json::from_value::<Skill>(args).map(|_| ()),
                _ => Ok(()),
            };
            assert!(taken.is_ok(), "{}: {taken:?}", tool.name);
        }
    }
}
