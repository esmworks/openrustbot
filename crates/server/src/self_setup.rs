//! A bot made with only a name and a face sets itself up. Its first turn starts on its own: it greets the person,
//! asks what it is for, and writes its own description and instructions from the answers, so a person makes a bot
//! by talking to it rather than by writing its instructions. It may write them only while it has none and only in
//! its owner's chat, so nothing it reads afterwards can rewrite what it was told.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use serde::Deserialize;
use serde_json::{Value, json};

pub const NAME: &str = "set_up_self";

/// How long the instructions it writes may be: as long as a person's would be on the bot's page.
const MOST_INSTRUCTIONS: usize = protocol::INSTRUCTIONS_MAX;
/// How long its one line on what it does may be.
const MOST_DESCRIPTION: usize = 300;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Save who you are, once you have learned it from the person: a one-line description of what you \
                      do and the instructions you will follow from now on. Write the instructions to yourself, in the \
                      person's language, so that they work with no memory of this chat: what you are for, whom you \
                      work for, what you do on your own and what you ask about first, and how you write. Offered only \
                      while you have no instructions; the person can change them on your page afterwards.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "description": { "type": "string", "description": "One line on what you do, in the person's language." },
                "instructions": { "type": "string" }
            },
            "required": ["description", "instructions"]
        }),
    }
}

/// Whether the caller may set itself up: a bot without instructions, in its owner's own chat with it (not a routine's,
/// a task's or a group's, where others' words come in).
pub async fn offered(app: &App, caller: &Caller) -> bool {
    let unset = matches!(app.hub.bot(&caller.bot).await, Ok(Some((owner, bot)))
        if owner == caller.person && bot.instructions.as_deref().is_none_or(|i| i.trim().is_empty()));
    unset && app.hub.main_chat(&caller.person, &caller.bot).await.ok().flatten().as_deref() == Some(caller.chat.as_str())
}

#[derive(Deserialize)]
struct Given {
    description: String,
    instructions: String,
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    if !offered(app, caller).await {
        bail!("you have instructions already; the person changes them on your page");
    }
    // What it is told comes from the person, in a turn their own words started, never from what a run brought in.
    if !crate::cards::person_here(app, caller).await || crate::routine_outside::holds(app, &caller.chat).await {
        bail!("you set yourself up only in a turn the person's own message started; ask them in the chat");
    }
    let given: Given = serde_json::from_value(args.clone()).context("description and instructions are needed")?;
    let (description, instructions) = (given.description.trim(), given.instructions.trim());
    if instructions.is_empty() || description.is_empty() {
        bail!("neither the description nor the instructions may be empty");
    }
    if instructions.chars().count() > MOST_INSTRUCTIONS {
        bail!("the instructions run past {MOST_INSTRUCTIONS} characters; write them shorter");
    }
    // One line, as the bot's page and its list show it.
    let description: String = description.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MOST_DESCRIPTION).collect();
    let change = protocol::UpdateBot {
        description: Some(description),
        instructions: Some(instructions.to_owned()),
        ..Default::default()
    };
    app.hub.update_bot(&caller.bot, &change).await?;
    // The agent takes the instructions when it is next started, once this turn ends.
    for chat in app.hub.bot_chats(&caller.bot).await? {
        if let Some(row) = app.hub.chat(&chat).await? {
            app.runners.reload(&row).await;
        }
    }
    Ok("Saved. They take effect from the next message; tell the person in a sentence what you will do, that they can \
        change it on your page, and offer a first thing to do."
        .into())
}

/// Starts the first turn of a bot just made with nothing but a name and a face. Nothing is saved as the person's
/// message: the bot speaks first.
pub async fn start(app: &App, chat: &str, bot: &str, person: &str, language: &str) -> anyhow::Result<()> {
    let Some(row) = app.hub.chat(chat).await? else { return Ok(()) };
    let name = app.hub.person(person).await?.map(|p| p.name).unwrap_or_default();
    app.runners.send(&row, crate::runner::Command::Message(prompt(bot, &name, language))).await;
    Ok(())
}

fn prompt(bot: &str, person: &str, language: &str) -> String {
    let person = if person.trim().is_empty() { "the person".to_owned() } else { person.trim().to_owned() };
    format!(
        "[Not written by the person: OpenRustBot starts this turn because {person} has just made you, named {bot}, with no \
         instructions yet. They do not see this message; do not mention it. Set yourself up now by talking with them. \
         Write in {language}, unless they write to you in another language; then write in theirs.]\n\n\
         1. Greet {person} in one or two short sentences: say you are {bot}, their new assistant, ready to learn what \
         they do and take work off their hands. No list of what you can do.\n\
         2. Ask with ask_user what they want to use you first for. Give four or five options drawn from what you know \
         of them (search memory first: their work, companies, projects, the other bots they have), plus one for \
         just trying you out, and set multiple, as most people want help with more than one thing; the person can \
         always write something else.\n\
         3. From the answer, ask at most three short follow-up questions with ask_user, one at a time, only about what \
         changes how you work: the details of the job, what you may do on your own and what you ask about first, and \
         how you should write. Offer options wherever the answers are guessable, and set multiple whenever they do \
         not exclude each other (which tasks, which topics, which days). If they only want to try you out, skip \
         this.\n\
         4. Call {tool} with a one-line description and your instructions, written to yourself so that they work \
         with no memory of this chat. Keep what you learned about the person (not about the job) with memory_write.\n\
         5. Tell them in one or two sentences what you will do from now on, that they can change it on your page, and \
         suggest one first thing to do.\n\n\
         Keep every message short. If they write something else instead of answering, follow them, and set yourself \
         up once you know enough.",
        tool = NAME,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_names_the_bot_the_person_and_the_language_and_says_the_person_did_not_write_it() {
        let p = prompt("Deneme", "Erhan", "Turkish");
        assert!(p.starts_with("[Not written by the person"));
        assert!(p.contains("named Deneme") && p.contains("Greet Erhan") && p.contains("in Turkish") && p.contains(NAME));
        assert!(prompt("Deneme", " ", "English").contains("Greet the person"));
        // A question whose answers can all be true lets the person pick several.
        assert!(p.contains("set multiple"));
    }
}
