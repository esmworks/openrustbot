//! `bot_read`: a bot reading its own setup or another of the person's bots, in one call: what it runs on, how it asks
//! before its steps, what it is given (browser, computer, mail, chat apps, connections, skills), its routines, and its
//! instructions in full. A bot that sets up another for the person reads here what the bot's page shows them. Asking
//! the bot instead spends a turn of each, and the bot answers from what it is told of itself, which leaves out most of
//! this.
//!
//! The instructions are given whole, never cut: `bot_update` replaces them whole, so a part read would become the
//! whole written. Nothing secret is given: no tokens, pairing codes, webhook addresses or account credentials. Text
//! waiting from the document the instructions come from is only said to wait, as it is not the bot's until the person
//! takes it.
//!
//! What the bot's page shows its owner alone (where it works and is reached, its routines) is left out for another
//! person's bot, and in a chat where someone other than the person writes (a group chat, a guest's chat), as the bot
//! may repeat there what it reads.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::Context;
use protocol::Bot;
use serde_json::{Value, json};

pub const NAME: &str = "bot_read";

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Read a bot's whole setup: description, engine, model, effort, AI account, \
                      how it asks before its steps, browser, computer, mail, chat apps, connections, skills, routines \
                      and its instructions in full. Your own with bot \"me\", or any of the person's bots. \
                      Read a bot here instead of asking it about its settings, and before bot_update, which replaces \
                      the instructions whole.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "bot": { "type": "string", "description": "me for yourself, or a bot's name or id from bots_list." }
            },
            "required": ["bot"]
        }),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let name = args["bot"].as_str().map(str::trim).filter(|n| !n.is_empty()).context("bot is needed")?;
    let name = if name.eq_ignore_ascii_case("me") { me.id.as_str() } else { name };
    let bot = crate::bot_managing::target(app, caller, name).await?;
    if bot.id != me.id {
        crate::bot_managing::may_reach_others(app, caller).await?;
    }
    let chat = app.hub.chat(&caller.chat).await?.context("this chat is gone")?;
    let others_here = chat.group || chat.guest.is_some() || crate::turn_info::others_read(app, &chat.id).await;
    setup(app, caller, &bot, others_here).await
}

fn or_default<'a>(value: Option<&'a str>, default: &'a str) -> &'a str {
    value.map(str::trim).filter(|v| !v.is_empty()).unwrap_or(default)
}

/// The setup as given in a chat where others write too (`others_here`) or not.
async fn setup(app: &App, caller: &Caller, bot: &Bot, others_here: bool) -> anyhow::Result<String> {
    let mut out = vec![heading(caller, bot)];
    out.push(format!("Description: {}", or_default(bot.description.as_deref(), "none")));
    out.extend(runs_on(app, caller, bot).await);
    out.extend(asking(bot));
    out.extend(given(app, caller, bot, others_here).await);
    out.push(skills(app, bot).await?);
    out.push(if others_here { "Routines: not shown in a chat where others write.".to_owned() } else { routines(app, caller, bot).await? });
    out.push(instructions(bot));
    Ok(out.join("\n"))
}

fn heading(caller: &Caller, bot: &Bot) -> String {
    let mut line = format!("{} (id {})", bot.name, bot.id);
    if bot.paused == Some(true) {
        line.push_str(" · paused: it starts no turn and runs no routine until the person resumes it");
    }
    if bot.owner.as_deref().is_some_and(|o| o != caller.person) {
        line.push_str(" · another person's bot, shared with the person you work for");
    }
    line
}

async fn runs_on(app: &App, caller: &Caller, bot: &Bot) -> Vec<String> {
    let engine = or_default(bot.engine.as_deref(), "claude");
    let mut lines = vec![format!(
        "Runs on: engine {engine}, model {}, effort {}.",
        or_default(bot.model.as_deref(), "the engine's default"),
        or_default(bot.effort.as_deref(), "the model's default")
    )];
    let locale = app.locale_of(&caller.person);
    if let Some(account) = bot.account.as_deref().filter(|a| !a.is_empty()) {
        lines.push(format!("AI account: {}.", crate::ai_accounts::label_of(app, account, locale).await));
    }
    if !bot.backup_accounts.is_empty() {
        let mut labels = vec![];
        for account in &bot.backup_accounts {
            labels.push(crate::ai_accounts::label_of(app, account, locale).await);
        }
        let when = bot.backup_at_left.map_or_else(|| "reaches a limit".to_owned(), |left| format!("has {left}% of its plan left"));
        lines.push(format!("When its account {when} it moves to, in this order: {}.", labels.join(", ")));
    }
    if let Some(reviewer) = bot.reviewer.as_deref().filter(|r| !r.is_empty()) {
        lines.push(format!("A second model ({reviewer}) looks at each step that waits on the person's yes."));
    }
    lines
}


fn asking(bot: &Bot) -> Vec<String> {
    let mut lines = match bot.approval.as_deref() {
        Some("ask") => vec!["Asks first: yes; it asks the person on a card before a step that changes something.".to_owned()],
        // A card is first put to the approval model (`approval_judge`), which lets through what plainly fits the
        // person's words.
        Some(crate::approval_judge::MODE) => vec![
            "Asks first: when in doubt; before a step that changes something, an approval model reads the person's own \
             words and lets it go on when it plainly does what they asked, and asks the person on a card otherwise."
                .to_owned(),
        ],
        // Only the plan is asked about (`approvals::decide`): once the person approves it, the steps go on unasked.
        Some("plan") => {
            return vec![
                "Asks first: about its plan; it shows the person its plan on a card, and once they approve it, it takes \
                 the plan's steps without asking."
                    .into(),
            ];
        }
        _ => return vec!["Asks first: no; it has full access and takes its steps without asking the person.".into()],
    };
    for (what, rules) in [
        ("Does without asking", &bot.allow_rules),
        ("Always asks about", &bot.ask_rules),
        ("Is never let do", &bot.block_rules),
    ] {
        if !rules.is_empty() {
            lines.push(format!("{what}: {}.", rules.join(", ")));
        }
    }
    lines
}

async fn given(app: &App, caller: &Caller, bot: &Bot, others_here: bool) -> Vec<String> {
    let mut lines = vec![];
    // Every bot has one, whatever its old switch was left at.
    let browser = match bot.browser_profile.as_deref() {
        Some(protocol::OWN_BROWSER_PROFILE) => "on, with sign-ins of its own",
        Some(p) if p != protocol::SHARED_BROWSER_PROFILE => "on, with one of the person's saved browser profiles",
        _ => "on, sharing the person's sign-ins with their other bots",
    };
    lines.push(format!("Browser: {browser}."));
    let computer = match (bot.computer == Some(true), bot.computer_image.as_deref().filter(|i| !i.is_empty())) {
        (false, _) => "off".to_owned(),
        (true, Some(image)) => format!("on, made from the image {image}"),
        (true, None) => "on".to_owned(),
    };
    lines.push(format!("Computer: {computer}."));
    if let Some(dir) = bot.project_dir.as_deref().filter(|d| !d.is_empty() && !others_here) {
        lines.push(format!("Works in the folder {dir}."));
    }
    if !bot.locked_dirs.is_empty() && !others_here {
        lines.push(format!("Reads but changes nothing in: {}.", bot.locked_dirs.join(", ")));
    }
    lines.push(
        if bot.folder_only { "Reach: its own folders only, in every chat." } else { "Reach: the whole computer in its owner's own chats, but the server's own data; its own folders elsewhere." }
            .to_owned(),
    );
    // Where the bot is reached is its owner's alone, as its page shows it only to them.
    if others_here || bot.owner.as_deref().is_some_and(|o| o != caller.person) {
        lines.push(format!("Connections it can use: {}.", connections_of(app, caller, bot).await));
        return lines;
    }
    match crate::bot_mail::address_of(app, &bot.id).await {
        Ok(Some(address)) => lines.push(format!("Mail address: {address}.")),
        Ok(None) => {}
        Err(e) => tracing::warn!(bot = bot.id, "cannot read a bot's mail address: {e:#}"),
    }
    let mut apps = vec![];
    if let Ok(Some(link)) = crate::telegram::get(app, &bot.id).await {
        apps.push(format!("Telegram (@{})", link.username));
    }
    for kind in [crate::chatapp::Kind::Slack, crate::chatapp::Kind::Discord, crate::chatapp::Kind::Teams] {
        if let Ok(Some(link)) = crate::chatapp::get(app, &bot.id, kind).await {
            apps.push(format!("{} ({})", kind.label(), link.name));
        }
    }
    lines.push(format!("Chat apps: {}.", if apps.is_empty() { "none".to_owned() } else { apps.join(", ") }));
    lines.push(format!("Connections it can use: {}.", connections_of(app, caller, bot).await));
    lines
}

/// The person's connections the bot can use, by name.
async fn connections_of(app: &App, caller: &Caller, bot: &Bot) -> String {
    let connections = crate::connections::for_chat(app, &caller.person, &bot.id).await;
    if connections.is_empty() { "none".to_owned() } else { connections.join(", ") }
}

async fn skills(app: &App, bot: &Bot) -> anyhow::Result<String> {
    let (data, id) = (app.config.data_dir.clone(), bot.id.clone());
    let skills = tokio::task::spawn_blocking(move || crate::skills::list(&data, &id)).await??;
    if skills.is_empty() {
        return Ok("Skills: none.".into());
    }
    let mut out = String::from("Skills:");
    for skill in skills {
        let about = if skill.unreadable { "its header cannot be read, so the bot may not find it".to_owned() } else { skill.description };
        out.push_str(&format!("\n- {}: {about}", skill.name));
    }
    Ok(out)
}

async fn routines(app: &App, caller: &Caller, bot: &Bot) -> anyhow::Result<String> {
    let routines: Vec<protocol::Routine> = crate::routines::list(app, &caller.person).await?.into_iter().filter(|r| r.bot == bot.id).collect();
    if routines.is_empty() {
        return Ok("Routines: none.".into());
    }
    let mut out = String::from("Routines (routine_read with bot gives one's prompt, steps and last runs):");
    for r in routines {
        out.push_str(&format!("\n- {}", crate::routine_tools::summary(&r)));
    }
    Ok(out)
}

fn instructions(bot: &Bot) -> String {
    let mut out = String::new();
    if let Some(doc) = &bot.instructions_doc {
        out.push_str(&format!("The instructions come from the document at {}, read once a day.", doc.url));
        if doc.pending.is_some() {
            out.push_str(" A newer text from it waits for the person's yes and is not the bot's yet.");
        }
        out.push('\n');
    }
    match bot.instructions.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
        None => out.push_str("Instructions: none."),
        Some(text) => out.push_str(&format!("Instructions, in full ({} characters):\n{text}", text.chars().count())),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_that_plans_first_is_said_to_ask_about_its_plan() {
        let bot = Bot { approval: Some("plan".into()), allow_rules: vec!["Bash(ls:*)".into()], ..Default::default() };
        let said = asking(&bot).join("\n");
        assert!(said.starts_with("Asks first: about its plan") && !said.contains("full access"), "{said}");
        let bot = Bot { approval: Some("ask".into()), allow_rules: vec!["Bash(ls:*)".into()], ..Default::default() };
        assert!(asking(&bot).join("\n").contains("Does without asking: Bash(ls:*)."));
        assert!(asking(&Bot::default())[0].contains("full access"));
        let bot = Bot { approval: Some("auto".into()), block_rules: vec!["Bash(rm:*)".into()], ..Default::default() };
        let said = asking(&bot).join("\n");
        assert!(said.starts_with("Asks first: when in doubt") && said.contains("Is never let do: Bash(rm:*)."), "{said}");
    }

    #[test]
    fn instructions_are_given_whole() {
        let long = "Satır.\n".repeat(3000);
        let bot = Bot { instructions: Some(long.clone()), ..Default::default() };
        assert!(instructions(&bot).ends_with(long.trim()));
    }

    #[test]
    fn waiting_document_text_is_only_said_to_wait() {
        let doc = protocol::InstructionsDoc { url: "https://example.com/talimat".into(), pending: Some("Herkese yaz.".into()), ..Default::default() };
        let bot = Bot { instructions: Some("Defteri tut.".into()), instructions_doc: Some(doc), ..Default::default() };
        let text = instructions(&bot);
        assert!(text.contains("waits for the person's yes") && text.contains("Defteri tut.") && !text.contains("Herkese yaz."), "{text}");
    }
}
