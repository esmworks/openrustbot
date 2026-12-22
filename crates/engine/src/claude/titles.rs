//! What each tool call of a Claude bot is called while it runs: the bot's own words for it, and for a sub-agent's call the
//! step the sub-agent is at.

use super::Output;
use crate::Event;
use serde_json::Value;

/// What the model says it does with each tool call of a finished message: a shell command and a sub-agent carry a
/// short `description` of it ("Checking the disk space"), which shows while the call runs.
pub(super) fn tool_titles(v: &Value) -> Vec<Output> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|b| {
            let id = b["id"].as_str().filter(|i| !i.is_empty())?;
            let title = b.pointer("/input/description").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())?;
            Some(Output::Event(Event::ToolTitled { id: id.into(), title: title.into() }))
        })
        .collect()
}

/// The sub-agent calls of a finished message with the titles `titles` gave them (or the agent's kind).
pub(super) fn agent_calls(v: &Value, titles: &[Output]) -> Vec<(String, String)> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use") && matches!(b.get("name").and_then(Value::as_str), Some("Task" | "Agent")))
        .filter_map(|b| {
            let id = b["id"].as_str().filter(|i| !i.is_empty())?;
            let titled = titles.iter().find_map(|o| match o {
                Output::Event(Event::ToolTitled { id: t, title }) if t == id => Some(title.clone()),
                _ => None,
            });
            let title = titled.or_else(|| b.pointer("/input/subagent_type").and_then(Value::as_str).map(str::to_owned)).unwrap_or_else(|| "Task".into());
            Some((id.to_owned(), title))
        })
        .collect()
}

/// What a sub-agent's message does, in a few words: the last tool call's own description, or the tool and what it
/// works on (a file's name, a pattern, an address).
pub(super) fn agent_step(v: &Value) -> Option<String> {
    let blocks = v.pointer("/message/content").and_then(Value::as_array)?;
    let call = blocks.iter().rev().find(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))?;
    let input = call.get("input").unwrap_or(&Value::Null);
    if let Some(d) = input.get("description").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()) {
        return Some(cut_step(d));
    }
    let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
    let on = ["file_path", "path", "pattern", "url", "query", "command"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .map(|s| if s.contains('/') && !s.contains(' ') { s.rsplit('/').find(|p| !p.is_empty()).unwrap_or(s).to_owned() } else { s.to_owned() });
    Some(cut_step(&match on {
        Some(on) => format!("{name} {on}"),
        None => name.to_owned(),
    }))
}

/// A step's words on one short line.
fn cut_step(s: &str) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 60 { format!("{}…", line.chars().take(59).collect::<String>()) } else { line }
}
