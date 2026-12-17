//! How a person wants their bots to talk, kept per person (`people.talk_style`): in everyday words, leading with what
//! happened and what they need to do, or plainly technical. Someone who is not technical asked a bot about a failed
//! step and got a file path, a command and an exit code. The person sets it by telling any bot ("talk more simply"),
//! which keeps it with `talk_style`; it holds for all their bots from their next chat turn, as it goes with the turns
//! beside their notes (`turn_context`), which a running agent reads without starting again. Unset, bots talk as they
//! always did. Only the person sets it: not someone else in a group or guest chat, and not words the bot read from
//! outside (`outside_read`), which may be written to steer it.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::bail;
use serde_json::{Value, json};

pub const NAME: &str = "talk_style";

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Keep how the person you work for wants their bots to talk, when they ask for it (\"talk more simply\", \
                      \"no jargon\", \"you can be technical with me\"): simple (everyday words, what happened and what they \
                      need to do first, no tool names, paths, commands or codes unless asked), technical (name those \
                      plainly), or default (as bots talk without it). It holds for all their bots. Do not set it on your \
                      own guess.",
        input_schema: json!({
            "type": "object",
            "properties": { "style": { "type": "string", "enum": ["simple", "technical", "default"] } },
            "required": ["style"]
        }),
    }
}

/// `talk_style`: keeps the caller's person's style.
pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let style = match args.get("style").and_then(Value::as_str) {
        Some("simple") => "simple",
        Some("technical") => "technical",
        Some("default") => "",
        _ => bail!("style is simple, technical or default."),
    };
    let chat = app.hub.chat(&caller.chat).await?;
    if chat.as_ref().is_none_or(|c| c.group || c.guest.is_some()) {
        bail!("Only the person you work for sets how their bots talk, in a chat of their own; it is not set here.");
    }
    if crate::outside_read::read_outside(app, &caller.chat).await {
        bail!(
            "This turn read something from outside the chat, so how the person's bots talk is not changed from it. If the \
             person asked for it, say so and they set it with their next message."
        );
    }
    sqlx::query("UPDATE people SET talk_style = ? WHERE id = ?").bind(style).bind(&caller.person).execute(&mut *app.hub.writer().await).await?;
    Ok("Kept. It holds for all their bots from their next message; answer this one as they asked already.".into())
}

/// The line the person's style adds to a bot's instructions in their own chats; none when unset.
pub async fn rule(app: &App, person: &str) -> Option<String> {
    let style: String = sqlx::query_scalar("SELECT talk_style FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await.ok().flatten()?;
    match style.as_str() {
        "simple" => Some(
            "The person you work for asked for everyday words: say first what happened and what they need to do, if \
             anything, in plain sentences. Leave out tool names, file paths, commands, hashes and error codes unless they \
             ask for them."
                .to_owned(),
        ),
        "technical" => Some("The person you work for is technical: name tools, paths, commands and errors plainly when they help.".to_owned()),
        _ => None,
    }
}
