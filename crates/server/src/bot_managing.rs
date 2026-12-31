//! A bot changing its own settings and skills, and any of the person's other bots when the person asks: changing one,
//! archiving one, giving one a skill, and seeing which models a bot can be given. Every change goes through the same
//! checks as the app's own bot page. A bot asked by the person to change something should not have to send them to that
//! page, so a change is made at once in a turn the person's own message started.
//!
//! What a bot is told to do for good is the exception: new instructions, and a skill the caller wrote given to another
//! bot. Words a bot read elsewhere could have asked for them, so the person reads them whole on a card first, whatever
//! the bot's mode: full access lets a bot take its own steps without asking, not rewrite what it or another bot does
//! from then on. In a turn a routine, a task or another bot started, nobody reads the chat, so a change of another bot,
//! or of what a bot runs on or of its skills, asks on a card as well, and archiving another bot always does.
//!
//! In a guest's chat on a chat app or a group the words asking for a change may be someone else's, so nothing here
//! works; and a bot another person shared is its owner's, so it works on itself only. The chat the person shares with
//! those who use the bot is still where they work with it, so a change is made there when the last words are their own.
//! What others wrote before is in the bot's session too, so each such change waits for a card, which only the person
//! answers (`cards::owners_alone`). The person's other bots are not read from there, as the others would read the answer, and so
//! their instructions, which are replaced whole, are not changed from there either. Work that began in that chat, in a
//! thread or with another bot, is held the same (`turn_info::others_read`).

use crate::App;
use crate::behaviour_cases::proposals::{self, Proposal, Verdict};
use crate::cards::{self, Confirmed};
use crate::mcp::{Caller, Tool};
use crate::skill_history::{self, By};
use crate::turn_info::others_read;
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde::Deserialize;
use serde_json::{Value, json};

/// At most this many models of one provider are listed, so the answer stays readable.
const MODELS_LISTED: usize = 40;

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "models_list",
            description: "List the engines and models a bot can be given, for bot_update.",
            input_schema: json!({"type": "object", "properties": {}}),
        },
        Tool {
            name: "bot_update",
            description: "Change your own settings or another of the person's bots when the person asks: name, \
                description, model, effort, engine, color. Give only the fields to change; an empty string clears \
                description, model or effort. New instructions are shown to the person on a card first. Read the bot with bot_read first: new instructions replace the old \
                whole, so start from the ones it has. Call models_list before you change a model.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot": {"type": "string", "description": "Your own name for yourself, or another bot's name or id from bots_list."},
                    "name": {"type": "string", "maxLength": 80},
                    "description": {"type": "string", "maxLength": 500},
                    "instructions": {"type": "string", "maxLength": crate::api::INSTRUCTIONS_MAX, "description": "The whole new instructions; they replace the old."},
                    "engine": {"type": "string", "enum": ["claude", "codezal", "codex"]},
                    "model": {"type": "string", "description": "A model from models_list; for codezal, provider/model."},
                    "effort": {"type": "string", "enum": protocol::EFFORTS},
                    "color": {"type": "string", "description": "#rrggbb"}
                },
                "required": ["bot"]
            }),
        },
        Tool {
            name: "bot_skill",
            description: "Take a catalog skill for yourself, or drop one of yours; give another of the person's bots one \
                of your own skills or a catalog skill, or take one away. A skill given is copied into the bot by its name; a skill \
                of that name the bot has is replaced.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot": {"type": "string", "description": "Your own name for yourself, or another bot's name or id."},
                    "skill": {"type": "string", "description": "The skill's name, as in your skills or the catalog."},
                    "on": {"type": "boolean", "description": "true gives it, false takes it away."}
                },
                "required": ["bot", "skill", "on"]
            }),
        },
        Tool {
            name: "bot_archive",
            description: "Archive another of the person's bots when they ask: it takes no more messages and its routines \
                stop. The person says yes on a card first, and can bring it back from the archive.",
            input_schema: json!({
                "type": "object",
                "properties": {"bot": {"type": "string", "description": "The bot's name or id, from bots_list."}},
                "required": ["bot"]
            }),
        },
    ]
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
    let given = |e: serde_json::Error| anyhow::anyhow!("The arguments are not as the tool asks: {e}");
    match name {
        "models_list" => models_list(app, caller).await,
        "bot_update" => update(app, caller, &me, serde_json::from_value(args.clone()).map_err(given)?).await,
        "bot_archive" => {
            let bot = args.get("bot").and_then(Value::as_str).context("Give the bot.")?;
            archive(app, caller, &me, bot).await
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

/// The person the bot works for, as the app's page would act for them. They act as a member: a bot never reaches what
/// only the server's administrators may change.
async fn acting(app: &App, caller: &Caller) -> anyhow::Result<(protocol::Person, crate::access::Caller)> {
    let person = app.hub.person(&caller.person).await?.context("the person is gone")?;
    let access = crate::access::Caller { person: person.clone(), role: protocol::account::Role::Member, session: None, via: crate::access_keys::Via::Session, expires_at: None };
    Ok((person, access))
}

/// Refuses a change of a bot where the words asking for it may not be the person's: in a guest's chat, a group, and a
/// chat they share when someone else wrote last. Gives whether others read what comes of the turn, in a shared chat or in work
/// that began in one: there every change waits for a card.
async fn may_change(app: &App, caller: &Caller, itself: bool) -> anyhow::Result<bool> {
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let shared = others_read(app, &chat.id).await;
    if itself && (chat.guest.is_some() || chat.group) {
        bail!("Here someone other than the person you work for writes, so no bot is changed from here, not even you; the person changes bots in their own chat or on a bot's page.");
    }
    if !itself {
        others_are_its_persons(&chat)?;
    }
    if app.hub.read_together(&chat.id).await && !app.hub.owner_wrote_last(&chat.id).await? {
        bail!("The person you work for shares this chat with others, and someone else wrote here last, so no bot is changed now. Do not try again until the person asks for it here themselves; they can also change it on the bot's page.");
    }
    Ok(shared)
}

/// Refuses work on another bot in a chat where someone other than the person writes or reads, and for a bot another
/// person shared with them; also in work that began in a shared chat, as its answer goes back there. What it says holds
/// only while the chat is shared and tells the bot so: read as a lasting rule it was noted down, and the bot refused the
/// person on its own long after the sharing had ended.
pub(crate) async fn may_reach_others(app: &App, caller: &Caller) -> anyhow::Result<()> {
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    others_are_its_persons(&chat)?;
    if others_read(app, &chat.id).await {
        bail!("The person you work for shares this chat, or the one this work came from, with others, who read what comes of it, so their other bots are not reached this way from it for now. Do not try again in this turn. This is no lasting rule, so do not note it as one: the sharing may end, so when the person asks again, call this again rather than go by this answer. They can also ask in a chat with you they do not share.");
    }
    Ok(())
}

/// Refuses work on another bot in a guest's chat or a group, and for a bot another person shared with the person: that
/// bot is its owner's, not a hand over the person's other bots.
fn others_are_its_persons(chat: &crate::hub::ChatRow) -> anyhow::Result<()> {
    if chat.guest.is_some() || chat.group {
        bail!("Here someone other than the person you work for writes, so you work on yourself only; their other bots are theirs to change.");
    }
    if chat.bot.owner.as_deref().is_some_and(|o| o != chat.owner) {
        bail!("You are another person's bot, shared with the person you work for, so you work on yourself only; their own bots are theirs to change.");
    }
    Ok(())
}

/// Asks the person on a card when the bot asks before its steps; `None` is a yes, otherwise what to tell the bot.
pub(crate) async fn ask(app: &App, caller: &Caller, question: &str, detail: &str) -> anyhow::Result<Option<String>> {
    ask_with(app, caller, question, detail, Key::BotChangeAllow, Key::BotChangeDeny, false).await
}

/// Asks the person on a card whatever the bot's mode, for a change of another bot.
pub(crate) async fn ask_for_other(app: &App, caller: &Caller, question: &str, detail: &str) -> anyhow::Result<Option<String>> {
    ask_with(app, caller, question, detail, Key::BotChangeAllow, Key::BotChangeDeny, true).await
}

/// [`ask`], with the card's two answers named for what is asked; `always` shows it whatever the bot's mode.
async fn ask_with(app: &App, caller: &Caller, question: &str, detail: &str, yes: Key, no: Key, always: bool) -> anyhow::Result<Option<String>> {
    let answer = if always {
        cards::confirm_whole(app, caller, question, detail, yes.into(), no.into()).await?
    } else {
        cards::confirm(app, caller, question, detail, yes.into(), no.into()).await?
    };
    Ok(match answer {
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
    let codex = crate::models::codex(app, protocol::plan::CODEX_PLAN, locale).await;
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
    let shared = may_change(app, caller, itself).await?;
    // They are replaced whole, and here they can be neither read first nor shown on the card, which others see.
    if shared && !itself && c.instructions.is_some() {
        bail!("This would replace {}'s whole instructions, which you cannot read from here, as others now read this chat or the one this work came from. Do not try again in this turn; when the person asks again, call this again, as the sharing may have ended. They can also change them on {}'s page, or ask you in a chat they do not share.", bot.name, bot.name);
    }
    // These run commands without a sandbox, so only the person puts a bot on one, from the bot's page.
    if c.engine.as_deref().is_some_and(|e| !matches!(e, "claude" | "codezal" | "codex")) {
        bail!("A bot puts a bot on claude, codezal or codex; the other agents are the person's to choose.");
    }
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
        ..Default::default()
    };
    if change == protocol::UpdateBot::default() {
        bail!("Give at least one field to change.");
    }
    // See the module's notes for when a change waits for a card.
    let runs_on = change.engine.is_some() || change.model.is_some() || change.effort.is_some();
    let here = cards::person_here(app, caller).await;
    if shared || change.instructions.is_some() || (!here && (runs_on || !itself)) {
        let mut lines = vec![];
        if let Some(n) = &change.name {
            lines.push(format!("Name: {n}"));
        }
        for (what, v) in [("Engine", &change.engine), ("Model", &change.model), ("Effort", &change.effort)] {
            if let Some(v) = v {
                lines.push(format!("{what}: {}", if v.is_empty() { "default" } else { v }));
            }
        }
        for (what, v) in [("Description", &change.description), ("Color", &change.color)] {
            if let Some(v) = v {
                lines.push(format!("{what}: {}", if v.is_empty() { "none" } else { v }));
            }
        }
        // The whole instructions, last: the person approves what the bot will do from now on, not how it begins.
        if let Some(i) = &change.instructions {
            let proposed = Proposal { person: &caller.person, bot: &bot, target: Default::default(), text: i, card: true };
            match proposals::check(app, &proposed).await? {
                Verdict::Back { why, .. } => return Ok(format!("{} was not changed. {why}", bot.name)),
                Verdict::Go(evidence) => lines.extend(evidence.map(|e| proposals::line(app, &caller.person, &e))),
            }
            lines.push(format!("Instructions:\n{}", i.trim()));
        }
        let detail = lines.join("\n");
        let question = Text::with(Key::BotChangeConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
        if let Some(why) = ask_for_other(app, caller, &question, &detail).await? {
            return Ok(format!("{} was not changed. {why}", bot.name));
        }
    }
    let (person, access) = acting(app, caller).await?;
    let who = crate::bot_versions::By::bot(&caller.person);
    let updated = crate::bot_versions::by(who, crate::api::change_bot(app, &person, &access, &bot.id, change)).await.map_err(refused)?;
    Ok(format!("{} updated.", updated.name))
}

async fn archive(app: &App, caller: &Caller, me: &protocol::Bot, name: &str) -> anyhow::Result<String> {
    let locale = app.locale_of(&caller.person);
    let bot = target(app, caller, name).await?;
    if bot.id == me.id {
        bail!("A bot does not archive itself; the person archives it from its page.");
    }
    may_change(app, caller, false).await?;
    let question = Text::with(Key::BotArchiveConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
    let detail = "It takes no more messages and its routines stop. It can be brought back from the archive.";
    if let Some(why) = ask_with(app, caller, &question, detail, Key::BotArchiveAllow, Key::BotChangeDeny, true).await? {
        return Ok(format!("{} was not archived. {why}", bot.name));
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
    let shared = may_change(app, caller, itself).await?;
    // See the module's notes for when a change waits for a card; taking a catalog skill for itself does only in a chat
    // the person shares.
    let card = shared || !cards::person_here(app, caller).await;
    let (person, _) = acting(app, caller).await?;
    crate::api::usable_bot(app, &person, &bot.id, crate::hub::Use::Edit).await.map_err(|f| anyhow::anyhow!(f.2.render(locale)))?;
    let data = app.config.data_dir.clone();
    let wanted = s.skill.trim().to_lowercase();
    if !s.on {
        let (d, id, n) = (data, bot.id.clone(), wanted.clone());
        if !tokio::task::spawn_blocking(move || crate::skills::exists(&d, &id, &n)).await? {
            bail!("{} has no skill {wanted}.", bot.name);
        }
        if crate::skill_layers::locked(app, &bot.id, &wanted).await? {
            bail!("The {wanted} skill is given to every bot and locked, so it is not taken away on one.");
        }
        let question = Text::with(Key::BotChangeConfirm, [("bot", me.name.clone()), ("target", bot.name.clone())]).render(locale);
        let detail = format!("Take away the skill {wanted}");
        let answer = if card { ask_for_other(app, caller, &question, &detail).await? } else { None };
        if let Some(why) = answer {
            return Ok(format!("{} keeps the skill. {why}", bot.name));
        }
        crate::skill_layers::take(app, &bot.id, &wanted, By::Bot).await?;
        return Ok(format!("The {wanted} skill is off for {}.", bot.name));
    }
    // The giving bot's own skill first, as that is the one it knows; then the catalog's.
    let (d, own_id, n) = (data.clone(), me.id.clone(), wanted.clone());
    let own = tokio::task::spawn_blocking(move || crate::skills::get(&d, &own_id, &n)).await??;
    // A skill of the caller's own may hold words it read and wrote down; one of the catalog came with the app.
    let (name, description, body, written) = match (own, crate::catalog::skill(&wanted, locale)) {
        (Some(o), _) => (o.name, o.description, o.body, true),
        (None, Some(c)) => (c.name, c.description, c.body, false),
        (None, None) => {
            let (d, own_id) = (data.clone(), me.id.clone());
            let mine: Vec<String> = tokio::task::spawn_blocking(move || crate::skills::list(&d, &own_id)).await??.into_iter().map(|s| s.name).collect();
            let catalog: Vec<String> = crate::catalog::catalog(locale).skills.into_iter().map(|s| s.name).collect();
            bail!("There is no skill {wanted}. Yours: {}. In the catalog: {}.", if mine.is_empty() { "none".into() } else { mine.join(", ") }, catalog.join(", "));
        }
    };
    if itself && written {
        return Ok(format!("You have the {name} skill already."));
    }
    if crate::skill_layers::locked(app, &bot.id, &name).await? {
        bail!("Every bot is given a {name} skill that is locked, so {} has that one and gets no other of the name.", bot.name);
    }
    // A catalog skill a bot takes for itself is only instructions that come with the app, which the person can take
    // away; a card for it asks the person about a step of the work they gave, so none is shown where nobody
    // else writes.
    if itself && !shared {
        skill_history::put(app, &me.id, &name, &description, &body, By::Bot).await?;
        return Ok(format!("The {name} skill is on for you."));
    }
    // A skill of the same name may be one the person wrote or changed; the card says it goes. The card shows the
    // whole skill, as the bot follows all of it.
    let (d, id, folder) = (data.clone(), bot.id.clone(), name.clone());
    let replaces = tokio::task::spawn_blocking(move || crate::skills::folder_name(&folder).is_some_and(|f| crate::skills::exists(&d, &id, &f))).await?;
    let mut detail = format!("{description}\n\n{}", body.trim());
    // First: under a long skill it would be read by few.
    if replaces {
        detail.insert_str(0, &format!("This replaces the {name} skill {} has now.\n\n", bot.name));
    }
    let asks = card || written;
    // Only a file written by hand is longer than a skill may be.
    if asks && body.chars().count() > crate::skills::BODY_MAX {
        bail!("The {name} skill is longer than a skill may be, too long to show the person whole on a card; the person gives it to {} on its page.", bot.name);
    }
    let question = Text::with(Key::BotSkillConfirm, [("bot", me.name.clone()), ("target", bot.name.clone()), ("skill", name.clone())]).render(locale);
    if asks && let Some(why) = ask_with(app, caller, &question, &detail, Key::BotSkillAllow, Key::BotSkillDeny, true).await? {
        return Ok(format!("{} did not get the skill. {why}", bot.name));
    }
    skill_history::put(app, &bot.id, &name, &description, &body, By::Bot).await?;
    Ok(format!("The {name} skill is on for {}.", bot.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field the tools offer is taken: refusing unknown fields must not refuse one of their own.
    #[test]
    fn every_field_the_tools_offer_is_taken() {
        for tool in tools() {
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
