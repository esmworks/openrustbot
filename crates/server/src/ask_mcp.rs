//! The person's bots as an MCP server for coding agents on any machine (Claude Code, Codex, Cursor): an agent lists
//! the bots and hands one a job, as a script does through `POST /api/ask/{bot}` (`ask_api`). It is that route in the
//! form those agents take tools in, so an agent the person works with can ask their research or mail bot without a
//! script in between. It is let in by the same keys: an ask key, which opens this and the ask route alone, or what
//! the apps use. What is asked goes to the person's main chat with the bot, where the person sees it, and the bot
//! works as it does there.
//!
//! MCP over Streamable HTTP with JSON answers: `initialize`, `ping`, `tools/list` and `tools/call`; no stream is held
//! open, so a long answer comes back as "still working", and the person reads the rest in the app.

use crate::App;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use protocol::{Ask, MessageStatus, Person};
use serde_json::{Value, json};
use std::sync::Arc;

pub const PATH: &str = "/api/ask-mcp";
/// How long `bot_ask` waits when no wait is given, and the longest, in seconds. Most agents give up on a tool call
/// after a few minutes.
const WAIT: u32 = 120;
const WAIT_MAX: u32 = 600;

pub async fn handle(State(app): State<Arc<App>>, headers: HeaderMap, body: String) -> Response {
    let me = match crate::ask_api::asker(&app, &headers).await {
        Ok(me) => me,
        Err(_) => return (StatusCode::UNAUTHORIZED, "An ask key is needed: Settings › Connection › Ask keys.").into_response(),
    };
    let msg: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(e) => return rpc_error(Value::Null, -32700, &format!("parse error: {e}")),
    };
    if msg.is_array() {
        return rpc_error(Value::Null, -32600, "batches are not supported");
    }
    // A notification or a response from the client needs no answer.
    let Some(id) = msg.get("id").cloned() else { return StatusCode::ACCEPTED.into_response() };
    let Some(method) = msg.get("method").and_then(Value::as_str) else { return StatusCode::ACCEPTED.into_response() };
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "openrustbot-bots", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "The person's OpenRustBot bots. bots_list shows them; bot_ask hands one a job and gives its answer. \
                             A bot does not see your conversation: the message must carry everything it needs.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(&app, &me, name, &args).await {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
            }
        }
        other => return rpc_error(id, -32601, &format!("method not found: {other}")),
    };
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn tools() -> Value {
    json!([
        {
            "name": "bots_list",
            "description": "List the person's bots: each one's name, id and description.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "bot_ask",
            "description": "Give one of the person's bots a job and wait for its answer. The bot does not see this \
                            conversation, so the message carries everything it needs. The person sees the message and \
                            the answer in their chat with the bot. When the bot takes longer than the wait, the answer \
                            stays in that chat.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bot": { "type": "string", "description": "The bot's name or id, from bots_list." },
                    "message": { "type": "string" },
                    "wait_seconds": { "type": "integer", "minimum": 1, "maximum": WAIT_MAX, "description": "How long to wait for the answer (120)." }
                },
                "required": ["bot", "message"],
            },
        },
    ])
}

async fn call(app: &App, me: &Person, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "bots_list" => bots_list(app, me).await,
        "bot_ask" => bot_ask(app, me, args).await,
        other => Err(format!("There is no tool {other}; there are bots_list and bot_ask.")),
    }
}

async fn bots_list(app: &App, me: &Person) -> Result<String, String> {
    let bots = app.hub.bots(&me.id).await.map_err(|e| format!("{e:#}"))?;
    let lines: Vec<String> = bots
        .iter()
        .filter(|b| b.archived != Some(true))
        .map(|b| {
            let first_line = |text: Option<&str>| -> String { text.unwrap_or("").trim().lines().next().unwrap_or("").chars().take(120).collect() };
            // The description only: a bot's instructions are the person's own, and a key left in a script must not show them.
            let about = first_line(b.description.as_deref());
            let paused = if b.paused == Some(true) { " · paused, takes no work" } else { "" };
            if about.is_empty() { format!("- {} (id {}){paused}", b.name, b.id) } else { format!("- {} (id {}){paused}: {about}", b.name, b.id) }
        })
        .collect();
    Ok(if lines.is_empty() { "The person has no bots.".into() } else { lines.join("\n") })
}

async fn bot_ask(app: &App, me: &Person, args: &Value) -> Result<String, String> {
    let named = args.get("bot").and_then(Value::as_str).map(str::trim).filter(|b| !b.is_empty()).ok_or("bot is needed")?;
    let message = args.get("message").and_then(Value::as_str).ok_or("message is needed")?;
    let bots = app.hub.bots(&me.id).await.map_err(|e| format!("{e:#}"))?;
    // An archived bot takes no work, by its id as by its name, as `bots_list` does not show it.
    let open = || bots.iter().filter(|b| b.archived != Some(true));
    let found: Vec<&protocol::Bot> = match open().find(|b| b.id == named) {
        Some(b) => vec![b],
        None => open().filter(|b| b.name.to_lowercase() == named.to_lowercase()).collect(),
    };
    let bot = match found.as_slice() {
        [b] => *b,
        [] => {
            let near = crate::near_names::did_you_mean(named, open().map(|b| b.name.as_str()));
            return Err(format!("There is no bot {named};{near} bots_list shows them."));
        }
        _ => return Err(format!("More than one bot is called {named}; give its id from bots_list.")),
    };
    let wait = args.get("wait_seconds").and_then(Value::as_u64).map_or(WAIT, |w| u32::try_from(w).unwrap_or(WAIT_MAX).clamp(1, WAIT_MAX));
    let ask = Ask { text: message.to_owned(), wait: Some(wait), nonce: None };
    let asked = crate::ask_api::ask_bot(app, me, &bot.id, &ask).await.map_err(|f| f.2.render(app.locale_of(&me.id)))?;
    match (asked.done, asked.status, asked.answer) {
        (true, Some(MessageStatus::Done), Some(answer)) if !answer.trim().is_empty() => Ok(answer),
        (true, Some(MessageStatus::Done), _) => Ok(format!("{} ended its turn without an answer.", bot.name)),
        (true, _, answer) => Err(format!("{}'s turn did not end well: {}", bot.name, answer.filter(|a| !a.trim().is_empty()).unwrap_or_else(|| "it said nothing".into()))),
        (false, _, _) => Ok(format!(
            "{} is still working on it after {wait} seconds. The answer will be in the person's chat with {} in OpenRustBot; ask the person, or ask the bot again later for what it found.",
            bot.name, bot.name
        )),
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })).into_response()
}
