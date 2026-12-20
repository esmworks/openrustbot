//! Tool schemas as Google's models take them. Gemini reads a tool's input schema as a narrow subset of JSON Schema
//! and refuses the whole request when one tool of the list is outside it, so one connection tool with a lookahead
//! pattern or a number enum stops every turn of a chat. The schemas a bot on such a model lists are loosened here:
//! nothing is turned into another type, as the arguments still go to the tool unchanged, and what is taken off the
//! schema is said in the description instead.

use serde_json::{Map, Value, json};

/// Whether a bot on `engine` and `model` sends its tools' schemas to Google: the Gemini CLI and Antigravity always,
/// any other engine when its model is a Gemini one (OpenCode or codezal through a router).
pub fn sends_to_google(engine: Option<&str>, model: Option<&str>) -> bool {
    matches!(engine, Some("gemini" | "antigravity")) || model.is_some_and(|m| m.to_ascii_lowercase().contains("gemini"))
}

/// `schema` loosened where Google refuses it, everywhere it nests.
pub fn for_google(schema: &Value) -> Value {
    let mut out = schema.clone();
    loosen(&mut out);
    out
}

fn loosen(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else { return };
    let mut said: Vec<String> = vec![];

    // A pattern with lookaround is not a regular expression Google can read.
    if obj.get("pattern").and_then(Value::as_str).is_some_and(|p| ["(?=", "(?!", "(?<=", "(?<!"].iter().any(|l| p.contains(l)))
        && let Some(Value::String(p)) = obj.remove("pattern")
    {
        said.push(format!("Must match the pattern {p}."));
    }
    // Google reads only these formats (a string's `enum` and `date-time`, a number's sizes) and has refused a request
    // over any other, such as `uri` or `email`.
    if let Some(Value::String(f)) = obj.get("format")
        && !matches!(f.trim(), "enum" | "date-time" | "int32" | "int64" | "float" | "double")
        && let Some(Value::String(f)) = obj.remove("format")
        && !f.trim().is_empty()
    {
        said.push(format!("In the format {}.", f.trim()));
    }

    // A list of types: the one type with `nullable`, or no type when it allows several.
    if let Some(Value::Array(types)) = obj.get("type") {
        let named: Vec<String> = types.iter().filter_map(Value::as_str).map(str::to_owned).collect();
        let nullable = named.iter().any(|t| t == "null");
        let rest: Vec<&String> = named.iter().filter(|t| *t != "null").collect();
        match rest.as_slice() {
            [one] => {
                obj.insert("type".into(), json!(one));
                if nullable {
                    obj.insert("nullable".into(), json!(true));
                }
            }
            _ => {
                obj.remove("type");
                if !rest.is_empty() {
                    said.push(format!("One of the types {}.", rest.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ")));
                }
            }
        }
    }

    // An enum Google takes is a non-empty list of strings on a string.
    match obj.get("enum") {
        Some(Value::Array(values)) if values.is_empty() => {
            obj.remove("enum");
        }
        Some(Value::Array(values)) if values.iter().all(Value::is_string) => {
            if !obj.contains_key("type") {
                obj.insert("type".into(), json!("string"));
            }
        }
        Some(Value::Array(values)) => {
            let listed = values.iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
            obj.remove("enum");
            said.push(format!("One of: {listed}."));
        }
        _ => {}
    }

    // An array names what it holds; a tuple's list of item schemas is not read.
    let is_array = obj.get("type").and_then(Value::as_str) == Some("array");
    match obj.get("items") {
        Some(Value::Array(_)) => {
            obj.insert("items".into(), json!({}));
        }
        None if is_array => {
            obj.insert("items".into(), json!({}));
        }
        _ => {}
    }
    obj.remove("prefixItems");

    if !said.is_empty() {
        let before = obj.get("description").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let added = said.join(" ");
        obj.insert("description".into(), json!(if before.is_empty() { added } else { format!("{before} {added}") }));
    }

    for key in ["items", "additionalProperties", "not"] {
        if let Some(inner) = obj.get_mut(key) {
            loosen(inner);
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(list)) = obj.get_mut(key) {
            list.iter_mut().for_each(loosen);
        }
    }
    for key in ["properties", "$defs", "definitions", "patternProperties"] {
        if let Some(Value::Object(map)) = obj.get_mut(key) {
            map.values_mut().for_each(loosen);
        }
    }
}

/// A `tools/list` entry with its input schema loosened for Google.
pub fn tool_for_google(tool: &mut Map<String, Value>) {
    if let Some(schema) = tool.get("inputSchema") {
        let loosened = for_google(schema);
        tool.insert("inputSchema".into(), loosened);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bots_that_reach_google_are_loosened() {
        assert!(sends_to_google(Some("gemini"), None));
        assert!(sends_to_google(Some("antigravity"), Some("claude-sonnet-4-5")));
        assert!(sends_to_google(Some("codezal"), Some("openrouter/google/gemini-2.5-pro")));
        assert!(sends_to_google(Some("opencode"), Some("google/Gemini-3-pro")));
        assert!(!sends_to_google(Some("claude"), Some("opus")));
        assert!(!sends_to_google(None, None));
    }

    #[test]
    fn what_google_refuses_is_loosened_without_changing_a_type() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "pattern": "^(?!-)[a-z-]+$", "description": "The name." },
                "labels": { "type": "array" },
                "size": { "type": "integer", "enum": [10, 50] },
                "mode": { "enum": ["fast", "slow"] },
                "none": { "type": "string", "enum": [] },
                "note": { "type": ["string", "null"] },
                "either": { "type": ["string", "number"] },
                "pair": { "type": "array", "items": [{ "type": "string" }, { "type": "number" }] },
                "date": { "type": "string", "format": "" },
                "site": { "type": "string", "format": "uri", "description": "Where." },
                "nested": { "type": "object", "properties": { "tags": { "type": "array", "items": { "enum": [1, 2] } } } },
            },
            "required": ["name"],
        });
        let got = for_google(&schema);
        let p = &got["properties"];
        assert!(p["name"].get("pattern").is_none());
        assert_eq!(p["name"]["description"], "The name. Must match the pattern ^(?!-)[a-z-]+$.");
        assert_eq!(p["labels"]["items"], json!({}));
        assert_eq!(p["size"]["type"], "integer", "the type the tool takes stays");
        assert!(p["size"].get("enum").is_none());
        assert_eq!(p["size"]["description"], "One of: 10, 50.");
        assert_eq!(p["mode"], json!({ "enum": ["fast", "slow"], "type": "string" }));
        assert_eq!(p["none"], json!({ "type": "string" }));
        assert_eq!(p["note"], json!({ "type": "string", "nullable": true }));
        assert!(p["either"].get("type").is_none());
        assert_eq!(p["pair"]["items"], json!({}));
        assert_eq!(p["date"], json!({ "type": "string" }));
        assert_eq!(p["site"], json!({ "type": "string", "description": "Where. In the format uri." }));
        assert!(p["nested"]["properties"]["tags"]["items"].get("enum").is_none());
        assert_eq!(got["required"], json!(["name"]));
    }

    #[test]
    fn a_schema_google_takes_is_left_as_it_is() {
        let schema = json!({
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "What to say.", "pattern": "^[a-z]+$" },
                "count": { "type": "integer" },
                "kind": { "type": "string", "enum": ["a", "b"] },
                "list": { "type": "array", "items": { "type": "string" } },
                "when": { "type": "string", "format": "date-time" },
            },
            "required": ["text"],
        });
        assert_eq!(for_google(&schema), schema);
    }
}
