//! Swift `Codable` types from the JSON schema of [`crate::schema`]. It covers only the shapes this contract
//! uses: objects, string enums, and `oneOf` unions tagged by a `const` property. An unknown tag or string
//! value decodes to `.unknown(String)`, so an older app keeps reading a newer server.

use serde_json::{Map, Value};
use std::fmt::Write;

/// Why the schema could not be turned into Swift: a shape this generator does not cover.
#[derive(Debug)]
pub struct SwiftError(pub String);

impl std::fmt::Display for SwiftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "swiftgen: {}", self.0)
    }
}

impl std::error::Error for SwiftError {}

impl From<std::fmt::Error> for SwiftError {
    fn from(e: std::fmt::Error) -> Self {
        SwiftError(e.to_string())
    }
}

type Result<T> = std::result::Result<T, SwiftError>;

fn unsupported<T>(what: String) -> Result<T> {
    Err(SwiftError(what))
}

/// `v[key]` without the panic: a missing key reads as `null`, as indexing a `Value` does.
fn at<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&Value::Null)
}

/// The Swift source for every definition of `schema`.
pub fn swift(schema: &Value) -> Result<String> {
    let Some(defs) = at(schema, "$defs").as_object() else {
        return unsupported("schema has no $defs".to_owned());
    };
    let mut out = String::from(
        "// Generated from crates/protocol by `cargo run -p protocol --bin gen`. Do not edit.\n\nimport Foundation\n",
    );
    for (name, def) in defs {
        emit_def(&mut out, name, def)?;
    }
    Ok(out)
}
fn emit_def(out: &mut String, name: &str, def: &Value) -> Result<()> {
    if let Some(alts) = at(def, "oneOf").as_array() {
        if alts.iter().all(|a| a.get("const").is_some() || a.get("enum").is_some()) {
            // A string enum where some values carry their own docs.
            let mut values: Vec<Value> = Vec::new();
            for a in alts {
                match a.get("const") {
                    Some(c) => values.push(c.clone()),
                    None => match at(a, "enum").as_array() {
                        Some(e) => values.extend(e.iter().cloned()),
                        None => return unsupported(format!("enum alternative of {name} is not a list: {a}")),
                    },
                }
            }
            emit_string_enum(out, name, def, &values)
        } else {
            emit_union(out, name, def, alts)
        }
    } else if let Some(values) = at(def, "enum").as_array() {
        emit_string_enum(out, name, def, values)
    } else if at(def, "type") == "object" {
        emit_struct(out, name, def, None)
    } else {
        unsupported(format!("unsupported definition {name}: {def}"))
    }
}

fn doc(out: &mut String, indent: &str, def: &Value) -> Result<()> {
    if let Some(d) = at(def, "description").as_str() {
        for line in d.lines() {
            writeln!(out, "{indent}/// {line}")?;
        }
    }
    Ok(())
}

/// The property every alternative pins with `const`.
fn tag_key(alts: &[Value]) -> Result<String> {
    let Some(first) = alts.first().and_then(|a| at(a, "properties").as_object()) else {
        return unsupported("union alternative must be an object".to_owned());
    };
    first
        .iter()
        .find(|(k, v)| v.get("const").is_some() && alts.iter().all(|a| at(at(a, "properties"), k.as_str()).get("const").is_some()))
        .map(|(k, _)| k.clone())
        .map_or_else(|| unsupported("union without a common const tag".to_owned()), Ok)
}

fn emit_union(out: &mut String, name: &str, def: &Value, alts: &[Value]) -> Result<()> {
    let tag = tag_key(alts)?;
    let mut cases: Vec<(String, String, String)> = Vec::new();
    for a in alts {
        let Some(wire) = at(at(at(a, "properties"), tag.as_str()), "const").as_str() else {
            return unsupported(format!("union alternative of {name} has a non-string {tag}: {a}"));
        };
        let case = camel(wire, false);
        // An alternative that holds a whole other type, beside its tag, is that type: it reads its own fields.
        let payload = match at(a, "$ref").as_str() {
            Some(_) if at(a, "properties").as_object().is_some_and(|p| p.len() > 1) => {
                return unsupported(format!("union alternative of {name} holds a type and fields of its own: {a}"));
            }
            Some(_) => swift_type(a)?.0,
            None => format!("{name}{}", camel(wire, true)),
        };
        cases.push((wire.to_owned(), case, payload));
    }
    for (a, (_, _, payload)) in alts.iter().zip(&cases).filter(|(a, _)| a.get("$ref").is_none()) {
        emit_struct(out, payload, a, Some(&tag))?;
    }
    out.push('\n');
    doc(out, "", def)?;
    writeln!(out, "public enum {name}: Codable, Sendable, Equatable {{")?;
    for (a, (_, case, payload)) in alts.iter().zip(&cases) {
        doc(out, "    ", a)?;
        writeln!(out, "    case {}({payload})", ident(case))?;
    }
    writeln!(out, "    /// A `{tag}` this app does not know yet.")?;
    writeln!(out, "    case unknown(String)\n")?;
    writeln!(out, "    private enum TagKey: String, CodingKey {{ case tag = \"{tag}\" }}\n")?;
    writeln!(out, "    public init(from decoder: any Decoder) throws {{")?;
    writeln!(out, "        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)")?;
    writeln!(out, "        switch tag {{")?;
    for (wire, case, payload) in &cases {
        writeln!(out, "        case \"{wire}\": self = .{}(try {payload}(from: decoder))", ident(case))?;
    }
    writeln!(out, "        default: self = .unknown(tag)\n        }}\n    }}\n")?;
    writeln!(out, "    public func encode(to encoder: any Encoder) throws {{")?;
    writeln!(out, "        var c = encoder.container(keyedBy: TagKey.self)")?;
    writeln!(out, "        switch self {{")?;
    for (wire, case, _) in &cases {
        writeln!(out, "        case .{}(let v): try c.encode(\"{wire}\", forKey: .tag); try v.encode(to: encoder)", ident(case))?;
    }
    writeln!(out, "        case .unknown(let t): try c.encode(t, forKey: .tag)\n        }}\n    }}\n}}")?;
    Ok(())
}

fn emit_string_enum(out: &mut String, name: &str, def: &Value, values: &[Value]) -> Result<()> {
    out.push('\n');
    doc(out, "", def)?;
    writeln!(out, "public enum {name}: Codable, Sendable, Equatable {{")?;
    let mut vals: Vec<&str> = Vec::new();
    for v in values {
        match v.as_str() {
            // The contract's own word for a value it does not know reads and writes as the case below, which every
            // enum has: a second case of that name would not compile.
            Some("unknown") => {}
            Some(s) => vals.push(s),
            None => return unsupported(format!("enum value of {name} is not a string: {v}")),
        }
    }
    for v in &vals {
        writeln!(out, "    case {}", ident(&camel(v, false)))?;
    }
    writeln!(out, "    /// A value this app does not know yet.\n    case unknown(String)\n")?;
    writeln!(out, "    public init(from decoder: any Decoder) throws {{")?;
    writeln!(out, "        let s = try decoder.singleValueContainer().decode(String.self)")?;
    writeln!(out, "        switch s {{")?;
    for v in &vals {
        writeln!(out, "        case \"{v}\": self = .{}", ident(&camel(v, false)))?;
    }
    writeln!(out, "        default: self = .unknown(s)\n        }}\n    }}\n")?;
    writeln!(out, "    public func encode(to encoder: any Encoder) throws {{\n        var c = encoder.singleValueContainer()")?;
    writeln!(out, "        switch self {{")?;
    for v in &vals {
        writeln!(out, "        case .{}: try c.encode(\"{v}\")", ident(&camel(v, false)))?;
    }
    writeln!(out, "        case .unknown(let s): try c.encode(s)\n        }}\n    }}\n}}")?;
    Ok(())
}

/// A struct of the object's properties; `skip` is the union tag, which the enum reads and writes.
fn emit_struct(out: &mut String, name: &str, def: &Value, skip: Option<&str>) -> Result<()> {
    let empty = Map::new();
    let props = at(def, "properties").as_object().unwrap_or(&empty);
    let required: Vec<&str> = at(def, "required").as_array().map(|r| r.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
    out.push('\n');
    if skip.is_none() {
        doc(out, "", def)?;
    }
    writeln!(out, "public struct {name}: Codable, Sendable, Equatable {{")?;
    let mut fields = Vec::new();
    for (key, schema) in props {
        if Some(key.as_str()) == skip {
            continue;
        }
        let (ty, nullable) = swift_type(schema)?;
        let optional = nullable || !required.contains(&key.as_str());
        let ty = if optional { format!("{ty}?") } else { ty };
        doc(out, "    ", schema)?;
        writeln!(out, "    public var {}: {ty}", ident(key))?;
        fields.push((key.clone(), ty));
    }
    let params: Vec<String> = fields.iter().map(|(k, t)| format!("{}: {t}{}", ident(k), if t.ends_with('?') { " = nil" } else { "" })).collect();
    writeln!(out, "\n    public init({}) {{", params.join(", "))?;
    for (k, _) in &fields {
        writeln!(out, "        self.{} = {}", ident(k), ident(k))?;
    }
    writeln!(out, "    }}\n}}")?;
    Ok(())
}

/// The Swift type of a property schema, and whether it admits `null`.
fn swift_type(s: &Value) -> Result<(String, bool)> {
    if let Some(r) = at(s, "$ref").as_str() {
        return Ok((r.rsplit('/').next().unwrap_or(r).to_owned(), false));
    }
    if let Some(any) = at(s, "anyOf").as_array() {
        let non_null: Vec<&Value> = any.iter().filter(|v| at(v, "type") != "null").collect();
        let [only] = non_null.as_slice() else {
            return unsupported(format!("unsupported anyOf {s}"));
        };
        return Ok((swift_type(only)?.0, non_null.len() < any.len()));
    }
    let (ty, nullable) = match at(s, "type") {
        Value::String(t) => (t.as_str(), false),
        Value::Array(ts) => {
            let non_null: Vec<&str> = ts.iter().filter_map(|t| t.as_str()).filter(|t| *t != "null").collect();
            let [only] = non_null.as_slice() else {
                return unsupported(format!("unsupported type list {s}"));
            };
            (*only, non_null.len() < ts.len())
        }
        _ => return unsupported(format!("property without a type {s}")),
    };
    let t = match ty {
        "string" => "String".to_owned(),
        "boolean" => "Bool".to_owned(),
        "number" => "Double".to_owned(),
        "integer" => match at(s, "format").as_str() {
            Some("uint64") => "UInt64",
            Some("uint32") => "UInt32",
            Some("int32") => "Int32",
            _ => "Int64",
        }
        .to_owned(),
        // An item that may be null stays optional inside the array, such as a gap in a chart's series.
        "array" => match swift_type(at(s, "items"))? {
            (item, true) => format!("[{item}?]"),
            (item, false) => format!("[{item}]"),
        },
        // A map keyed by strings, such as where each box of a routine's flow sits.
        "object" if at(s, "additionalProperties").is_object() => format!("[String: {}]", swift_type(at(s, "additionalProperties"))?.0),
        other => return unsupported(format!("unsupported type {other}")),
    };
    Ok((t, nullable))
}

/// `turn.snapshot` → `turnSnapshot` (or `TurnSnapshot` with `upper`).
fn camel(wire: &str, upper: bool) -> String {
    let mut out = String::new();
    let mut up = upper;
    for ch in wire.chars() {
        if ch == '.' || ch == '_' || ch == '-' {
            up = true;
        } else if up {
            out.extend(ch.to_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &["default", "case", "protocol", "class", "struct", "enum", "func", "var", "let", "in", "is", "as", "self", "Type", "where", "import", "return", "extension", "operator", "init", "deinit", "subscript", "repeat", "switch", "throw", "try", "true", "false", "nil", "static", "public", "private", "internal"];
    if KEYWORDS.contains(&name) { format!("`{name}`") } else { name.to_owned() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_contracts_own_unknown_makes_no_second_case_of_that_name() {
        let mut out = String::new();
        let values = [Value::from("done"), Value::from("unknown")];
        emit_string_enum(&mut out, "CheckedBy", &Value::Null, &values).unwrap();
        assert_eq!(out.matches("case unknown").count(), 1, "{out}");
        assert!(out.contains("default: self = .unknown(s)"), "{out}");
        assert!(out.contains("case .unknown(let s): try c.encode(s)"), "{out}");
    }
}
