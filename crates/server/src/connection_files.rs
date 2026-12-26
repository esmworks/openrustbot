//! Files a connection's tool takes in a field of its call, given by path.
//!
//! A remote tool that takes a file wants its bytes encoded in a string field (X's `media_upload` takes an image so).
//! An agent writing those bytes out itself spends its whole answer on them: a 256 KB picture is about 340 KB of text,
//! more than a model writes in one turn, so the turn is cut off part way and the call is never made. Such a field is
//! told to the agent as also taking `file:<path>`, a file in the folders the agent reaches, and the server reads the
//! file and puts its bytes in, encoded, before the call goes on. A tool that encodes the file itself says not to: its
//! field is given the file's text as it is, since bytes encoded twice arrive as a file nobody can read.

use crate::App;
use crate::mcp::Caller;
use anyhow::{Context, bail};
use base64::Engine;
use serde_json::Value;

/// What the agent writes before a path in place of the file. `:` is not in the base64 alphabet, so no encoded value
/// starts so; a text that does is taken for a path, and is sent by giving a file that holds it.
const PREFIX: &str = "file:";

/// The most bytes read for one call, all files together, before encoding.
const BYTES_MAX: u64 = 20 * 1024 * 1024;

const NOTE: &str = "Instead of the encoded bytes you may give file:<path>, a file in your working folder or the folders \
                    beside it; the server reads it and sends it base64-encoded, so you need not write it out.";

const NOTE_TEXT: &str = "Instead of the text itself you may give file:<path>, a text file in your working folder or the \
                         folders beside it; the server reads it and sends its text as it is, so you need not write it out.";

/// How a field of a tool's schema takes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// Its bytes, as base64 text.
    Encoded,
    /// Its text as it is: the tool says not to encode it.
    Text,
}

impl Takes {
    /// The bytes of the file at `written`, as the field takes them.
    fn value(self, written: &str, bytes: Vec<u8>) -> anyhow::Result<String> {
        match self {
            Takes::Encoded => Ok(base64::engine::general_purpose::STANDARD.encode(bytes)),
            Takes::Text => String::from_utf8(bytes).ok().with_context(|| format!("{written} is not a text file, and this field takes only text.")),
        }
    }
}

/// How the field takes a file; none when its schema says nothing of base64.
fn takes(field: &Value) -> Option<Takes> {
    let is_string = match field.get("type") {
        Some(Value::String(t)) => t == "string",
        Some(Value::Array(ts)) => ts.iter().any(|t| t == "string"),
        _ => false,
    };
    if !is_string {
        return None;
    }
    let said = |key: &str| field.get(key).and_then(Value::as_str).unwrap_or_default().to_lowercase();
    if said("contentEncoding").contains("base64") || said("format").contains("byte") {
        return Some(Takes::Encoded);
    }
    let description = said("description");
    let mut denied = description.match_indices("base64").map(|(at, _)| is_denied(description.get(..at).unwrap_or_default())).peekable();
    denied.peek()?;
    Some(if denied.all(|d| d) { Takes::Text } else { Takes::Encoded })
}

/// Whether what stands `before` a word denies it: a "not" a few words back in the same clause ("do not base64-encode",
/// "must not be base64"). One further back, or in the clause before, is about something else.
fn is_denied(before: &str) -> bool {
    let clause = before.rsplit(['.', ',', ';', ':', '(', ')', '\n']).next().unwrap_or_default();
    clause.split_whitespace().rev().take(4).any(|w| matches!(w, "not" | "never") || w.ends_with("n't") || w.ends_with("n\u{2019}t"))
}

/// The schema as the agent is shown it: each field that takes a file says it takes a path too.
pub fn told(mut schema: Value) -> Value {
    tell(&mut schema);
    schema
}

fn tell(schema: &mut Value) {
    if let Some(takes) = takes(schema) {
        let note = match takes {
            Takes::Encoded => NOTE,
            Takes::Text => NOTE_TEXT,
        };
        let said = schema.get("description").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let text = if said.is_empty() { note.to_owned() } else { format!("{said} {note}") };
        schema["description"] = Value::String(text);
    }
    if let Some(Value::Object(fields)) = schema.get_mut("properties") {
        fields.values_mut().for_each(tell);
    }
    if let Some(items) = schema.get_mut("items") {
        tell(items);
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(variants)) = schema.get_mut(key) {
            variants.iter_mut().for_each(tell);
        }
    }
}

/// Where in `args` the agent gave a path for a field that takes a file: a JSON pointer, the path as written, and how
/// the field takes it.
fn paths_given(schema: &Value, value: &Value, at: &str, out: &mut Vec<(String, String, Takes)>) {
    if let Some(written) = value.as_str().and_then(|s| s.strip_prefix(PREFIX))
        && let Some(takes) = takes(schema)
        && !out.iter().any(|(p, ..)| p == at)
    {
        out.push((at.to_owned(), written.trim().to_owned(), takes));
    }
    if let (Some(Value::Object(fields)), Value::Object(given)) = (schema.get("properties"), value) {
        for (name, field) in fields {
            if let Some(v) = given.get(name) {
                paths_given(field, v, &format!("{at}/{}", name.replace('~', "~0").replace('/', "~1")), out);
            }
        }
    }
    if let (Some(items), Value::Array(given)) = (schema.get("items"), value) {
        for (i, v) in given.iter().enumerate() {
            paths_given(items, v, &format!("{at}/{i}"), out);
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(variants)) = schema.get(key) {
            variants.iter().for_each(|s| paths_given(s, value, at, out));
        }
    }
}

/// `args` with each file the agent named by path, in a field that takes one, read and put in as the field takes it. A path
/// outside the agent's folders is refused as its own file tools would refuse it.
pub async fn read_in(app: &App, caller: &Caller, schema: &Value, mut args: Value) -> anyhow::Result<Value> {
    let mut given = Vec::new();
    paths_given(schema, &args, "", &mut given);
    let mut total = 0u64;
    for (at, written, takes) in given {
        if written.is_empty() {
            bail!("{PREFIX} is followed by no path.");
        }
        // Opened once and read from what was opened, no further than the limit: the file cannot be swapped or grow
        // between the check and the read.
        let (_, file) = crate::project_dir::agent_open(app, caller, &written).await?;
        let (bytes, more) = crate::project_dir::read_up_to(file, BYTES_MAX - total).await.with_context(|| format!("{written} cannot be read"))?;
        total += u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if more {
            bail!("The files of one call are {} MB at most together.", BYTES_MAX / (1024 * 1024));
        }
        let slot = args.pointer_mut(&at).context("the field moved")?;
        *slot = Value::String(takes.value(&written, bytes)?);
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn upload() -> Value {
        json!({
            "type": "object",
            "properties": {
                "media": { "type": "string", "description": "The media file to upload: base64-encoded in JSON bodies." },
                "media_category": { "type": "string", "enum": ["tweet_image"] },
                "parts": { "type": "array", "items": { "type": "object", "properties": { "a/b": { "type": "string", "contentEncoding": "base64" } } } }
            },
            "required": ["media", "media_category"]
        })
    }

    #[test]
    fn a_field_that_takes_base64_tells_the_agent_it_takes_a_path_and_the_others_are_left_as_they_are() {
        let shown = told(upload());
        let media = shown["properties"]["media"]["description"].as_str().unwrap();
        assert!(media.starts_with("The media file to upload") && media.contains("file:<path>"), "{media}");
        assert!(shown["properties"]["parts"]["items"]["properties"]["a/b"]["description"].as_str().unwrap().contains("file:<path>"));
        assert_eq!(shown["properties"]["media_category"], upload()["properties"]["media_category"]);
    }

    #[test]
    fn a_path_is_found_only_where_the_field_takes_base64() {
        let args = json!({ "media": "file:openrust-x/card.png", "media_category": "file:not-a-file", "parts": [{ "a/b": "file: b.png" }, { "a/b": "aGk=" }] });
        let mut found = Vec::new();
        paths_given(&upload(), &args, "", &mut found);
        assert_eq!(found, [("/media".to_owned(), "openrust-x/card.png".to_owned(), Takes::Encoded), ("/parts/0/a~1b".to_owned(), "b.png".to_owned(), Takes::Encoded)]);
        assert!(args.pointer("/parts/0/a~1b").is_some(), "the pointer reaches the field");
    }

    #[test]
    fn encoded_bytes_are_never_taken_for_a_path() {
        let mut found = Vec::new();
        paths_given(&upload(), &json!({ "media": "iVBORw0KGgo=", "media_category": "tweet_image" }), "", &mut found);
        assert!(found.is_empty());
    }

    #[test]
    fn a_field_that_says_not_to_encode_is_given_the_file_as_it_is() {
        let text = |said: &str| json!({ "type": "string", "description": said });
        for said in [
            "Content of the file. Do not base64-encode it; this server does that before calling the REST API.",
            "Plain text. Don\u{2019}t encode it as base64.",
            "The text, which must not be base64-encoded.",
        ] {
            assert_eq!(takes(&text(said)), Some(Takes::Text), "{said}");
            let shown = told(text(said));
            let shown = shown["description"].as_str().unwrap();
            assert!(shown.contains("file:<path>") && !shown.contains("sends it base64-encoded"), "{shown}");
        }
        for said in [
            "The image, base64-encoded, not a URL.",
            "Do not send a link. Base64 only.",
            "Base64 bytes of the image; do not add the data:image/png;base64, prefix.",
        ] {
            assert_eq!(takes(&text(said)), Some(Takes::Encoded), "{said}");
        }
        assert_eq!(takes(&json!({ "type": "string", "contentEncoding": "base64", "description": "Do not base64-encode twice." })), Some(Takes::Encoded));
        assert_eq!(takes(&text("The name of the file.")), None);
    }

    #[test]
    fn text_goes_as_it_is_and_bytes_that_are_no_text_are_refused_for_it() {
        assert_eq!(Takes::Text.value("a.rs", "ş\n".into()).unwrap(), "ş\n");
        assert_eq!(Takes::Encoded.value("a.rs", "hi".into()).unwrap(), "aGk=");
        assert!(Takes::Text.value("a.png", vec![0xff, 0xd8]).unwrap_err().to_string().contains("a.png"));
    }
}
