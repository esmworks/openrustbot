//! A bot setting up new bots for the person it works for: every bot it means to make, with its skills and routines, is
//! shown on one card, and nothing is made before the person presses yes there. What is made is held to what the person
//! could make by hand: the same checks as the app's own form, and routines that start switched off.

use crate::App;
use crate::cards::{self, Confirmed};
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde::Deserialize;
use serde_json::{Value, json};

/// At most this many bots on one card, so the person can read it whole.
const MOST: usize = 6;

/// How much of each bot's instructions the card shows.
const INSTRUCTIONS_SHOWN: usize = 120;

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "bots_create",
        description: "Set up new bots for the person you work for. When you ask before your steps, every bot you list \
                      is shown on one card, and none is made unless the person presses yes there. Give each bot a name, one line on what it \
                      does, and instructions that work with no memory of this chat. Skills are catalog skill names \
                      (`skills`) or new ones written out (`new_skills`); routines start switched off, for the person \
                      to turn on.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "bots": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MOST,
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "description": { "type": "string", "description": "One line on what the bot does." },
                            "instructions": { "type": "string" },
                            "skills": { "type": "array", "items": { "type": "string" }, "description": "Names of catalog skills." },
                            "new_skills": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "name": { "type": "string", "description": "Lowercase letters and digits joined by hyphens." },
                                        "description": { "type": "string", "description": "When to use it, in one line." },
                                        "body": { "type": "string", "description": "The steps." }
                                    },
                                    "required": ["name", "description", "body"]
                                }
                            },
                            "routines": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "name": { "type": "string" },
                                        "prompt": { "type": "string", "description": "What to do on each run; it stands on its own." },
                                        "schedule": { "type": "object", "description": "As routine_create takes it." }
                                    },
                                    "required": ["name", "prompt", "schedule"]
                                }
                            }
                        },
                        "required": ["name", "description", "instructions"]
                    }
                },
                "timezone": { "type": "string", "description": "The person's IANA time zone for the routines, like Europe/Istanbul. When left out: the zone of your own routines, else UTC." }
            },
            "required": ["bots"]
        }),
    }]
}

pub fn is_tool(name: &str) -> bool {
    name == "bots_create"
}

#[derive(Deserialize)]
struct Plan {
    bots: Vec<NewBot>,
    #[serde(default)]
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct NewBot {
    name: String,
    description: String,
    instructions: String,
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    new_skills: Vec<NewSkill>,
    #[serde(default)]
    routines: Vec<NewRoutine>,
}

#[derive(Deserialize)]
struct NewSkill {
    name: String,
    description: String,
    body: String,
}

#[derive(Deserialize)]
struct NewRoutine {
    name: String,
    prompt: String,
    schedule: protocol::Schedule,
}

/// A skill as it will be written into a bot's folder.
struct Written {
    name: String,
    description: String,
    body: String,
}

pub async fn call(app: &App, caller: &Caller, _name: &str, args: &Value) -> anyhow::Result<String> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    crate::bot_managing::may_reach_others(app, caller).await?;
    let plan: Plan = serde_json::from_value(args.clone()).map_err(|e| anyhow::anyhow!("The bots are not given as the tool asks: {e}"))?;
    if plan.bots.is_empty() || plan.bots.len() > MOST {
        bail!("Give between 1 and {MOST} bots.");
    }
    let locale = app.locale_of(&caller.person);
    let say = |t: Text| anyhow::anyhow!(t.render(locale));
    let timezone = match plan.timezone.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(tz) => tz.to_owned(),
        None => match crate::routines::list(app, &caller.person).await?.into_iter().rev().find(|r| r.bot == caller.bot) {
            Some(r) => r.timezone,
            None => crate::usage::zone_name(app).await,
        },
    };
    crate::schedule::time_zone(&timezone).map_err(say)?;

    // Everything is checked before the card, so a yes is never followed by half a set.
    let mut skills: Vec<Vec<Written>> = vec![];
    for bot in &plan.bots {
        if bot.name.trim().is_empty() || bot.instructions.trim().is_empty() {
            bail!("Every bot needs a name and instructions.");
        }
        // The same checks the bot is made with after the yes, so none of them can stop the set halfway.
        let refused = |f: crate::api::Failure| anyhow::anyhow!("{}: {}", bot.name.trim(), f.2.render(locale));
        crate::api::name(&bot.name, Key::BotNameLength, 80).map_err(refused)?;
        let (description, instructions) = (Some(bot.description.trim().to_owned()), Some(bot.instructions.trim().to_owned()));
        crate::api::check_bot_fields(&None, &None, &description, &instructions, &None).map_err(refused)?;
        let mut given = vec![];
        for name in &bot.skills {
            let s = crate::catalog::skill(name, locale).with_context(|| format!("There is no catalog skill {name}."))?;
            given.push(Written { name: s.name, description: s.description, body: s.body });
        }
        for s in &bot.new_skills {
            let description = crate::skills::check(&s.name, &s.description, &s.body).map_err(say)?;
            given.push(Written { name: s.name.clone(), description, body: s.body.trim().to_owned() });
        }
        for r in &bot.routines {
            crate::routines::checked_name(&r.name)?;
            crate::schedule::check(&r.schedule).map_err(say)?;
            crate::routines::checked_prompt(&r.prompt)?;
        }
        skills.push(given);
    }

    let detail = plan
        .bots
        .iter()
        .zip(&skills)
        .map(|(b, given)| {
            let mut lines = vec![format!("• {} — {}", b.name.trim(), b.description.trim())];
            // What the bot will do is in its instructions, so the person sees at least how they begin.
            let instructions = b.instructions.trim();
            let start: String = instructions.chars().take(INSTRUCTIONS_SHOWN).collect();
            let more = if instructions.chars().count() > INSTRUCTIONS_SHOWN { "…" } else { "" };
            lines.push(format!("  Instructions: {}{more}", start.replace('\n', " ")));
            if !given.is_empty() {
                lines.push(format!("  Skills: {}", given.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")));
            }
            for r in &b.routines {
                lines.push(format!("  Routine, switched off: {} ({})", r.name.trim(), crate::schedule::describe(&r.schedule)));
            }
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    // The card cuts a longer detail, and the person must not approve bots they could not read.
    if detail.chars().count() > cards::DETAIL_MAX {
        bail!("These bots do not fit on one card for the person to read; set up fewer at once, or give shorter descriptions.");
    }
    let question = Text::with(Key::BotsCreateConfirm, [("bot", me.name.clone())]).render(locale);
    // Outside the person's own turn the card shows whatever the bot's mode: new bots are the person's, not the bot's.
    let (yes, no) = (Key::BotsCreateAllow.into(), Key::BotsCreateDeny.into());
    let answer = if cards::person_here(app, caller).await {
        cards::confirm(app, caller, &question, &detail, yes, no).await?
    } else {
        cards::confirm_always(app, caller, &question, &detail, yes, no).await?
    };
    let why = match answer {
        Confirmed::Yes => None,
        Confirmed::No => Some("The person did not allow it.".to_owned()),
        Confirmed::Expired => Some("Nobody answered the card in time.".to_owned()),
        Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing yes: {w:?}. Call again for a new card if they want them.")),
    };
    if let Some(why) = why {
        return Ok(format!("No bot was set up. {why}"));
    }

    let person = app.hub.person(&caller.person).await?.context("the person is gone")?;
    let mut made = vec![];
    for (b, given) in plan.bots.into_iter().zip(skills) {
        let new = protocol::CreateBot {
            name: b.name.trim().to_owned(),
            description: Some(b.description.trim().to_owned()),
            instructions: Some(b.instructions.trim().to_owned()),
            ..Default::default()
        };
        let created = crate::api::make_bot(app, &person, new).await.map_err(|f| anyhow::anyhow!("{} was not set up: {}", b.name.trim(), f.2.render(locale)))?;
        let bot = created.bot;
        for s in given {
            let (data, id) = (app.config.data_dir.clone(), bot.id.clone());
            tokio::task::spawn_blocking(move || crate::skills::put(&data, &id, &s.name, &s.description, &s.body)).await??;
        }
        for r in b.routines {
            let new = protocol::NewRoutine {
                name: r.name,
                prompt: r.prompt,
                schedule: r.schedule,
                timezone: timezone.clone(),
                enabled: Some(false),
                steps: None,
                settings: None,
                layout: None,
                notes: None,
            };
            let routine = crate::routines::create(app, &caller.person, &bot, &new).await?;
            crate::access_log::routine(app, crate::access_log::person(app, &caller.person).await.as_ref(), &routine, None, false).await;
        }
        made.push(format!("- {} (id {})", bot.name, bot.id));
    }
    Ok(format!("Set up:\n{}\nTheir routines are switched off; the person turns them on.", made.join("\n")))
}
