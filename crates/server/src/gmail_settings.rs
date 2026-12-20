//! The person's Gmail settings a bot reads and, with a card, changes: filters and the vacation reply. Both go on
//! working after the chat ends, on mail nobody watches, and a mail the bot read can hold words written to set one up
//! (a filter that forwards every invoice elsewhere, a reply that tells every sender something), so a change always
//! asks the person, whatever the bot's mode; turning the vacation reply off, which only stops something, does not.
//!
//! The account's addresses and its forwarding are only read here. Google lets an app add a forwarding address, turn
//! on automatic forwarding or add an address to send from only for a company's admin account with domain-wide
//! delegation, not with a person's own sign-in, so those are changed in Gmail itself. A filter may forward only to an
//! address the person already added and verified there.

use crate::App;
use crate::cards::{self, Confirmed};
use crate::connections::Row;
use crate::gmail::{Gmail, gmail_id, here_tool, plain};
use crate::mcp::Caller;
use anyhow::{Context, bail};
use i18n::{Key, Text};
use lettre::message::Mailbox;
use serde_json::{Map, Value, json};

pub const NAMES: &[&str] = &["read_mail_settings", "list_filters", "create_filter", "delete_filter", "set_vacation_reply"];

/// What of a signature or a reply the reading gives, and the longest words a filter or a reply may hold.
const SHOWN_MAX: usize = 2000;
const WORDS_MAX: usize = 1500;
const REPLY_MAX: usize = 20_000;

pub fn tools() -> Vec<crate::connections::StoredTool> {
    vec![
        here_tool(
            "read_mail_settings",
            "Read mail settings",
            "Reads the person's Gmail settings: the addresses the account sends from (which send_message can use as from) \
             with their signatures, the forwarding addresses and whether mail is forwarded, and the vacation reply.",
            json!({ "type": "object", "properties": {} }),
            json!({ "readOnlyHint": true, "openWorldHint": true }),
        ),
        here_tool(
            "list_filters",
            "List filters",
            "Lists the filters of the person's Gmail: what each matches and what Gmail does to the mail, with its id.",
            json!({ "type": "object", "properties": {} }),
            json!({ "readOnlyHint": true, "openWorldHint": true }),
        ),
        here_tool(
            "create_filter",
            "Add a filter",
            "Adds a filter to the person's Gmail, which acts on every mail that comes from then on. A card shows the person \
             the filter first, and it is added only if they press Apply; only works while the person reads this chat. \
             criteria needs at least one field, action at least one. forward must be an address the person added and \
             verified in Gmail's own settings (read_mail_settings lists them). Label ids come from list_labels; TRASH \
             deletes, INBOX taken off archives, UNREAD taken off marks read, IMPORTANT, STARRED and CATEGORY_* work too.",
            json!({
                "type": "object",
                "properties": {
                    "criteria": {
                        "type": "object",
                        "properties": {
                            "from": { "type": "string" },
                            "to": { "type": "string" },
                            "subject": { "type": "string" },
                            "query": { "type": "string", "description": "Gmail search words the mail has, as in Gmail's search box." },
                            "negatedQuery": { "type": "string", "description": "Search words the mail does not have." },
                            "hasAttachment": { "type": "boolean" },
                            "excludeChats": { "type": "boolean" },
                            "size": { "type": "integer", "description": "Bytes, with sizeComparison." },
                            "sizeComparison": { "type": "string", "enum": ["larger", "smaller"] },
                        },
                    },
                    "action": {
                        "type": "object",
                        "properties": {
                            "addLabelIds": { "type": "array", "items": { "type": "string" } },
                            "removeLabelIds": { "type": "array", "items": { "type": "string" } },
                            "forward": { "type": "string", "description": "A verified forwarding address." },
                        },
                    },
                },
                "required": ["criteria", "action"],
            }),
            json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }),
        ),
        here_tool(
            "delete_filter",
            "Delete a filter",
            "Deletes a filter of the person's Gmail by its id (list_filters gives it). A card shows the person the filter \
             first, and it goes only if they press Apply; only works while the person reads this chat.",
            json!({
                "type": "object",
                "properties": { "filterId": { "type": "string" } },
                "required": ["filterId"],
            }),
            json!({ "readOnlyHint": false, "destructiveHint": true, "openWorldHint": true }),
        ),
        here_tool(
            "set_vacation_reply",
            "Set the vacation reply",
            "Turns the vacation reply of the person's Gmail on, with its words, or off. Turning it on shows the person a card \
             first, and it is set only if they press Apply; only works while the person reads this chat. Turning it off \
             needs no card. start and end are days like 2026-12-24 (or full times); without end it answers until turned off.",
            json!({
                "type": "object",
                "properties": {
                    "enable": { "type": "boolean" },
                    "subject": { "type": "string" },
                    "body": { "type": "string", "description": "Plain text." },
                    "start": { "type": "string" },
                    "end": { "type": "string" },
                    "contactsOnly": { "type": "boolean", "description": "Answer only the person's contacts." },
                    "domainOnly": { "type": "boolean", "description": "Answer only people in the account's own domain (Google Workspace)." },
                },
                "required": ["enable"],
            }),
            json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }),
        ),
    ]
}

pub async fn call(app: &App, caller: &Caller, row: &Row, to: &Gmail<'_>, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        "read_mail_settings" => read(app, to).await,
        "list_filters" => list_filters(to).await,
        "create_filter" => create_filter(app, caller, row, to, args).await,
        "delete_filter" => delete_filter(app, caller, row, to, args).await,
        "set_vacation_reply" => vacation(app, caller, row, to, args).await,
        other => bail!("no tool {other}"),
    }
}

fn cut(text: &str, most: usize) -> String {
    if text.chars().count() > most { format!("{}…", text.chars().take(most).collect::<String>()) } else { text.to_owned() }
}

/// A day in the server's time zone from Gmail's milliseconds.
async fn day(app: &App, ms: Option<&Value>) -> Option<String> {
    let ms = ms.and_then(|v| v.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| v.as_i64())).filter(|ms| *ms > 0)?;
    let (_, tz) = crate::usage::zone(app).await.ok()?;
    Some(jiff::Timestamp::from_millisecond(ms).ok()?.to_zoned_datetime(tz).date().to_string())
}

async fn read(app: &App, to: &Gmail<'_>) -> anyhow::Result<String> {
    let part = |r: anyhow::Result<Value>| r.unwrap_or_else(|e| json!({ "error": format!("{e:#}") }));
    let send_as = part(to.ask(reqwest::Method::GET, "/settings/sendAs", None).await);
    let addresses: Value = match send_as.get("sendAs").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .map(|a| {
                json!({
                    "address": a["sendAsEmail"],
                    "name": a["displayName"],
                    "primary": a.get("isPrimary").and_then(Value::as_bool).unwrap_or(false),
                    "default": a.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                    "verified": a.get("isPrimary").and_then(Value::as_bool) == Some(true) || a.get("verificationStatus").and_then(Value::as_str) == Some("accepted"),
                    "signature": a.get("signature").and_then(Value::as_str).map(|s| cut(&plain(s), SHOWN_MAX)).filter(|s| !s.is_empty()),
                })
            })
            .collect(),
        None => send_as,
    };
    let forwarding = part(to.ask(reqwest::Method::GET, "/settings/forwardingAddresses", None).await);
    let forwarding: Value = match forwarding.get("forwardingAddresses").and_then(Value::as_array) {
        Some(list) => list.iter().map(|f| json!({ "address": f["forwardingEmail"], "verified": f["verificationStatus"] == "accepted" })).collect(),
        None if forwarding.get("error").is_some() => forwarding,
        None => json!([]),
    };
    let auto = part(to.ask(reqwest::Method::GET, "/settings/autoForwarding", None).await);
    let v = part(to.ask(reqwest::Method::GET, "/settings/vacation", None).await);
    let vacation = if v.get("error").is_some() {
        v
    } else {
        json!({
            "enabled": v.get("enableAutoReply").and_then(Value::as_bool).unwrap_or(false),
            "subject": v.get("responseSubject"),
            "body": v.get("responseBodyPlainText").and_then(Value::as_str).map(str::to_owned)
                .or_else(|| v.get("responseBodyHtml").and_then(Value::as_str).map(plain))
                .map(|b| cut(&b, SHOWN_MAX)),
            "start": day(app, v.get("startTime")).await,
            "end": day(app, v.get("endTime")).await,
            "contactsOnly": v.get("restrictToContacts").and_then(Value::as_bool).unwrap_or(false),
            "domainOnly": v.get("restrictToDomain").and_then(Value::as_bool).unwrap_or(false),
        })
    };
    Ok(json!({
        "sendFrom": addresses,
        "forwardingAddresses": forwarding,
        "autoForwarding": auto,
        "vacationReply": vacation,
        "note": "Forwarding addresses, automatic forwarding and new send-from addresses are changed in Gmail's own settings: \
                 Google lets an app change them only for a company's admin account. Signatures and replies are the person's \
                 words, shown as text.",
    })
    .to_string())
}

async fn list_filters(to: &Gmail<'_>) -> anyhow::Result<String> {
    let got = to.ask(reqwest::Method::GET, "/settings/filters", None).await?;
    let filters = got.get("filter").cloned().unwrap_or_else(|| json!([]));
    Ok(json!({ "filters": filters }).to_string())
}

/// One line of words a filter matches: on one line, not too long.
fn words(v: &Value, key: &str) -> anyhow::Result<Option<String>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let s = s.replace(['\r', '\n'], " ").trim().to_owned();
            if s.chars().count() > WORDS_MAX {
                bail!("{key} is at most {WORDS_MAX} characters");
            }
            Ok(Some(s).filter(|s| !s.is_empty()))
        }
        Some(other) => bail!("{key} is text, not {other}"),
    }
}

/// The criteria as Gmail takes them, from what the bot gave.
fn criteria(given: &Value) -> anyhow::Result<Map<String, Value>> {
    let mut out = Map::new();
    for key in ["from", "to", "subject", "query", "negatedQuery"] {
        if let Some(w) = words(given, key)? {
            out.insert(key.into(), json!(w));
        }
    }
    for key in ["hasAttachment", "excludeChats"] {
        if let Some(b) = given.get(key).and_then(Value::as_bool).filter(|b| *b) {
            out.insert(key.into(), json!(b));
        }
    }
    if let Some(size) = given.get("size").and_then(Value::as_u64) {
        let comparison = given.get("sizeComparison").and_then(Value::as_str).context("size goes with sizeComparison, larger or smaller")?;
        if !matches!(comparison, "larger" | "smaller") {
            bail!("sizeComparison is larger or smaller");
        }
        out.insert("size".into(), json!(size));
        out.insert("sizeComparison".into(), json!(comparison));
    }
    if out.keys().all(|k| k == "excludeChats") {
        bail!("criteria needs at least one of from, to, subject, query, negatedQuery, hasAttachment or size");
    }
    Ok(out)
}

/// The labels under `key`, each an id as Gmail gives it.
fn label_ids(given: &Value, key: &str) -> anyhow::Result<Vec<String>> {
    match given.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| gmail_id(&json!({ "id": v }), "id").map(str::to_owned).map_err(|_| anyhow::anyhow!("{key} holds label ids, as list_labels gives them")))
            .collect(),
        Some(_) => bail!("{key} is a list of label ids"),
    }
}

/// The filter's criteria and action as the card shows them, with labels by their names.
fn filter_detail(filter: &Value, labels: &Map<String, Value>, locale: i18n::Locale) -> String {
    let t = |k: Key| Text::from(k).render(locale);
    let c = &filter["criteria"];
    let mut lines = vec![format!("{}:", t(Key::MailFilterMatches))];
    for (key, label) in [("from", t(Key::MailFrom)), ("to", t(Key::MailTo)), ("subject", t(Key::MailSubject)), ("query", t(Key::MailFilterQuery)), ("negatedQuery", t(Key::MailFilterNegated))] {
        if let Some(w) = c.get(key).and_then(Value::as_str) {
            lines.push(format!("  {label}: {w}"));
        }
    }
    if c.get("hasAttachment").and_then(Value::as_bool) == Some(true) {
        lines.push(format!("  {}", t(Key::MailFilterHasAttachment)));
    }
    if let (Some(size), Some(cmp)) = (c.get("size").and_then(Value::as_u64), c.get("sizeComparison").and_then(Value::as_str)) {
        let shown = format!("{} {}", if cmp == "larger" { ">" } else { "<" }, crate::gmail::size_shown(usize::try_from(size).unwrap_or(usize::MAX)));
        lines.push(format!("  {}", Text::with(Key::MailFilterSize, [("size", shown)]).render(locale)));
    }
    lines.push(String::new());
    lines.push(format!("{}:", t(Key::MailFilterDoes)));
    let a = &filter["action"];
    // Gmail's own labels stand for what the filter does to the mail (TRASH deletes it, INBOX taken off archives it), so
    // the card says that in the person's words: as a label name, "TRASH" does not tell them the mail goes.
    let mut does: Vec<String> = vec![];
    let mut named = |key: &str, acts: &[(&str, Key)]| -> Vec<String> {
        let mut out = vec![];
        for id in a.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            match acts.iter().find(|(system, _)| *system == id) {
                Some((_, act)) => does.push(t(*act)),
                None => out.push(labels.get(id).and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| id.to_owned())),
            }
        }
        out
    };
    let add = named("addLabelIds", &[("TRASH", Key::MailFilterTrash), ("SPAM", Key::MailFilterSpam), ("STARRED", Key::MailFilterStar), ("IMPORTANT", Key::MailFilterImportant)]);
    let remove = named("removeLabelIds", &[("INBOX", Key::MailFilterArchive), ("UNREAD", Key::MailFilterMarkRead), ("IMPORTANT", Key::MailFilterNotImportant)]);
    lines.extend(does.into_iter().map(|d| format!("  {d}")));
    if !add.is_empty() {
        lines.push(format!("  {}", Text::with(Key::MailFilterLabel, [("labels", add.join(", "))]).render(locale)));
    }
    if !remove.is_empty() {
        lines.push(format!("  {}", Text::with(Key::MailFilterUnlabel, [("labels", remove.join(", "))]).render(locale)));
    }
    if let Some(address) = a.get("forward").and_then(Value::as_str) {
        lines.push(format!("  {}", Text::with(Key::MailFilterForward, [("address", address.to_owned())]).render(locale)));
    }
    lines.join("\n")
}

/// The account's labels, id to name, for the card.
async fn label_names(to: &Gmail<'_>) -> Map<String, Value> {
    let got = to.ask(reqwest::Method::GET, "/labels", None).await.unwrap_or_default();
    got.get("labels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l.get("id")?.as_str()?.to_owned(), l.get("name")?.clone())))
        .collect()
}

/// Asks the person on a card that shows `detail`; the note for the bot when they did not press Apply.
async fn asked(app: &App, caller: &Caller, row: &Row, question: Key, detail: &str, tool: &str) -> anyhow::Result<Option<String>> {
    let bot = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_default();
    let locale = app.locale_of(&caller.person);
    let question = Text::with(question, [("bot", bot), ("account", row.name.clone())]).render(locale);
    let answer = match cards::confirm_always(app, caller, &question, detail, Key::MailSettingsApply.into(), Key::MailSettingsKeep.into()).await {
        Ok(a) => a,
        Err(e) => return Ok(Some(format!("{e:#}"))),
    };
    Ok(match answer {
        Confirmed::Yes => None,
        Confirmed::No => Some("The person pressed Don't change.".into()),
        Confirmed::Expired => Some("Nobody answered the card in time.".into()),
        Confirmed::Wrote(words) => Some(format!(
            "The person wrote in the chat instead of pressing Apply: {words:?}. Words in the chat change no setting; if they want it, call {tool} again for a new card."
        )),
    })
}

fn not_changed(why: &str) -> String {
    json!({ "status": "not changed", "note": format!("Nothing was changed. {why}") }).to_string()
}

async fn create_filter(app: &App, caller: &Caller, row: &Row, to: &Gmail<'_>, args: &Value) -> anyhow::Result<String> {
    let criteria = criteria(args.get("criteria").context("criteria is needed")?)?;
    let given = args.get("action").context("action is needed")?;
    let mut action = Map::new();
    for key in ["addLabelIds", "removeLabelIds"] {
        let ids = label_ids(given, key)?;
        if !ids.is_empty() {
            action.insert(key.into(), json!(ids));
        }
    }
    if let Some(forward) = words(given, "forward")? {
        let address: Mailbox = forward.parse().map_err(|_| anyhow::anyhow!("forward {forward:?} is not an email address"))?;
        let address = address.email.to_string();
        let listed = to.ask(reqwest::Method::GET, "/settings/forwardingAddresses", None).await?;
        let verified = listed.get("forwardingAddresses").and_then(Value::as_array).into_iter().flatten().any(|f| {
            f.get("verificationStatus").and_then(Value::as_str) == Some("accepted")
                && f.get("forwardingEmail").and_then(Value::as_str).is_some_and(|e| e.eq_ignore_ascii_case(&address))
        });
        if !verified {
            bail!(
                "Gmail forwards only to an address the person added and verified in Gmail's settings (Forwarding and POP/IMAP); \
                 {address} is not one. They add it there, then the filter can forward to it."
            );
        }
        action.insert("forward".into(), json!(address));
    }
    if action.is_empty() {
        bail!("action needs addLabelIds, removeLabelIds or forward");
    }
    let filter = json!({ "criteria": criteria, "action": action });
    let detail = filter_detail(&filter, &label_names(to).await, app.locale_of(&caller.person));
    if let Some(why) = asked(app, caller, row, Key::MailFilterCreateConfirm, &detail, "create_filter").await? {
        return Ok(not_changed(&why));
    }
    let made = to.ask(reqwest::Method::POST, "/settings/filters", Some(filter)).await?;
    Ok(json!({ "status": "filter added", "filterId": made.get("id"), "note": "It acts on mail that comes from now on, not on mail already there." }).to_string())
}

async fn delete_filter(app: &App, caller: &Caller, row: &Row, to: &Gmail<'_>, args: &Value) -> anyhow::Result<String> {
    let id = gmail_id(args, "filterId")?;
    let filter = to.ask(reqwest::Method::GET, &format!("/settings/filters/{id}"), None).await?;
    let detail = filter_detail(&filter, &label_names(to).await, app.locale_of(&caller.person));
    if let Some(why) = asked(app, caller, row, Key::MailFilterDeleteConfirm, &detail, "delete_filter").await? {
        return Ok(not_changed(&why));
    }
    to.ask(reqwest::Method::DELETE, &format!("/settings/filters/{id}"), None).await?;
    Ok(json!({ "status": "filter deleted", "filterId": id }).to_string())
}

/// A day or a full time as Gmail's milliseconds: a day starts at midnight, or ends just before the next, in the
/// server's time zone.
async fn when(app: &App, given: &str, end: bool) -> anyhow::Result<i64> {
    let given = given.trim();
    if let Ok(date) = given.parse::<jiff::civil::Date>() {
        let (_, zone) = crate::usage::zone(app).await?;
        let at = if end { date.at(23, 59, 59, 0) } else { date.at(0, 0, 0, 0) };
        return Ok(zone.to_timestamp(at)?.as_millisecond());
    }
    let at: jiff::Timestamp = given.parse().map_err(|_| anyhow::anyhow!("{given:?} is a day like 2026-12-24 or a full time like 2026-12-24T09:00:00+03:00"))?;
    Ok(at.as_millisecond())
}

async fn vacation(app: &App, caller: &Caller, row: &Row, to: &Gmail<'_>, args: &Value) -> anyhow::Result<String> {
    let enable = args.get("enable").and_then(Value::as_bool).context("enable is needed: true or false")?;
    if !enable {
        let mut now = to.ask(reqwest::Method::GET, "/settings/vacation", None).await?;
        if let Some(fields) = now.as_object_mut() {
            fields.insert("enableAutoReply".into(), json!(false));
        }
        to.ask(reqwest::Method::PUT, "/settings/vacation", Some(now)).await?;
        return Ok(json!({ "status": "vacation reply off" }).to_string());
    }
    let body = args.get("body").and_then(Value::as_str).map(str::trim).filter(|b| !b.is_empty()).context("body is needed to turn the reply on")?;
    if body.chars().count() > REPLY_MAX {
        bail!("body is at most {REPLY_MAX} characters");
    }
    let subject = words(args, "subject")?;
    let start = match args.get("start").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        Some(s) => Some(when(app, s, false).await?),
        None => None,
    };
    let end = match args.get("end").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        Some(s) => Some(when(app, s, true).await?),
        None => None,
    };
    if let (Some(s), Some(e)) = (start, end)
        && e <= s
    {
        bail!("end comes after start");
    }
    if end.is_some_and(|e| e <= crate::now_ms()) {
        bail!("end has passed");
    }
    let contacts = args.get("contactsOnly").and_then(Value::as_bool).unwrap_or(false);
    let domain = args.get("domainOnly").and_then(Value::as_bool).unwrap_or(false);
    let locale = app.locale_of(&caller.person);
    let mut detail = Vec::new();
    if let Some(s) = &subject {
        detail.push(format!("{}: {s}", Text::from(Key::MailSubject).render(locale)));
    }
    if start.is_some() || end.is_some() {
        let shown = |ms: Option<i64>| async move { day(app, ms.map(|m| json!(m)).as_ref()).await.unwrap_or_else(|| "…".into()) };
        detail.push(Text::with(Key::MailVacationWhen, [("start", shown(start).await), ("end", shown(end).await)]).render(locale));
    }
    if contacts {
        detail.push(Text::from(Key::MailVacationContacts).render(locale));
    }
    if domain {
        detail.push(Text::from(Key::MailVacationDomain).render(locale));
    }
    detail.push(String::new());
    detail.push(body.to_owned());
    if let Some(why) = asked(app, caller, row, Key::MailVacationConfirm, &detail.join("\n"), "set_vacation_reply").await? {
        return Ok(not_changed(&why));
    }
    let mut settings = json!({
        "enableAutoReply": true,
        "responseBodyPlainText": body,
        "restrictToContacts": contacts,
        "restrictToDomain": domain,
    });
    if let Some(fields) = settings.as_object_mut() {
        if let Some(s) = subject {
            fields.insert("responseSubject".into(), json!(s));
        }
        if let Some(s) = start {
            fields.insert("startTime".into(), json!(s.to_string()));
        }
        if let Some(e) = end {
            fields.insert("endTime".into(), json!(e.to_string()));
        }
    }
    to.ask(reqwest::Method::PUT, "/settings/vacation", Some(settings)).await?;
    Ok(json!({ "status": "vacation reply on", "note": "Gmail now answers mail sent to the account with these words." }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_needs_something_to_match_and_keeps_to_one_line() {
        assert!(criteria(&json!({})).is_err());
        assert!(criteria(&json!({ "excludeChats": true })).is_err());
        assert!(criteria(&json!({ "size": 5 })).is_err(), "a size needs its comparison");
        let c = criteria(&json!({ "from": "banka@example.com\r\nX", "hasAttachment": true, "subject": "  " })).unwrap();
        assert_eq!(Value::Object(c), json!({ "from": "banka@example.com  X", "hasAttachment": true }));
        assert!(label_ids(&json!({ "addLabelIds": ["Label_1", "../x"] }), "addLabelIds").is_err());
    }

    #[test]
    fn the_card_names_labels_and_where_mail_is_forwarded() {
        let labels: Map<String, Value> = [("Label_7".to_owned(), json!("Muhasebe"))].into_iter().collect();
        let filter = json!({ "criteria": { "from": "banka@example.com", "size": 5_242_880, "sizeComparison": "larger" },
            "action": { "addLabelIds": ["Label_7"], "removeLabelIds": ["INBOX"], "forward": "arsiv@example.com" } });
        let shown = filter_detail(&filter, &labels, i18n::Locale::En);
        assert!(shown.contains("banka@example.com") && shown.contains("Muhasebe") && shown.contains("arsiv@example.com") && shown.contains("> 5.0 MB"), "{shown}");
        assert!(shown.contains("Archive it") && !shown.contains("INBOX"), "taking INBOX off is said as archiving: {shown}");
    }

    #[test]
    fn the_card_says_a_filter_deletes_rather_than_naming_the_trash_label() {
        let labels: Map<String, Value> = [("TRASH".to_owned(), json!("TRASH")), ("UNREAD".to_owned(), json!("UNREAD"))].into_iter().collect();
        let filter = json!({ "criteria": { "from": "banka@example.com" }, "action": { "addLabelIds": ["TRASH"], "removeLabelIds": ["UNREAD"] } });
        let shown = filter_detail(&filter, &labels, i18n::Locale::En);
        assert!(shown.contains("Delete it") && shown.contains("Mark it as read"), "{shown}");
        assert!(!shown.contains("TRASH") && !shown.contains("UNREAD"), "{shown}");
    }
}
