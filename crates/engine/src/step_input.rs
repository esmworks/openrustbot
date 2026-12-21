//! What a step was asked, as a digest: two calls of a tool with the same input can then be told from two calls with
//! different ones, without its input (a file's text, a password typed into a page) going any further than the engine.

use crate::Event;
use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};

/// The event that says what step `id` was asked. An input told as nothing yet gives none: an agent may tell a call
/// before it wrote what it asks.
fn asked(id: &str, input: &Value) -> Option<Event> {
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
    Some(Event::ToolAsked { id: id.to_owned(), digest: hasher.finish() })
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
            asked(b.get("id").and_then(Value::as_str)?, &input)
        })
        .collect()
}

/// What a Codex step is asked: its command, or its tool's arguments.
pub fn of_codex(id: &str, item: &Value) -> Option<Event> {
    ["command", "arguments", "query"].iter().find_map(|k| item.get(*k).filter(|v| !v.is_null())).and_then(|input| asked(id, input))
}

/// What a step of an agent spoken to over ACP is asked, from its call or an update of it.
pub fn of_acp(id: &str, update: &Value) -> Option<Event> {
    asked(id, update.get("rawInput").unwrap_or(&Value::Null))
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
    fn codex_and_acp_steps_tell_their_input_too() {
        assert!(of_codex("i", &json!({ "command": "ls" })).is_some());
        assert_eq!(of_codex("i", &json!({ "arguments": { "a": 1, "b": 2 } })), of_codex("i", &json!({ "arguments": { "b": 2, "a": 1 } })));
        assert_eq!(of_codex("i", &json!({ "path": "x" })), None);
        assert!(of_acp("i", &json!({ "rawInput": { "path": "x" } })).is_some());
        assert_eq!(of_acp("i", &json!({ "title": "x" })), None);
    }
}
