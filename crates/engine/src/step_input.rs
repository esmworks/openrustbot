//! What a step was asked, as a digest: two calls of a tool with the same input can then be told from two calls with
//! different ones, without its input (a file's text, a password typed into a page) going any further than the engine.

use crate::Event;
use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};

/// The event that says what step `id` was asked. An input told as nothing yet gives none: an agent may tell a call
/// before it wrote what it asks.
fn asked(id: &str, input: &Value, command: Option<&str>) -> Option<Event> {
    let empty = match input {
        Value::Null => true,
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    if empty || id.is_empty() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    feed(input, &mut hasher);
    Some(Event::ToolAsked { id: id.to_owned(), digest: hasher.finish(), command: command.map(command_digest) })
}

/// A command as the server knows it again when an agent runs it: the words alone, without the space around them and
/// without the shell some agents tell they start it with (`/bin/zsh -lc '…'`).
pub fn command_digest(command: &str) -> u64 {
    let command = command.trim();
    let mut hasher = DefaultHasher::new();
    unwrapped(command).as_deref().unwrap_or(command).trim().hash(&mut hasher);
    hasher.finish()
}

/// What `command` has a shell run, when it is only that: a shell, `-c` or `-lc`, and one quoted word.
fn unwrapped(command: &str) -> Option<String> {
    let (shell, rest) = command.split_once(' ')?;
    let name = shell.rsplit('/').next()?;
    if !matches!(name, "sh" | "bash" | "zsh") {
        return None;
    }
    let (flag, said) = rest.trim_start().split_once(' ')?;
    if !matches!(flag, "-c" | "-lc") {
        return None;
    }
    one_word(said.trim())
}

/// `said` read as a shell reads it, when all of it is one word.
fn one_word(said: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = said.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    c => out.push(c),
                }
            },
            '"' => loop {
                match chars.next()? {
                    '"' => break,
                    '\\' => match chars.next()? {
                        c @ ('"' | '\\' | '$' | '`') => out.push(c),
                        c => out.extend(['\\', c]),
                    },
                    c => out.push(c),
                }
            },
            '\\' => out.push(chars.next()?),
            c if c.is_whitespace() => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

/// An object is read by its keys in order, so the same input reads the same however the agent ordered it.
fn feed(value: &Value, hasher: &mut DefaultHasher) {
    match value {
        Value::Object(o) => {
            let mut fields: Vec<(&String, &Value)> = o.iter().collect();
            fields.sort_by_key(|(k, _)| *k);
            fields.len().hash(hasher);
            for (key, value) in fields {
                key.hash(hasher);
                feed(value, hasher);
            }
        }
        Value::Array(a) => {
            a.len().hash(hasher);
            for value in a {
                feed(value, hasher);
            }
        }
        other => other.to_string().hash(hasher),
    }
}

/// What each tool call of a finished message of Claude's is asked. What the model says it does with a call is left
/// out: it words the same command another way each time.
pub fn of_claude(message: &Value) -> Vec<Event> {
    let blocks = message.pointer("/message/content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|b| {
            let mut input = b.get("input").cloned().unwrap_or_default();
            if let Some(o) = input.as_object_mut() {
                o.remove("description");
            }
            // One left to run in the background is told as done at once, whatever comes of it.
            let waits = b.get("name").and_then(Value::as_str) == Some("Bash") && input.get("run_in_background").and_then(Value::as_bool) != Some(true);
            let command = input.get("command").and_then(Value::as_str).filter(|_| waits);
            asked(b.get("id").and_then(Value::as_str)?, &input, command)
        })
        .collect()
}

/// What a Codex step is asked: its command, or its tool's arguments; before it, the tool a `run_tool` runs.
pub fn of_codex(id: &str, item: &Value) -> Vec<Event> {
    let Some(input) = ["command", "arguments", "query"].iter().find_map(|k| item.get(*k).filter(|v| !v.is_null())) else { return Vec::new() };
    let by_name = item.get("type").and_then(Value::as_str) == Some("mcpToolCall") && item.get("tool").and_then(Value::as_str) == Some(RUN_TOOL);
    let title = by_name.then(|| named(input)).flatten().map(|title| Event::ToolTitled { id: id.to_owned(), title });
    let ran = item.get("type").and_then(Value::as_str) == Some("commandExecution");
    title.into_iter().chain(asked(id, input, input.as_str().filter(|_| ran))).collect()
}

/// The tool a connection with many tools is given with, to run any of them by name.
const RUN_TOOL: &str = "run_tool";

/// The longest name of a tool shown as a step's title: the model writes it, so it could be anything.
const NAME_MOST: usize = 100;

/// The tool a step called `name` was asked to run when it is a connection's `run_tool`, as the step's title: the step's
/// own name is the same whichever tool it runs, so the person could not tell what was done, nor the server one tool
/// failing from several.
pub fn runs(name: &str, input: &Value) -> Option<String> {
    let (_, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (tool == RUN_TOOL).then(|| named(input)).flatten()
}

fn named(input: &Value) -> Option<String> {
    let runs = input.get("name").and_then(Value::as_str)?.trim();
    (!runs.is_empty() && !runs.contains(char::is_whitespace)).then(|| runs.chars().take(NAME_MOST).collect())
}

/// What a step of an agent spoken to over ACP is asked, from its call or an update of it; its command counts where it
/// `runs` one and waits for it: one left to run in the background is told as done at once.
pub fn of_acp(id: &str, update: &Value, runs: bool) -> Option<Event> {
    let input = update.get("rawInput").unwrap_or(&Value::Null);
    let waits = runs && input.get("run_in_background").and_then(Value::as_bool) != Some(true);
    asked(id, input, input.get("command").and_then(Value::as_str).filter(|_| waits))
}

/// The exit code an agent spoken to over ACP tells beside a command it calls completed.
pub fn exit_of_acp(update: &Value) -> Option<i64> {
    ["/rawOutput/metadata/exit", "/rawOutput/metadata/exitCode", "/rawOutput/exitCode", "/rawOutput/exit_code"].iter().find_map(|at| update.pointer(at).and_then(Value::as_i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_same_input_reads_the_same_whatever_the_model_calls_it() {
        let call = |id: &str, input: Value| of_claude(&json!({ "message": { "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": input }] } }));
        let digest = |events: &[Event]| match events {
            [Event::ToolAsked { digest, .. }] => *digest,
            other => panic!("{other:?}"),
        };
        let a = digest(&call("a", json!({ "command": "ls", "description": "List the files" })));
        assert_eq!(a, digest(&call("b", json!({ "description": "Look again", "command": "ls" }))));
        assert_ne!(a, digest(&call("c", json!({ "command": "ls -l" }))));
        assert!(call("d", json!({})).is_empty(), "nothing asked yet says nothing");
    }

    #[test]
    fn a_step_that_runs_a_tool_by_name_is_titled_with_it() {
        let input = json!({ "name": "searchQuotes", "arguments": "{}" });
        assert_eq!(runs("mcp__crm__run_tool", &input).as_deref(), Some("searchQuotes"));
        assert_eq!(runs("mcp__crm__searchQuotes", &input), None);
        assert_eq!(runs("mcp__crm__run_tool", &json!({ "name": " " })), None);
        assert_eq!(runs("mcp__crm__run_tool", &json!({ "name": "not a tool's name" })), None);
    }

    #[test]
    fn codex_and_acp_steps_tell_their_input_too() {
        assert_eq!(of_codex("i", &json!({ "command": "ls" })).len(), 1);
        assert_eq!(of_codex("i", &json!({ "arguments": { "a": 1, "b": 2 } })), of_codex("i", &json!({ "arguments": { "b": 2, "a": 1 } })));
        assert_eq!(of_codex("i", &json!({ "path": "x" })), []);
        assert!(of_acp("i", &json!({ "rawInput": { "path": "x" } }), false).is_some());
        assert_eq!(of_acp("i", &json!({ "title": "x" }), false), None);
    }

    #[test]
    fn a_command_is_known_again_only_where_the_agent_runs_it_and_waits_for_its_end() {
        let ran = |events: &[Event]| events.iter().find_map(|e| if let Event::ToolAsked { command, .. } = e { *command } else { None });
        let want = Some(command_digest("cargo test -p server 'one two'"));
        let bash = |name: &str, input: Value| ran(&of_claude(&json!({ "message": { "content": [{ "type": "tool_use", "id": "a", "name": name, "input": input }] } })));
        assert_eq!(bash("Bash", json!({ "command": " cargo test -p server 'one two'\n", "timeout": 600_000 })), want);
        assert_eq!(bash("Bash", json!({ "command": "cargo test -p server 'one two'", "run_in_background": true })), None);
        assert_eq!(bash("mcp__other__run", json!({ "command": "cargo test -p server 'one two'" })), None);
        assert_ne!(bash("Bash", json!({ "command": "cargo test -p server 'one two' || true" })), want);
        // Codex tells the shell it starts, with the command quoted for it.
        let codex = |command: &str| ran(&of_codex("i", &json!({ "type": "commandExecution", "command": command })));
        for told in ["cargo test -p server 'one two'", r#"/bin/zsh -lc "cargo test -p server 'one two'""#, r#"bash -lc 'cargo test -p server '"'"'one two'"'"''"#] {
            assert_eq!(codex(told), want, "{told}");
        }
        // More than the one word is another command.
        assert_ne!(codex("/bin/zsh -lc 'cargo test -p server' 'one two'"), want);
        assert_eq!(ran(&of_acp("i", &json!({ "rawInput": { "command": "cargo test -p server 'one two'" } }), true).into_iter().collect::<Vec<_>>()), want);
        let left = json!({ "rawInput": { "command": "cargo test -p server 'one two'", "run_in_background": true } });
        assert_eq!(ran(&of_acp("i", &left, true).into_iter().collect::<Vec<_>>()), None);
    }
}
