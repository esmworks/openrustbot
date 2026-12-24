//! `search_chats`: a bot looking through what it and the person said before. Asked "what did we decide this
//! morning", a bot that searched with words the person did not use found nothing when every word had to appear, and
//! told the person it had missed it. So when no message holds every word, those holding some of them are given, said
//! as such; `hours` keeps to the latest ones, as "this morning" or "yesterday" ask; and `all_bots` reaches the person's
//! own chats with their other bots, where a matter may have been talked over first. The steps taken there are looked
//! through too (`step_search`), after what was said.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::Context;
use serde_json::{Value, json};

/// The most characters of a message shown; `bot_chats_read` reads the rest.
const EXCERPT: usize = 500;

pub const NAME: &str = "search_chats";

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Search the saved messages of your chats with the person you work for, and the steps you took in \
                      them (the tool, what it was for, why it failed). Messages holding every word come first; when none does, those holding some of the words, or longer words they begin, are \
                      given. Turkish letters match their plain forms (ı/i, ş/s). Returns the best matches with the chat \
                      title, time and message id; bot_chats_read with message reads one whole (with bot too when it was \
                      said with another bot). Search here before you tell the person you do not know, missed or were not told \
                      something: try other words, hours for a time (this morning: 12) and all_bots before saying so.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Words to find." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "At most this many (10)." },
                "hours": { "type": "integer", "minimum": 1, "maximum": 8760, "description": "Only messages of the last this many hours." },
                "all_bots": { "type": "boolean", "description": "Also the person's own chats with their other bots (false)." }
            },
            "required": ["query"]
        }),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let query = args["query"].as_str().context("query is needed")?;
    let limit = args["limit"].as_i64().unwrap_or(10).clamp(1, 50);
    let since = args["hours"].as_i64().map(|h| crate::now_ms() - h.clamp(1, 8760) * 3_600_000).unwrap_or(0);
    // What the person said in their other chats is not for those they share this one with.
    let chat = crate::turn_info::others_read(app, &caller.chat).await.then_some(caller.chat.as_str());
    let bot = (chat.is_some() || !args["all_bots"].as_bool().unwrap_or(false)).then_some(caller.bot.as_str());
    let find = crate::search::Find { bot, person: &caller.person, since, limit, chat };
    let mut hits = crate::search::in_bot_chats(&app.hub.read, query, &find, false).await?;
    let mut steps = crate::step_search::told(app, query, &find, false).await?;
    // The steps found that hold every word stand before messages that hold only some of them.
    let mut out = String::new();
    if hits.is_empty() {
        hits = crate::search::in_bot_chats(&app.hub.read, query, &find, true).await?;
        if steps.is_empty() {
            steps = crate::step_search::told(app, query, &find, true).await?;
        } else {
            out = std::mem::take(&mut steps);
        }
        if !hits.is_empty() || !steps.is_empty() {
            out.push_str("No message holds every word; these hold some of them.\n\n");
        }
    }
    if out.is_empty() && hits.is_empty() && steps.is_empty() {
        return Ok("No messages match. Try other words, a longer time or all_bots before saying it was not said.".into());
    }
    for h in hits {
        let total = h.text.chars().count();
        let text: String = h.text.chars().take(EXCERPT).collect();
        let with = h.bot_name.map(|b| format!(" · with {b}")).unwrap_or_default();
        let mark = if h.by_routine { crate::search::ROUTINE_MARK } else { "" };
        out.push_str(&format!("[{}{with} · {}{mark} · {} · {}]\n{text}\n", h.chat_title, h.author_kind, crate::tools::iso(h.created_at), h.id));
        if total > EXCERPT {
            out.push_str(&format!("… {EXCERPT} of {total} characters; bot_chats_read with message \"{}\" and offset {EXCERPT} reads on.\n", h.id));
        }
        out.push('\n');
    }
    out.push_str(&steps);
    Ok(out.trim_end().to_owned())
}
