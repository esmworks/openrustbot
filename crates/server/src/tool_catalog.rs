//! A connection with many tools, given to an agent as three: one that finds tools by words, one that shows a tool's
//! arguments, and one that runs it. Every tool's name, description and schema in each request cost an agent's model
//! more than the work itself once a connection has tens of tools; Claude finds MCP tools on its own when it needs
//! them, the other engines take the whole list into every request.
//!
//! The tools stay the connection's own: a call by a tool's real name goes on as before, and `run_tool` calls it by
//! that name. The bot's gate sees a `run_tool` request as the tool it runs ([`seen_through`]), so what the person
//! allowed, asks for and sees is the same.

use serde_json::{Value, json};

use crate::App;
use crate::mcp::Caller;

/// Past this many tools, a connection is given as the three.
pub const OVER: usize = 30;
/// The most tools one search names.
const FOUND_MAX: usize = 15;
/// What a tool's description is cut to in a search's list.
const LINE_MAX: usize = 160;

pub const FIND: &str = "find_tool";
pub const DESCRIBE: &str = "describe_tool";
pub const RUN: &str = "run_tool";

/// Whether the bot's engine is given a connection of `count` tools as the three.
pub async fn compact(app: &App, caller: &Caller, count: usize) -> bool {
    if count <= OVER {
        return false;
    }
    match app.hub.bot(&caller.bot).await {
        // The script engine calls no tools.
        Ok(Some((_, bot))) => bot.engine.as_deref().is_some_and(|e| e != "claude" && e != "script"),
        _ => false,
    }
}

/// The three tools for a connection of `count` tools.
pub fn three(connection: &str, count: usize) -> Vec<Value> {
    vec![
        json!({
            "name": FIND,
            "description": format!(
                "The connection {connection} has {count} tools. Finds those whose name or description holds the words, \
                 with one line on each; no words lists every name. Then describe_tool shows one's arguments and run_tool runs it."
            ),
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string", "description": "Words to look for, such as \"invoice create\"." } } }
        }),
        json!({
            "name": DESCRIBE,
            "description": format!("A tool of the connection {connection} in full: what it does and the arguments it takes, as a JSON schema."),
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] }
        }),
        json!({
            "name": RUN,
            "description": format!("Runs a tool of the connection {connection} by its name, with the arguments describe_tool showed."),
            // The arguments as JSON text: every model's tool calls take a string, not all an object of no set fields.
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "arguments": { "type": "string", "description": "The tool's arguments as a JSON object, such as {\"id\": 3}." }
                },
                "required": ["name"]
            }
        }),
    ]
}

fn text(t: String) -> Value {
    json!({ "content": [{ "type": "text", "text": t }] })
}

fn field<'a>(tool: &'a Value, name: &str) -> &'a str {
    tool.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// The tools whose name or description holds every word of `query`, best first: a name that holds a word counts more.
pub fn found(tools: &[Value], query: &str) -> String {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut scored: Vec<(usize, &Value)> = tools
        .iter()
        .filter_map(|t| {
            let (name, about) = (field(t, "name").to_lowercase(), field(t, "description").to_lowercase());
            let mut score = 0;
            for w in &words {
                score += match (name.contains(w.as_str()), about.contains(w.as_str())) {
                    (true, _) => 2,
                    (false, true) => 1,
                    (false, false) => return None,
                };
            }
            Some((score, t))
        })
        .collect();
    if words.is_empty() {
        let names: Vec<&str> = tools.iter().map(|t| field(t, "name")).collect();
        return format!("{} tools: {}", names.len(), names.join(", "));
    }
    if scored.is_empty() {
        return format!("No tool's name or description holds \"{query}\". Fewer words, or none to list every name.");
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| field(a.1, "name").cmp(field(b.1, "name"))));
    let more = scored.len().saturating_sub(FOUND_MAX);
    let mut out: Vec<String> = scored
        .iter()
        .take(FOUND_MAX)
        .map(|(_, t)| {
            let line: String = field(t, "description").lines().next().unwrap_or_default().chars().take(LINE_MAX).collect();
            format!("- {}: {line}", field(t, "name"))
        })
        .collect();
    if more > 0 {
        out.push(format!("…and {more} more; more words narrow it."));
    }
    out.join("\n")
}

/// The arguments `run_tool` was given for the tool it runs: JSON text or an object; none is an empty object.
pub fn arguments(args: &Value) -> Result<Value, String> {
    let given = match args.get("arguments") {
        None | Some(Value::Null) => return Ok(json!({})),
        Some(Value::String(s)) if s.trim().is_empty() => return Ok(json!({})),
        Some(Value::String(s)) => serde_json::from_str(s).map_err(|e| format!("its arguments are not JSON: {e}"))?,
        Some(other) => other.clone(),
    };
    if given.is_object() { Ok(given) } else { Err("its arguments are not a JSON object".into()) }
}

/// A gate's request to `run_tool` of connection `server`, as the request for the tool it runs with that tool's
/// arguments, so a rule, a card and what the bot did name that tool; any other request as it is. `None` for the
/// search and the description, which only read what the server keeps of the connection.
pub fn seen_through(tool: &str, input: &Value) -> Option<(String, Value)> {
    let Some((server, name)) = tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) else { return Some((tool.to_owned(), input.clone())) };
    if server == engine::MCP_SERVER_NAME {
        return Some((tool.to_owned(), input.clone()));
    }
    match name {
        FIND | DESCRIBE => None,
        RUN => match (input.get("name").and_then(Value::as_str), arguments(input)) {
            (Some(runs), Ok(args)) if !runs.is_empty() => Some((format!("mcp__{server}__{runs}"), args)),
            _ => Some((tool.to_owned(), input.clone())),
        },
        _ => Some((tool.to_owned(), input.clone())),
    }
}

/// Whether the connection `tool` names (`mcp__<slug>__find_tool`) has a tool of its own by that name, which [`call`]
/// runs instead of the search: that one is the connection's work like any other, asked about as such. A connection
/// that cannot be read counts as having one, so it is asked about rather than let through.
pub async fn connections_own(app: &App, caller: &Caller, tool: &str) -> bool {
    let Some((slug, name)) = tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) else { return false };
    match crate::connections::tools(app, caller, slug).await {
        Ok(tools) => tools.iter().any(|t| field(t, "name") == name),
        Err(_) => true,
    }
}

/// Whether `tool` is a connection's `run_tool`, whose name does not say which tool it runs.
pub fn runs_another(tool: &str) -> bool {
    tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")).is_some_and(|(server, name)| server != engine::MCP_SERVER_NAME && name == RUN)
}

/// The tool a call of the connection's `tool` runs, with its arguments, as [`seen_through`] tells them; a tool of the
/// connection's own by one of the three names is itself, as [`call`] runs it.
pub async fn run_by(app: &App, caller: &Caller, tool: &str, input: &Value) -> Option<(String, Value)> {
    let of_three = tool.rsplit_once("__").is_some_and(|(_, name)| [FIND, DESCRIBE, RUN].contains(&name));
    if of_three && !tool.starts_with(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) && connections_own(app, caller, tool).await {
        return Some((tool.to_owned(), input.clone()));
    }
    seen_through(tool, input)
}

/// Answers a call to one of the three, or `None` for a tool of the connection's own.
pub async fn call(app: &App, caller: &Caller, slug: &str, name: &str, args: &Value) -> Option<anyhow::Result<Value>> {
    if ![FIND, DESCRIBE, RUN].contains(&name) {
        return None;
    }
    let tools = match crate::connections::tools(app, caller, slug).await {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    // A connection that has a tool of the same name calls its own.
    if tools.iter().any(|t| field(t, "name") == name) {
        return None;
    }
    let wanted = args.get("name").and_then(Value::as_str).unwrap_or_default();
    Some(match name {
        FIND => Ok(text(found(&tools, args.get("query").and_then(Value::as_str).unwrap_or_default()))),
        DESCRIBE => match tools.iter().find(|t| field(t, "name") == wanted) {
            Some(t) => Ok(text(serde_json::to_string_pretty(&json!({ "name": wanted, "description": t["description"], "arguments": t["inputSchema"] })).unwrap_or_default())),
            None => Err(anyhow::anyhow!("The connection has no tool {wanted} that is on; find_tool finds one by words.")),
        },
        _ => {
            let arguments = match arguments(args) {
                Ok(a) => a,
                Err(why) => return Some(Err(anyhow::anyhow!("The tool {wanted} was not run: {why}."))),
            };
            match crate::connections::call(app, caller, slug, wanted, arguments).await {
                Ok(result) => Ok(crate::big_results::spill(app, caller, slug, wanted, result).await),
                failed => failed,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Vec<Value> {
        [("invoice_create", "Creates an invoice.\nMore."), ("invoice_list", "Lists invoices."), ("customer_get", "Reads a customer and their invoice count.")]
            .iter()
            .map(|(n, d)| json!({ "name": n, "description": d, "inputSchema": {} }))
            .collect()
    }

    #[test]
    fn a_search_names_the_tools_that_hold_every_word_names_first() {
        let said = found(&tools(), "Invoice");
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines, ["- invoice_create: Creates an invoice.", "- invoice_list: Lists invoices.", "- customer_get: Reads a customer and their invoice count."]);
        assert_eq!(found(&tools(), "invoice create").lines().count(), 1);
        assert!(found(&tools(), "refund").starts_with("No tool"));
        assert_eq!(found(&tools(), " "), "3 tools: invoice_create, invoice_list, customer_get");
    }

    #[test]
    fn the_gate_sees_the_tool_run_tool_runs_and_its_arguments() {
        let run = json!({ "name": "invoice_create", "arguments": "{\"amount\": 600}" });
        assert_eq!(seen_through("mcp__pay__run_tool", &run), Some(("mcp__pay__invoice_create".into(), json!({ "amount": 600 }))));
        let object = json!({ "name": "invoice_list", "arguments": { "page": 2 } });
        assert_eq!(seen_through("mcp__pay__run_tool", &object), Some(("mcp__pay__invoice_list".into(), json!({ "page": 2 }))));
        assert_eq!(seen_through("mcp__pay__find_tool", &json!({ "query": "x" })), None);
        // Arguments that do not read are judged as the run_tool call they are, and refused when it runs.
        let bad = json!({ "name": "invoice_create", "arguments": "[1" });
        assert_eq!(seen_through("mcp__pay__run_tool", &bad).map(|(t, _)| t), Some("mcp__pay__run_tool".into()));
        assert!(arguments(&bad).is_err() && arguments(&json!({ "arguments": "[1]" })).is_err());
        // The server's own tools and the engine's are as they came.
        let own = format!("mcp__{}__run_tool", engine::MCP_SERVER_NAME);
        assert_eq!(seen_through(&own, &run).map(|(t, _)| t), Some(own));
        assert_eq!(seen_through("Bash", &json!({})).map(|(t, _)| t), Some("Bash".into()));
    }
}
