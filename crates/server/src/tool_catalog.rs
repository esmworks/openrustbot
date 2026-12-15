//! A connection with many tools, given to an agent as three: one that finds tools by words, one that shows a tool's
//! arguments, and one that runs it. Every tool's name, description and schema in each request cost an agent's model
//! more than the work itself once a connection has tens of tools; Claude finds MCP tools on its own when it needs
//! them, the other engines take the whole list into every request.
//!
//! The tools stay the connection's own: a call by a tool's real name goes on as before, and `run_tool` calls it by
//! that name, so what the person allowed, asks for and sees is the same.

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
        Ok(Some((_, bot))) => bot.engine.as_deref().is_some_and(|e| e != "claude"),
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
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" }, "arguments": { "type": "object" } },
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
            let arguments = args.get("arguments").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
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
}
