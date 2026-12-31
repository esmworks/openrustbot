//! DİA, a Turkish ERP, read through its web service, which this server calls itself as DİA has no tool server.
//!
//! The tools only read. DİA has hundreds of services with regular names, so rather than a tool for each there is one
//! for its lists and one for its records, which take the service's name; the name's ending says that it reads, and no
//! other is sent. What adds, changes or deletes books in the company's accounts, and what those services take is told
//! only in documentation DİA keeps behind a sign-in, so none is offered on a guess.

mod api;

pub use api::Sessions;
use crate::App;
use crate::connections::{Row, StoredTool};
use anyhow::{Context, bail};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

pub const CATALOG: &str = "dia";

/// What the connection keeps beside the API key, by the names its form sends them under.
const SERVER: &str = "Server";
const USERNAME: &str = "Username";
const PASSWORD: &str = "Password";
#[cfg(test)]
pub(crate) const FIELDS: [&str; 3] = [SERVER, USERNAME, PASSWORD];

/// Rows of a list when a call names no number, and the most it may ask for: whole, a list can be years of invoices.
const ROWS: u32 = 25;
const ROWS_MAX: u32 = 1000;

/// How a filter compares. DİA also has IN and NOT IN, but how it wants their values is told only behind its sign-in, and
/// values written wrongly may give an empty list that reads as an answer.
const OPERATORS: [&str; 6] = ["=", "!", "<", ">", "<=", ">="];

/// How the names of the services that list and that read one record end.
const LISTS: [&str; 3] = ["_listele", "_listele_ayrintili", "_listele_sontarih"];
const GETS: [&str; 1] = ["_getir"];

pub fn tools() -> Vec<StoredTool> {
    let tool = |name: &str, title: &str, description: &str, properties: Value, required: Value| {
        let input = json!({ "type": "object", "properties": properties, "required": required });
        crate::gmail::here_tool(name, title, description, input, json!({ "readOnlyHint": true, "destructiveHint": false, "openWorldHint": true }))
    };
    let company = json!({ "type": "integer", "description": "The company's code (firmakodu), as list_companies gives it." });
    let period = json!({ "type": "integer", "description": "The period's code (donemkodu), as list_companies gives it; the current period when left out." });
    let params = json!({ "type": "object", "description": "Settings of the service's own, as DİA names them; seldom needed." });
    vec![
        tool(
            "list_companies",
            "List companies and periods",
            "The companies in DİA this user may see, each with its code (firmakodu), periods (donemler), branches and warehouses. Call it first: the other tools take a company's code.",
            json!({}),
            json!([]),
        ),
        tool(
            "list_records",
            "List records",
            "Rows of one of DİA's lists. The service names the list: scf_carikart_listele (customers and suppliers, with their balance: bakiye, and ba, (B) when they owe the company and (A) when it owes them), \
             scf_stokkart_listele (stock items), scf_stokkart_hareket_listele (stock movements), scf_hizmetkart_listele (services sold or bought), scf_fatura_listele (invoices), scf_siparis_listele (orders), \
             scf_fatura_listele_ayrintili, scf_siparis_listele_ayrintili, scf_irsaliye_listele_ayrintili and scf_malzeme_fisi_listele_ayrintili (invoices, orders, waybills and stock slips, a row for each line), \
             scf_kasakart_listele and scf_kasakart_hareket_listele (cash accounts and their movements), scf_kk_tahsilat_listele (card collections), bcs_bankahesabi_listele (bank accounts), \
             bcs_banka_fisi_listele_ayrintili (bank slips), bcs_ceksenet_listele (cheques and notes), sis_doviz_kuru_listele_sontarih (latest exchange rates). DİA has others, named the same way: any that ends in _listele, \
             _listele_ayrintili or _listele_sontarih works. turuack says a document's kind in words, durum is A for active and P for passive, _cdate is when a record was made. \
             The fields of a record are at https://doc.dia.com.tr/doku.php?id=gelistirici:models:scf_carikart_model, and so on for scf_stokkart, scf_fatura, scf_siparis. \
             DİA may count calls against the company's kontör: filter, name the columns you need, and don't repeat a call whose answer you have.",
            json!({
                "service": { "type": "string", "description": "The list's service, as scf_carikart_listele." },
                "company": company,
                "period": period,
                "filters": {
                    "type": "array",
                    "description": "Rows that match all of these.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "field": { "type": "string", "description": "A field of the rows, as unvan or tarih." },
                            "operator": { "type": "string", "enum": OPERATORS, "description": "! is not equal. For any of several values, make a call for each." },
                            "value": { "type": "string", "description": "Dates are YYYY-MM-DD." },
                        },
                        "required": ["field", "operator", "value"],
                    },
                },
                "sorts": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "field": { "type": "string" }, "direction": { "type": "string", "enum": ["ASC", "DESC"] } },
                        "required": ["field", "direction"],
                    },
                },
                "columns": { "type": "array", "items": { "type": "string" }, "description": "Only these fields of each row; all when left out, which can be over a hundred. _key is what get_record takes." },
                "limit": { "type": "integer", "description": format!("Rows to give, {ROWS} when left out and at most {ROWS_MAX}.") },
                "offset": { "type": "integer", "description": "Rows to pass over, to go on where the last answer ended." },
                "params": params,
            }),
            json!(["service", "company"]),
        ),
        tool(
            "get_record",
            "Read a record",
            "One record whole, with its lines (m_kalemler) where it has them: scf_carikart_getir, scf_stokkart_getir, scf_fatura_getir, scf_siparis_getir, and so on, the list's name with _getir in place of _listele.",
            json!({
                "service": { "type": "string", "description": "The record's service, as scf_fatura_getir." },
                "company": company,
                "period": period,
                "key": { "type": "string", "description": "The record's _key, as list_records gives it." },
                "params": params,
            }),
            json!(["service", "company", "key"]),
        ),
        tool("get_kontor", "See the kontör left", "How much kontör the company has left at DİA (kontorsayisi).", json!({}), json!([])),
    ]
}

/// A whole number, also when it came as text, as models write codes.
struct Whole(i64);

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let whole = match Value::deserialize(d)? {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        whole.map(Whole).ok_or_else(|| serde::de::Error::custom("a code or a key is a whole number"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    field: String,
    operator: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sort {
    field: String,
    direction: String,
}

/// What a call names. A field no tool has is refused rather than passed over: a filter silently dropped would give a
/// list that looks like the answer.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    service: String,
    company: Whole,
    period: Option<Whole>,
    #[serde(default)]
    filters: Vec<Filter>,
    #[serde(default)]
    sorts: Vec<Sort>,
    #[serde(default)]
    columns: Vec<String>,
    limit: Option<u32>,
    offset: Option<u32>,
    #[serde(default)]
    params: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    service: String,
    company: Whole,
    period: Option<Whole>,
    key: Whole,
    #[serde(default)]
    params: Map<String, Value>,
}

/// The module of a service whose name ends as one of `endings`.
fn module<'a>(service: &'a str, endings: &[&str]) -> anyhow::Result<&'a str> {
    let named = service.len() <= 100 && service.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let what = endings.iter().find_map(|e| service.strip_suffix(e)).and_then(|s| s.split_once('_')).filter(|(m, rest)| named && m.len() >= 3 && !rest.is_empty());
    match what {
        Some((module, _)) => Ok(module),
        None => bail!("{service:?} is not a service this tool calls: the name ends in {}. DİA's records cannot be added, changed or deleted here.", endings.join(", ")),
    }
}

fn place(company: &Whole, period: Option<&Whole>) -> Map<String, Value> {
    let mut fields = Map::from_iter([("firma_kodu".to_owned(), json!(company.0))]);
    if let Some(p) = period {
        fields.insert("donem_kodu".into(), json!(p.0));
    }
    fields
}

/// The module, the service and the fields a call of [`tools`] asks DİA for.
fn request(name: &str, args: &Value) -> anyhow::Result<(String, String, Map<String, Value>)> {
    // An optional field given as null is one left out.
    let args: Map<String, Value> = args.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
    match name {
        "list_companies" => Ok(("sis".into(), "sis_yetkili_firma_donem_sube_depo".into(), Map::new())),
        "get_kontor" => Ok(("sis".into(), "sis_kontor_sorgula".into(), Map::new())),
        "list_records" => {
            let List { service, company, period, filters, sorts, columns, limit, offset, mut params } = serde_json::from_value(args.into())?;
            let limit = limit.unwrap_or(ROWS);
            if limit == 0 || limit > ROWS_MAX {
                bail!("limit is 1 to {ROWS_MAX}; go on with offset for more");
            }
            if let Some(f) = filters.iter().find(|f| !OPERATORS.contains(&f.operator.as_str())) {
                bail!("a filter's operator is one of {}, not {:?}", OPERATORS.join(" "), f.operator);
            }
            if let Some(f) = filters.iter().find(|f| f.value.is_array() || f.value.is_object()) {
                bail!("the filter on {} takes one value; for any of several, make a call for each", f.field);
            }
            let mut fields = place(&company, period.as_ref());
            let filters: Vec<Value> = filters
                .into_iter()
                .map(|f| json!({ "field": f.field, "operator": f.operator, "value": f.value.as_str().map_or_else(|| f.value.to_string(), str::to_owned) }))
                .collect();
            let sorts: Vec<Value> = sorts.into_iter().map(|s| json!({ "field": s.field, "sorttype": s.direction })).collect();
            if !columns.is_empty() {
                params.insert("selectedcolumns".into(), json!(columns));
            }
            fields.extend([("limit".to_owned(), json!(limit)), ("offset".to_owned(), json!(offset.unwrap_or(0)))]);
            for (k, v) in [("filters", Value::from(filters)), ("sorts", Value::from(sorts)), ("params", Value::from(params))] {
                if !v.as_array().is_some_and(Vec::is_empty) && !v.as_object().is_some_and(Map::is_empty) {
                    fields.insert(k.into(), v);
                }
            }
            Ok((module(&service, &LISTS)?.to_owned(), service, fields))
        }
        "get_record" => {
            let Get { service, company, period, key, params } = serde_json::from_value(args.into())?;
            let mut fields = place(&company, period.as_ref());
            fields.insert("key".into(), json!(key.0));
            if !params.is_empty() {
                fields.insert("params".into(), params.into());
            }
            Ok((module(&service, &GETS)?.to_owned(), service, fields))
        }
        _ => bail!("no tool {name}"),
    }
}

/// Whether DİA takes the connection's sign-in: its companies are asked for in a session it gives now. One it gave before
/// may live on after the password was changed there, and would say that all is well.
pub(crate) async fn works(app: &App, row: &Row, key: &str) -> Result<(), crate::mcp_client::Failure> {
    // In DİA's words, a wrong password too: there is no sign-in page to offer, only a reason to act on.
    let refused = |e: api::Refused| crate::mcp_client::Failure::Other(e.to_string());
    let api = api::Api::of(app, row, key, true).map_err(refused)?;
    app.connections.dia.leave(&row.id).await;
    match api.ask("sis", "sis_yetkili_firma_donem_sube_depo", Map::new()).await {
        Ok(_) => Ok(()),
        // A sign-in DİA takes and then answers nothing in, as with a key it does not know, is not one that works.
        Err(e) => Err(refused(e)),
    }
}

/// Runs one of [`tools`].
pub async fn call(app: &App, row: &Row, key: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    let (module, service, fields) = request(name, args)?;
    let limit = fields.get("limit").and_then(Value::as_u64);
    let api = api::Api::of(app, row, key, false).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut answer = api.ask(&module, &service, fields).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let o = answer.as_object_mut().context("DİA gave no answer")?;
    o.remove("code");
    // A full page reads as the whole list unless it is said that more may follow.
    if limit.is_some_and(|most| o.get("result").and_then(Value::as_array).is_some_and(|rows| rows.len() as u64 >= most)) {
        o.insert("note".into(), json!("There may be more rows: go on with offset."));
    }
    Ok(answer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_services_that_read_are_called() {
        assert_eq!(module("scf_carikart_listele", &LISTS).unwrap(), "scf");
        assert_eq!(module("bcs_banka_fisi_listele_ayrintili", &LISTS).unwrap(), "bcs");
        assert_eq!(module("scf_fatura_getir", &GETS).unwrap(), "scf");
        for service in [
            "scf_carikart_ekle", "scf_carikart_guncelle", "scf_fatura_sil", "scf_fatura_listele_sil", "logout", "login", "_listele", "scf_listele", "scf/../sis_x_listele",
            "SCF_CARIKART_LISTELE", "scf_fatura_getir", "",
        ] {
            assert!(module(service, &LISTS).is_err(), "{service}");
        }
        assert!(module("scf_fatura_listele", &GETS).is_err());
    }

    #[test]
    fn a_call_becomes_the_request_dia_takes() {
        let args = json!({
            "service": "scf_carikart_listele", "company": "34", "filters": [{ "field": "durum", "operator": "=", "value": "A" }, { "field": "bakiye", "operator": ">", "value": 10 }],
            "sorts": [{ "field": "unvan", "direction": "ASC" }], "columns": ["_key", "unvan"], "offset": 25, "period": null,
        });
        let (module, service, fields) = request("list_records", &args).unwrap();
        assert_eq!((module.as_str(), service.as_str()), ("scf", "scf_carikart_listele"));
        assert_eq!(
            Value::from(fields),
            json!({
                "firma_kodu": 34, "limit": 25, "offset": 25, "params": { "selectedcolumns": ["_key", "unvan"] }, "sorts": [{ "field": "unvan", "sorttype": "ASC" }],
                "filters": [{ "field": "durum", "operator": "=", "value": "A" }, { "field": "bakiye", "operator": ">", "value": "10" }],
            })
        );
        let (_, _, fields) = request("get_record", &json!({ "service": "scf_fatura_getir", "company": 34, "period": 2, "key": "9223365439785136625" })).unwrap();
        assert_eq!(Value::from(fields), json!({ "firma_kodu": 34, "donem_kodu": 2, "key": 9223365439785136625_i64 }));
    }

    #[test]
    fn what_a_call_cannot_mean_is_refused() {
        let list = |more: Value| {
            let mut args = json!({ "service": "scf_carikart_listele", "company": 1 });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            request("list_records", &args)
        };
        assert!(list(json!({})).is_ok());
        for wrong in [json!({ "filter": [] }), json!({ "limit": 0 }), json!({ "limit": 5000 }), json!({ "company": "acme" }), json!({ "filters": [{ "field": "unvan", "like": "x" }] }),
            json!({ "filters": [{ "field": "durum", "operator": "IN", "value": "A,P" }] }), json!({ "filters": [{ "field": "durum", "operator": "=", "value": ["A", "P"] }] })] {
            assert!(list(wrong.clone()).is_err(), "{wrong}");
        }
    }

    /// The tools say that DİA may count calls against the company's kontör, which is not known of any one call. They
    /// are not held as ones that spend credits are: that would ask before each row read, and keep routines from them.
    #[test]
    fn the_tools_read_without_asking() {
        assert!(tools().iter().all(StoredTool::reads_unasked));
    }
}
