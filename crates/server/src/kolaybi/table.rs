//! The table of KolayBi's tools, and the request a call of one makes.

use super::api::{Body, Request};
use anyhow::{Context, bail};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::OnceLock;

/// Rows asked for in a page when a call names no number: unpaged, a list comes whole, which can be years of invoices.
const PER_PAGE: u64 = 25;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tool {
    pub(super) name: String,
    pub(super) title: String,
    pub(super) description: String,
    method: String,
    path: String,
    pub(super) input: Value,
    /// How its fields go, as KolayBi's own examples of that address send them.
    #[serde(default)]
    body: Encoding,
    /// It answers with a file.
    #[serde(default)]
    pub(super) file: bool,
    /// Fields of the answer that are of no use to a bot, as a logo's bytes.
    #[serde(default)]
    drop: Vec<String>,
    /// It takes away what is there.
    #[serde(default)]
    pub(super) destroys: bool,
    /// The question of the card that asks before it runs; none runs as the bot's mode has it.
    #[serde(default)]
    pub(super) asks: Option<String>,
    /// The fields that make it ask, when it does not ask each time.
    #[serde(default)]
    asks_with: Vec<String>,
    /// The records that card names.
    #[serde(default)]
    pub(super) shows: Vec<Shown>,
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Encoding {
    #[default]
    Form,
    Json,
}

/// A record a card names: where it is read, and which of its fields say what it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shown {
    pub(super) path: String,
    pub(super) fields: Vec<String>,
    /// The list argument whose every entry names such a record.
    #[serde(default)]
    pub(super) each: Option<String>,
}

#[expect(clippy::expect_used, reason = "tools.json is embedded and a test parses it, so the parse cannot fail in a build that passed")]
pub(super) fn all() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(|| serde_json::from_str(include_str!("tools.json")).expect("tools.json is checked by its test"))
}

pub(super) fn named(name: &str) -> Option<&'static Tool> {
    all().iter().find(|t| t.name == name)
}

impl Tool {
    pub(super) fn reads(&self) -> bool {
        self.method == "GET"
    }

    /// Whether a card asks before it runs with `args`.
    pub(super) fn asks_for(&self, args: &Value) -> bool {
        self.asks.is_some() && (self.asks_with.is_empty() || self.asks_with.iter().any(|k| args.get(k).is_some_and(|v| !v.is_null())))
    }

    fn fields(&self) -> Option<&Map<String, Value>> {
        self.input.get("properties").and_then(Value::as_object)
    }

    /// The request `args` make. A field the tool does not have is refused rather than passed over: a filter that is
    /// silently dropped would give a list that looks like the answer. So is a value of another shape than the field's:
    /// a card says what a call does by reading those shapes, and must not pass over what KolayBi may still take.
    pub(super) fn request(&self, args: &Value) -> anyhow::Result<Request> {
        let none = Map::new();
        let args = match args {
            Value::Null => &none,
            Value::Object(o) => o,
            _ => bail!("the arguments are an object"),
        };
        let known = self.fields().context("the tool has no fields")?;
        let mut rest = Map::new();
        for (k, v) in args.iter().filter(|(_, v)| !v.is_null()) {
            if !known.contains_key(k) {
                bail!("{} has no field {k}; it has {}", self.name, known.keys().map(String::as_str).collect::<Vec<_>>().join(", "));
            }
            if let Some(schema) = known.get(k) {
                fits(k, schema, v)?;
            }
            if !named_in(&self.path, k) {
                rest.insert(k.clone(), v.clone());
            }
        }
        let needed = self.input.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        if let Some(missing) = needed.into_iter().find(|k| args.get(*k).is_none_or(Value::is_null)) {
            bail!("{missing} is needed");
        }
        let path = filled(&self.path, args)?;
        if self.reads() {
            if known.contains_key("per_page") {
                rest.entry("per_page").or_insert(PER_PAGE.into());
                rest.entry("page").or_insert(1.into());
            }
            return Ok(Request { method: Method::GET, path, query: pairs(&rest), body: Body::None });
        }
        let method: Method = self.method.parse().context("the table names a method")?;
        let body = match self.body {
            _ if method == Method::DELETE => Body::None,
            Encoding::Json => Body::Json(Value::Object(rest)),
            Encoding::Form => Body::Form(pairs(&rest)),
        };
        Ok(Request { method, path, query: Vec::new(), body })
    }

    /// Takes the fields of no use out of an answer, with the words KolayBi repeats on each.
    pub(super) fn trim(&self, answer: &mut Value) {
        if let Some(o) = answer.as_object_mut() {
            o.retain(|k, v| !matches!(k.as_str(), "success" | "code" | "description") && !v.is_null());
        }
        for field in &self.drop {
            match answer.get_mut("data") {
                Some(Value::Array(rows)) => rows.iter_mut().filter_map(Value::as_object_mut).for_each(|r| drop(r.remove(field))),
                Some(Value::Object(o)) => drop(o.remove(field)),
                _ => {}
            }
        }
    }
}

/// Whether `v` has the shape `schema` gives the field `name`, down to what is inside it. A number may come as text, as
/// models write ids; one of a few choices is exactly one of them.
fn fits(name: &str, schema: &Value, v: &Value) -> anyhow::Result<()> {
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        if choices.contains(v) {
            return Ok(());
        }
        bail!("{name} is one of {}", choices.iter().map(Value::to_string).collect::<Vec<_>>().join(", "));
    }
    let kind = schema.get("type").and_then(Value::as_str).unwrap_or_default();
    let right = match (kind, v) {
        ("integer", Value::Number(n)) => n.is_i64() || n.is_u64(),
        ("integer", Value::String(s)) => s.trim().parse::<i64>().is_ok(),
        ("number", Value::String(s)) => s.trim().parse::<f64>().is_ok_and(f64::is_finite),
        ("number", Value::Number(_)) | ("string", Value::String(_) | Value::Number(_)) | ("boolean", Value::Bool(_)) => true,
        ("array", Value::Array(items)) => {
            let item = schema.get("items").unwrap_or(&Value::Null);
            for (i, v) in items.iter().enumerate() {
                fits(&format!("{name}[{i}]"), item, v)?;
            }
            true
        }
        ("object", Value::Object(o)) => {
            let known = schema.get("properties").and_then(Value::as_object).context("the field has no fields")?;
            for (k, v) in o.iter().filter(|(_, v)| !v.is_null()) {
                fits(&format!("{name}.{k}"), known.get(k).with_context(|| format!("{name} has no field {k}"))?, v)?;
            }
            let needed = schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            if let Some(missing) = needed.into_iter().find(|k| o.get(*k).is_none_or(Value::is_null)) {
                bail!("{name}.{missing} is needed");
            }
            true
        }
        _ => false,
    };
    if !right {
        bail!("{name} is not {} {kind}", if matches!(kind, "integer" | "array" | "object") { "an" } else { "a" });
    }
    Ok(())
}

/// Whether `path` takes the argument `key`.
pub(super) fn named_in(path: &str, key: &str) -> bool {
    path.split('/').any(|p| p.strip_prefix('{').and_then(|p| p.strip_suffix('}')) == Some(key))
}

/// `path` with its `{names}` taken from `args`. An id is letters, digits, `-` and `_`, so it stays one part of the
/// address and leads nowhere else in the API.
pub(super) fn filled(path: &str, args: &Map<String, Value>) -> anyhow::Result<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        let Some(key) = part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) else {
            parts.push(part.to_owned());
            continue;
        };
        let id = match args.get(key) {
            Some(Value::String(s)) => s.trim().to_owned(),
            Some(Value::Number(n)) => n.to_string(),
            _ => bail!("{key} is needed"),
        };
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            bail!("{key} is an id as KolayBi gives it");
        }
        parts.push(id);
    }
    Ok(parts.join("/"))
}

/// Fields as an address or a form carries them: what is inside a list or an object is named `outer[inner]`, and a yes
/// or no is 1 or 0.
fn pairs(fields: &Map<String, Value>) -> Vec<(String, String)> {
    fn put(out: &mut Vec<(String, String)>, name: String, v: &Value) {
        match v {
            Value::Null => {}
            Value::Bool(b) => out.push((name, u8::from(*b).to_string())),
            Value::Number(n) => out.push((name, n.to_string())),
            Value::String(s) => out.push((name, s.clone())),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| put(out, format!("{name}[{i}]"), v)),
            Value::Object(o) => o.iter().for_each(|(k, v)| put(out, format!("{name}[{k}]"), v)),
        }
    }
    let mut out = Vec::new();
    fields.iter().for_each(|(k, v)| put(&mut out, k.clone(), v));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_tool_of_the_table_can_be_called_and_the_grave_ones_ask() {
        let mut seen = std::collections::HashSet::new();
        for t in all() {
            assert!(seen.insert(&t.name), "{} twice", t.name);
            let fields = t.fields().unwrap();
            for key in t.path.split('/').filter_map(|p| p.strip_prefix('{')?.strip_suffix('}')) {
                let needed = t.input["required"].as_array().unwrap();
                assert!(fields.contains_key(key) && needed.contains(&json!(key)), "{}: {key}", t.name);
            }
            assert!(!t.destroys || t.asks.is_some(), "{} takes away without asking", t.name);
            assert!(!t.reads() || t.asks.is_none(), "{} only reads", t.name);
            assert_eq!(t.asks.is_some(), !t.shows.is_empty(), "{}: a card names what it is about", t.name);
            for s in &t.shows {
                assert!(s.fields.iter().all(|f| f.starts_with('/')) && s.each.as_ref().is_none_or(|e| fields.contains_key(e)), "{}", t.name);
            }
            assert!(t.asks_with.iter().all(|k| t.asks.is_some() && fields.contains_key(k)), "{}", t.name);
            if let Some(asks) = &t.asks {
                assert!(super::super::ask::question(asks).is_some(), "{}: no question {asks}", t.name);
            }
        }
        for grave in ["send_e_document", "cancel_e_document", "delete_invoice", "map_online_bank_transaction", "transfer_between_associates"] {
            assert!(named(grave).unwrap().asks.is_some(), "{grave}");
        }
    }

    #[test]
    fn a_call_becomes_the_request_the_api_takes() {
        let r = named("list_online_bank_transactions").unwrap().request(&json!({ "bank_id": "64e7", "is_mapped": false, "page": 2 })).unwrap();
        assert_eq!(r.path, "online_bank/banks/64e7/transactions");
        let mut query = r.query.clone();
        query.sort();
        assert_eq!(query, [("is_mapped", "0"), ("page", "2"), ("per_page", "25")].map(|(k, v)| (k.to_owned(), v.to_owned())));

        let args = json!({ "document_id": 18, "vehicle": { "trailers": [{ "plate_number": "34 A 1" }] }, "shipment_include": true });
        let Body::Form(mut form) = named("prepare_e_document").unwrap().request(&args).unwrap().body else { panic!("a form") };
        form.sort();
        assert_eq!(form, [("document_id", "18"), ("shipment_include", "1"), ("vehicle[trailers][0][plate_number]", "34 A 1")].map(|(k, v)| (k.to_owned(), v.to_owned())));

        let r = named("map_online_bank_transaction").unwrap().request(&json!({ "transaction_id": "66d0", "vault_id": 12, "invoices": [{ "id": 1, "amount": 2.5 }] })).unwrap();
        assert!(r.path.ends_with("66d0/map") && r.body == Body::Json(json!({ "vault_id": 12, "invoices": [{ "id": 1, "amount": 2.5 }] })));
    }

    #[test]
    fn a_wrong_field_or_an_id_that_leads_elsewhere_is_refused() {
        let get = named("get_invoice").unwrap();
        for id in [json!("18/../../companies"), json!("18?x=1"), json!(""), json!([18]), json!("..")] {
            assert!(get.request(&json!({ "document_id": id })).is_err(), "{id}");
        }
        assert!(get.request(&json!({})).unwrap_err().to_string().contains("document_id is needed"));
        assert!(named("list_invoices").unwrap().request(&json!({ "customer": 1 })).unwrap_err().to_string().contains("associate_id"));
    }

    #[test]
    fn a_value_a_card_could_not_show_is_refused() {
        let map = named("map_online_bank_transaction").unwrap();
        let entry = json!({ "id": 1, "amount": 2.5 });
        for invoices in [json!({ "0": entry }), json!("[]"), json!([{ "id": 1 }]), json!([{ "id": 1, "amount": 2, "note": "x" }]), json!([1])] {
            assert!(map.request(&json!({ "transaction_id": "66d0", "vault_id": 12, "invoices": invoices })).is_err(), "{invoices}");
        }
        let transfer = |way: Value| json!({ "associate_id": 1, "destination_associate_id": 2, "amount": "10.5", "currency": "try", "cash_flow_direction": way });
        let tool = named("transfer_between_associates").unwrap();
        for way in [json!("1"), json!(-1.0), json!(0), json!(5)] {
            assert!(tool.request(&transfer(way.clone())).is_err(), "{way}");
        }
        assert!(tool.request(&transfer(json!(-1))).is_ok());
    }

    #[test]
    fn preparing_asks_only_when_it_says_where_the_document_goes_or_is_paid() {
        let prepare = named("prepare_e_document").unwrap();
        assert!(!prepare.asks_for(&json!({ "document_id": 18, "receiver_email": null })));
        assert!(prepare.asks_for(&json!({ "document_id": 18, "receiver_email": "a@example.com" })));
        assert!(named("convert_order_to_invoice").unwrap().asks_for(&json!({ "document_id": 1, "receiver_email": "a@example.com" })));
        assert!(named("send_e_document").unwrap().asks_for(&json!({ "document_id": 18 })));
    }

    #[test]
    fn an_answer_loses_what_a_bot_has_no_use_for() {
        let mut v = json!({ "data": [{ "name": "ACME", "logo": "iVBOR" }], "success": true, "message": "ok", "description": "ok" });
        named("get_company").unwrap().trim(&mut v);
        assert_eq!(v, json!({ "data": [{ "name": "ACME" }], "message": "ok" }));
    }
}
