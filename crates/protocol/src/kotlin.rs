//! Kotlin types for the Android app from the same JSON schema, read and written by kotlinx.serialization. It covers
//! the shapes [`crate::swift`] covers and keeps its promise: a tag or a string value this app does not know is kept as
//! it came, so an older app keeps reading a newer server.
//!
//! A string enum is a class around its word rather than an `enum class`, which could not hold a word it does not
//! know. A tagged union is a sealed interface; `TaggedSerializer`, written by hand beside the generated file, picks the
//! alternative by its tag.

use crate::swift::{SchemaError, at, camel, enum_values, tag_key};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

type Result<T> = std::result::Result<T, SchemaError>;

fn unsupported<T>(what: String) -> Result<T> {
    Err(SchemaError(what))
}

/// The unions a type is an alternative of, by the type's name: it implements their interfaces.
type Unions = BTreeMap<String, Vec<String>>;

/// The Kotlin source for every definition of `schema`.
pub fn kotlin(schema: &Value) -> Result<String> {
    let Some(defs) = at(schema, "$defs").as_object() else {
        return unsupported("schema has no $defs".to_owned());
    };
    let mut unions = Unions::new();
    for (name, def) in defs {
        for a in at(def, "oneOf").as_array().into_iter().flatten() {
            if let Some(r) = at(a, "$ref").as_str() {
                unions.entry(last(r)).or_default().push(name.clone());
            }
        }
    }
    let mut out = String::from(
        "// Generated from crates/protocol by `cargo run -p protocol --bin gen`. Do not edit.\n\npackage com.openrustbot.kit\n\nimport kotlinx.serialization.Serializable\n",
    );
    for (name, def) in defs {
        emit_def(&mut out, name, def, &unions)?;
    }
    Ok(out)
}

fn last(reference: &str) -> String {
    reference.rsplit('/').next().unwrap_or(reference).to_owned()
}

fn emit_def(out: &mut String, name: &str, def: &Value, unions: &Unions) -> Result<()> {
    if let Some(values) = enum_values(name, def)? {
        return emit_string_enum(out, name, def, &values);
    }
    if let Some(alts) = at(def, "oneOf").as_array() {
        return emit_union(out, name, def, alts);
    }
    if at(def, "type") == "object" {
        let implements = unions.get(name).map(Vec::as_slice).unwrap_or_default();
        return emit_class(out, name, def, None, implements);
    }
    unsupported(format!("unsupported definition {name}: {def}"))
}

/// Line comments, since the contract's words name paths such as `/api/*`, which would open a comment inside a block.
fn doc(out: &mut String, indent: &str, def: &Value) -> Result<()> {
    for line in at(def, "description").as_str().into_iter().flat_map(str::lines) {
        writeln!(out, "{}", format!("{indent}// {line}").trim_end())?;
    }
    Ok(())
}

fn emit_string_enum(out: &mut String, name: &str, def: &Value, values: &[String]) -> Result<()> {
    out.push('\n');
    doc(out, "", def)?;
    writeln!(out, "@Serializable\n@JvmInline\nvalue class {name}(val word: String) {{\n    companion object {{")?;
    for v in values {
        writeln!(out, "        val {} = {name}(\"{v}\")", ident(&camel(v, true)))?;
    }
    writeln!(out, "    }}\n}}")?;
    Ok(())
}

fn emit_union(out: &mut String, name: &str, def: &Value, alts: &[Value]) -> Result<()> {
    let tag = tag_key(alts)?;
    let mut cases: Vec<(String, String)> = Vec::new();
    for a in alts {
        let Some(wire) = at(at(at(a, "properties"), tag.as_str()), "const").as_str() else {
            return unsupported(format!("union alternative of {name} has a non-string {tag}: {a}"));
        };
        let class = match at(a, "$ref").as_str() {
            Some(r) => last(r),
            None => format!("{name}{}", camel(wire, true)),
        };
        if cases.iter().any(|(_, c)| *c == class) {
            return unsupported(format!("two alternatives of {name} hold {class}, so its tag cannot be told from it"));
        }
        cases.push((wire.to_owned(), class));
    }
    out.push('\n');
    doc(out, "", def)?;
    writeln!(out, "@Serializable(with = {name}Serializer::class)\nsealed interface {name}")?;
    let own = [name.to_owned()];
    for (a, (_, class)) in alts.iter().zip(&cases).filter(|(a, _)| a.get("$ref").is_none()) {
        emit_class(out, class, a, Some(&tag), &own)?;
    }
    writeln!(out, "\n// A `{tag}` this app does not know yet.\ndata class {name}Unknown(val tag: String) : {name}")?;
    writeln!(out, "\nobject {name}Serializer : TaggedSerializer<{name}>(\"{name}\", \"{tag}\", {{\n    listOf(")?;
    for (wire, class) in &cases {
        writeln!(out, "        Case(\"{wire}\", {class}::class, {class}.serializer()),")?;
    }
    writeln!(out, "    )\n}}, ::{name}Unknown, {{ (it as? {name}Unknown)?.tag }})")?;
    Ok(())
}

/// A class of the object's properties; `skip` is the union tag, which the union's serializer reads and writes.
fn emit_class(out: &mut String, name: &str, def: &Value, skip: Option<&str>, implements: &[String]) -> Result<()> {
    let empty = Map::new();
    let props = at(def, "properties").as_object().unwrap_or(&empty);
    let required: Vec<&str> = at(def, "required").as_array().map(|r| r.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let is = if implements.is_empty() { String::new() } else { format!(" : {}", implements.join(", ")) };
    out.push('\n');
    doc(out, "", def)?;
    let mut fields = props.iter().filter(|(key, _)| Some(key.as_str()) != skip).peekable();
    if fields.peek().is_none() {
        writeln!(out, "@Serializable\ndata object {name}{is}")?;
        return Ok(());
    }
    writeln!(out, "@Serializable\ndata class {name}(")?;
    for (key, schema) in fields {
        let (ty, nullable) = kotlin_type(schema)?;
        let optional = nullable || !required.contains(&key.as_str());
        doc(out, "    ", schema)?;
        writeln!(out, "    val {}: {ty}{},", ident(key), if optional { "? = null" } else { "" })?;
    }
    writeln!(out, "){is}")?;
    Ok(())
}

/// The Kotlin type of a property schema, and whether it admits `null`.
fn kotlin_type(s: &Value) -> Result<(String, bool)> {
    if let Some(r) = at(s, "$ref").as_str() {
        return Ok((last(r), false));
    }
    if let Some(any) = at(s, "anyOf").as_array() {
        let non_null: Vec<&Value> = any.iter().filter(|v| at(v, "type") != "null").collect();
        let [only] = non_null.as_slice() else {
            return unsupported(format!("unsupported anyOf {s}"));
        };
        return Ok((kotlin_type(only)?.0, non_null.len() < any.len()));
    }
    let (ty, nullable) = match at(s, "type") {
        Value::String(t) => (t.as_str(), false),
        Value::Array(ts) => {
            let non_null: Vec<&str> = ts.iter().filter_map(Value::as_str).filter(|t| *t != "null").collect();
            let [only] = non_null.as_slice() else {
                return unsupported(format!("unsupported type list {s}"));
            };
            (*only, non_null.len() < ts.len())
        }
        _ => return unsupported(format!("property without a type {s}")),
    };
    let t = match ty {
        "string" => "String".to_owned(),
        "boolean" => "Boolean".to_owned(),
        "number" => "Double".to_owned(),
        // One type for every width: the widest the server sends, `uint64`, counts changes and bytes, and a count past
        // what a signed 64-bit number holds does not come.
        "integer" => "Long".to_owned(),
        "array" => format!("List<{}>", held(at(s, "items"))?),
        "object" if at(s, "additionalProperties").is_object() => format!("Map<String, {}>", held(at(s, "additionalProperties"))?),
        other => return unsupported(format!("unsupported type {other}")),
    };
    Ok((t, nullable))
}

/// What a list or a map holds; one that may be null stays so, such as a gap in a chart's series.
fn held(s: &Value) -> Result<String> {
    let (ty, nullable) = kotlin_type(s)?;
    Ok(if nullable { format!("{ty}?") } else { ty })
}

fn ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "class", "continue", "do", "else", "false", "for", "fun", "if", "in", "interface", "is", "null", "object", "package", "return", "super", "this", "throw", "true", "try",
        "typealias", "typeof", "val", "var", "when", "while",
    ];
    if KEYWORDS.contains(&name) { format!("`{name}`") } else { name.to_owned() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_type_that_is_an_alternative_of_a_union_implements_it() {
        let schema = json!({ "$defs": {
            "Says": { "oneOf": [
                { "type": "object", "properties": { "kind": { "const": "closed" } }, "required": ["kind"] },
                { "$ref": "#/$defs/View", "type": "object", "properties": { "kind": { "const": "view" } }, "required": ["kind"] },
            ] },
            "View": { "type": "object", "properties": { "url": { "type": "string" }, "in": { "type": ["integer", "null"] } }, "required": ["url"] },
        } });
        let out = kotlin(&schema).unwrap();
        assert!(out.contains("data object SaysClosed : Says\n"), "{out}");
        assert!(out.contains("data class View(\n    val url: String,\n    val `in`: Long? = null,\n) : Says\n"), "{out}");
        assert!(out.contains("Case(\"view\", View::class, View.serializer()),"), "{out}");
    }

    #[test]
    fn words_that_would_open_a_block_comment_stay_in_line_comments() {
        let schema = json!({ "$defs": { "A": { "type": "object", "description": "For `/api/*`.\n\nMore.", "properties": {} } } });
        let out = kotlin(&schema).unwrap();
        assert!(out.contains("// For `/api/*`.\n//\n// More.\n"), "{out}");
    }
}
