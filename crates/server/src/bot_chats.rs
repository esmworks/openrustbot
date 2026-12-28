//! `bot_chats_read`: a bot reading its own chats with the person, or the person's chats with another of their bots.
//!
//! Every answer stays in the reading bot's context for the rest of its session and is paid for on each later call,
//! so one answer is kept within [`BUDGET`] characters. Nothing is lost by that: what an answer leaves out can be
//! reached again. Each message carries its id; `before` with the oldest one shown reads further back, `chat` keeps to
//! one chat, and `message` with `offset` reads a long message to its end, a part at a time.

use crate::App;
use crate::mcp::Tool;
use crate::tools::iso;
use anyhow::{Context, bail};
use serde_json::{Value, json};

/// The most characters one answer gives.
const BUDGET: usize = 8_000;
/// The most characters of a message shown in a list; `message` reads the rest.
const EXCERPT: usize = 500;
/// The most characters of one message given at once by `message`; `offset` reads on.
const PART: usize = 6_000;
/// Messages listed when the call names no limit; the budget may give fewer.
const DEFAULT_LIMIT: i64 = 20;

pub const NAME: &str = "bot_chats_read";

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Read your own chats with the person you work for, or with bot their chats with another of their \
                      bots, newest last. Read another bot's chats only when the work needs it or the person asks. An \
                      answer is kept short: each message shows its first 500 characters and its message id. To read \
                      further back, call again with before set to the oldest message id shown; chat keeps to one \
                      chat; message with offset reads one message to its end.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "bot": { "type": "string", "description": "Another of the person's bots, by name or id from bots_list; your own chats without it. Its guests' chats and group chats are left out." },
                "chat": { "type": "string", "description": "Only this chat, by the id shown with its title." },
                "before": { "type": "string", "description": "Only messages older than this message id." },
                "message": { "type": "string", "description": "Read this one message whole, a part at a time." },
                "offset": { "type": "integer", "minimum": 0, "description": "With message: the character to read on from (0)." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "At most this many messages (20)." }
            }
        }),
    }
}

/// One message of the bot's chats.
struct Row {
    id: String,
    chat: String,
    title: String,
    who: String,
    text: String,
    at: i64,
}

type Columns = (String, String, String, Option<String>, String, i64);

fn row((id, chat, title, who, text, at): Columns) -> Row {
    Row { id, chat, title, who: who.unwrap_or_else(|| "?".into()), text, at }
}

/// A message sent with an ask key is shown as a script's, not as the person's own words (`asked_words`); its prefix is
/// `ask_api::NONCE_PREFIX`. So is a routine's prompt (`search::BY_ROUTINE`, `search::ROUTINE_MARK`). A test holds this
/// to all three.
const SELECT: &str = "SELECT m.id, c.id, c.title, COALESCE(p.name, b.name)
       || CASE WHEN m.client_nonce LIKE 'ask:%' THEN ' (sent with an ask key by a script, not typed by them)'
            WHEN (m.author_kind = 'person' AND EXISTS (SELECT 1 FROM routine_runs r WHERE r.id = substr(m.client_nonce, 1, 36)))
            THEN ' (the prompt of a routine, not typed by them now)' ELSE '' END,
       m.text, m.created_at
     FROM messages m JOIN chats c ON c.id = m.chat
     LEFT JOIN people p ON m.author_kind = 'person' AND p.id = m.author_id
     LEFT JOIN bots b ON m.author_kind = 'bot' AND b.id = m.author_id
     WHERE c.owner = ? AND c.bot = ?";

/// Left out when a bot reads another bot's chats: a guest's chat on a chat app (or a thread of one), where someone other
/// than the person writes, and a group chat, whose row names its first bot only and holds other people's words.
const NOT_GUESTS_OR_GROUPS: &str =
    " AND c.group_chat = 0 AND NOT EXISTS (SELECT 1 FROM guest_chats g WHERE g.chat IN (c.id, c.thread_of))";

/// Which of a bot's chats a read takes in.
#[derive(Clone, Copy)]
pub enum Reader {
    /// The bot itself: all its chats with the person.
    Itself,
    /// Another of the person's bots: their chats with it, but guests' and group chats.
    Other,
}

impl Reader {
    fn filter(self) -> &'static str {
        match self {
            Reader::Itself => "",
            Reader::Other => NOT_GUESTS_OR_GROUPS,
        }
    }
}

/// The `bot_chats_read` tool: the calling bot's own chats with the person, or those of the bot it names.
pub(crate) async fn read_tool(app: &App, caller: &crate::mcp::Caller, args: &Value) -> anyhow::Result<String> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    let named = args["bot"].as_str().map(str::trim).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("me"));
    // The name is looked up before it is taken for this bot's own, so a bot of the same name is told apart by its id.
    let other = match named {
        Some(name) => Some(crate::bot_managing::target(app, caller, name).await?).filter(|b| b.id != me.id),
        None => None,
    };
    let Some(other) = other else {
        // Others read what comes of this turn, so it stays with what was said here.
        if crate::turn_info::others_read(app, &caller.chat).await {
            let elsewhere = match args["message"].as_str() {
                Some(id) => app.hub.message(id).await?.is_none_or(|m| m.chat != caller.chat),
                None => args["chat"].as_str().is_some_and(|c| c != caller.chat),
            };
            if elsewhere {
                bail!("The person shares this chat, or the one this work came from, with others, so only this chat is read here.");
            }
            let mut here = args.clone();
            if args["message"].is_null()
                && let Some(fields) = here.as_object_mut()
            {
                fields.insert("chat".into(), json!(caller.chat));
            }
            return read(app, caller, &me, Reader::Itself, &here).await;
        }
        return read(app, caller, &me, Reader::Itself, args).await;
    };
    // Any bot reads the person's chats with their other bots: they are the person's chats, and a bot that looks over
    // or takes up another one's work needs what was said there. Where someone other than the person writes, and for a
    // bot another person shared, they stay out of reach, as for changing a bot; guests' and group chats stay out too.
    crate::bot_managing::may_reach_others(app, caller).await?;
    if other.owner.as_deref().is_some_and(|o| o != caller.person) {
        bail!("{} is another person's bot, shared with the person you work for; its chats are read in it alone.", other.name);
    }
    read(app, caller, &other, Reader::Other, args).await
}

/// Reads `bot`'s chats with the caller's person as `args` asks; it was checked that the caller may.
async fn read(app: &App, caller: &crate::mcp::Caller, bot: &protocol::Bot, reader: Reader, args: &Value) -> anyhow::Result<String> {
    let owner = caller.person.as_str();
    let text = |key: &str| args[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    let offset = match &args["offset"] {
        Value::Null => None,
        v => Some(usize::try_from(v.as_u64().context("offset is a whole number from 0")?)?),
    };
    if let Some(id) = text("message") {
        if text("before").is_some() || text("chat").is_some() {
            bail!("message reads one message; before and chat are for lists.");
        }
        return read_message(app, owner, bot, reader, id, offset.unwrap_or(0)).await;
    }
    if offset.is_some() {
        bail!("offset goes with message.");
    }
    let limit = args["limit"].as_i64().unwrap_or(DEFAULT_LIMIT).clamp(1, 50);
    let listed = list(app, owner, bot, reader, text("chat"), text("before"), limit).await?;
    // Only the newest messages say how a chat stands now.
    let running = if text("before").is_none() { still_running(app, caller, bot, reader, text("chat")).await? } else { vec![] };
    let notes = running.iter().map(|(id, title)| {
        format!("\n\n{} is working in chat \"{title}\" ({id}) now: its answer is not all here yet, so do not take that work for stopped or lost.", bot.name)
    });
    Ok(listed + &notes.collect::<String>())
}

/// The most chats told of as running; a bot rarely works in more at once.
const RUNNING_MAX: usize = 5;

/// `bot`'s chats a turn runs in now, by id and title, but the one the call came from; only `chat` when one is read.
async fn still_running(app: &App, caller: &crate::mcp::Caller, bot: &protocol::Bot, reader: Reader, chat: Option<&str>) -> anyhow::Result<Vec<(String, String)>> {
    let chats = app.hub.running_chats(&bot.id).await;
    let sql = format!("SELECT c.id, c.title FROM chats c WHERE c.owner = ? AND c.bot = ? AND c.id <> ? AND (? IS NULL OR c.id = ?) AND c.id IN (SELECT value FROM json_each(?)){} ORDER BY c.id LIMIT ?", reader.filter());
    let rows = sqlx::query_as(&sql)
        .bind(&caller.person)
        .bind(&bot.id)
        .bind(&caller.chat)
        .bind(chat)
        .bind(chat)
        .bind(serde_json::to_string(&chats)?)
        .bind(i64::try_from(RUNNING_MAX)?)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(rows)
}

async fn list(
    app: &App,
    owner: &str,
    bot: &protocol::Bot,
    reader: Reader,
    chat: Option<&str>,
    before: Option<&str>,
    limit: i64,
) -> anyhow::Result<String> {
    let kept = reader.filter();
    if let Some(chat) = chat {
        let known: Option<String> = sqlx::query_scalar(&format!("SELECT c.id FROM chats c WHERE c.id = ? AND c.owner = ? AND c.bot = ?{kept}"))
            .bind(chat)
            .bind(owner)
            .bind(&bot.id)
            .fetch_optional(&app.hub.read)
            .await?;
        if known.is_none() {
            bail!("{} has no chat {chat}.", bot.name);
        }
    }
    let after = match before {
        Some(id) => Some(find(app, owner, bot, reader, id).await?),
        None => None,
    };
    let sql = format!(
        "{SELECT}{kept} AND m.text <> '' AND (? IS NULL OR c.id = ?)
         AND (? IS NULL OR m.created_at < ? OR (m.created_at = ? AND m.id < ?))
         ORDER BY m.created_at DESC, m.id DESC LIMIT ?"
    );
    let (at, id) = after.as_ref().map(|r| (Some(r.at), Some(r.id.as_str()))).unwrap_or((None, None));
    let rows: Vec<Columns> = sqlx::query_as(&sql)
        .bind(owner)
        .bind(&bot.id)
        .bind(chat)
        .bind(chat)
        .bind(at)
        .bind(at)
        .bind(at)
        .bind(id)
        // One more than shown, to know whether older ones are left.
        .bind(limit + 1)
        .fetch_all(&app.hub.read)
        .await?;
    let mut newest_first: Vec<Row> = rows.into_iter().map(row).collect();
    if newest_first.is_empty() {
        return Ok(match (before, chat) {
            (Some(_), _) => "No older messages.".into(),
            (None, Some(_)) => "That chat has no messages yet.".into(),
            (None, None) => format!("{} has no messages yet.", bot.name),
        });
    }
    let mut older = i64::try_from(newest_first.len()).unwrap_or(i64::MAX) > limit;
    newest_first.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    loop {
        let shown = render(&newest_first);
        if shown.chars().count() <= BUDGET || newest_first.len() == 1 {
            return Ok(match (older, newest_first.last()) {
                (true, Some(oldest)) => format!("{shown}\n\nOlder messages: before \"{}\".", oldest.id),
                _ => shown,
            });
        }
        newest_first.pop();
        older = true;
    }
}

/// The messages oldest first, under a line naming each chat where it starts.
fn render(newest_first: &[Row]) -> String {
    let mut out = String::new();
    let mut chat = None;
    for r in newest_first.iter().rev() {
        if chat != Some(&r.chat) {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&format!("Chat \"{}\" ({})", r.title, r.chat));
            chat = Some(&r.chat);
        }
        let total = r.text.chars().count();
        let shown: String = r.text.chars().take(EXCERPT).collect();
        out.push_str(&format!("\n\n[{} · {} · {}]\n{shown}", r.who, iso(r.at), r.id));
        if total > EXCERPT {
            out.push_str(&format!("\n… {EXCERPT} of {total} characters; message \"{}\" with offset {EXCERPT} reads on.", r.id));
        }
    }
    out
}

async fn find(app: &App, owner: &str, bot: &protocol::Bot, reader: Reader, id: &str) -> anyhow::Result<Row> {
    let found: Option<Columns> = sqlx::query_as(&format!("{SELECT}{} AND m.id = ?", reader.filter()))
        .bind(owner)
        .bind(&bot.id)
        .bind(id)
        .fetch_optional(&app.hub.read)
        .await?;
    found.map(row).with_context(|| format!("{} has no message {id}; use a message id shown by this tool.", bot.name))
}

async fn read_message(app: &App, owner: &str, bot: &protocol::Bot, reader: Reader, id: &str, offset: usize) -> anyhow::Result<String> {
    let r = find(app, owner, bot, reader, id).await?;
    let total = r.text.chars().count();
    if offset > total {
        bail!("The message has {total} characters; offset is past its end.");
    }
    let part: String = r.text.chars().skip(offset).take(PART).collect();
    let end = offset + part.chars().count();
    let mut out = format!("Chat \"{}\" ({})\n\n[{} · {} · {}]\n{part}", r.title, r.chat, r.who, iso(r.at), r.id);
    if offset > 0 || end < total {
        out.push_str(&format!("\n… characters {offset}–{end} of {total}"));
        if end < total {
            out.push_str(&format!("; offset {end} reads on"));
        }
        out.push('.');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// The query that marks a script's and a routine's words is written out as text: it must name the prefix the ask
    /// route gives them, and find and mark a routine's prompt as the search does.
    #[test]
    fn the_query_names_the_ask_routes_prefix_and_a_routines_prompt() {
        assert!(super::SELECT.contains(&format!("LIKE '{}%'", crate::ask_api::NONCE_PREFIX)));
        assert!(super::SELECT.contains(&format!("WHEN {}", crate::search::BY_ROUTINE)));
        assert!(super::SELECT.contains(&format!("THEN '{}'", crate::search::ROUTINE_MARK)));
    }
}
