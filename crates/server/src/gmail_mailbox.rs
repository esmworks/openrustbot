//! Changes to many mails at once, and what changed in the mailbox since a point.
//!
//! `label_messages` puts labels on mails or takes them off in one call, as reading a whole inbox's worth one by one
//! would take a call per mail; marking mails read is taking `UNREAD` off. It leaves the labels that move a mail to
//! the trash or the spam folder, or that Gmail keeps for itself, to their own tools: those are not undone by taking
//! a label off again.
//!
//! `mail_changes` answers what came, went or was relabelled since a point Gmail gave, so a routine that looks every
//! morning reads only what is new rather than searching by date and guessing what it saw.

use crate::gmail::{Gmail, gmail_id, here_tool};
use anyhow::{Context, bail};
use serde_json::{Value, json};

pub const NAMES: &[&str] = &["label_messages", "mail_changes"];

/// Gmail's own limit on one change.
const IDS_MAX: usize = 1000;
/// Labels a change leaves to their own tools.
const LEFT_ALONE: &[&str] = &["TRASH", "SPAM", "DRAFT", "SENT", "CHAT"];
/// Pages of history read in one call, and the changes of each kind the answer lists.
const PAGES_MAX: usize = 5;
const LISTED_MAX: usize = 300;

pub fn tools() -> Vec<crate::connections::StoredTool> {
    vec![
        here_tool(
            "label_messages",
            "Label many mails",
            "Puts labels on many mails of the person's Gmail at once, or takes them off: up to 1000 message ids in one call. \
             To mark mails read, remove UNREAD; to archive them, remove INBOX. Label ids come from list_labels. Trash and \
             spam have their own tools.",
            json!({
                "type": "object",
                "properties": {
                    "messageIds": { "type": "array", "items": { "type": "string" }, "maxItems": IDS_MAX },
                    "addLabelIds": { "type": "array", "items": { "type": "string" } },
                    "removeLabelIds": { "type": "array", "items": { "type": "string" } },
                },
                "required": ["messageIds"],
            }),
            json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true }),
        ),
        here_tool(
            "mail_changes",
            "What changed in the mailbox",
            "Tells what changed in the person's Gmail since a point: mails that came, mails deleted, labels put on or taken \
             off. Without since it gives only the point to start from, now; keep the historyId it gives and pass it as since \
             next time to read only what is new. labelId keeps to one label, like INBOX.",
            json!({
                "type": "object",
                "properties": {
                    "since": { "type": "string", "description": "A historyId an earlier call gave." },
                    "labelId": { "type": "string", "description": "Only changes to mails with this label." },
                },
            }),
            json!({ "readOnlyHint": true, "openWorldHint": true }),
        ),
    ]
}

pub async fn call(to: &Gmail<'_>, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        "label_messages" => label(to, args).await,
        "mail_changes" => changes(to, args).await,
        other => bail!("no tool {other}"),
    }
}

/// The ids under `key`, each checked as Gmail gives ids.
fn ids(args: &Value, key: &str) -> anyhow::Result<Vec<String>> {
    match &args[key] {
        Value::Null => Ok(vec![]),
        Value::Array(a) => a
            .iter()
            .map(|v| {
                let one = json!({ "id": v });
                gmail_id(&one, "id").map(str::to_owned).map_err(|_| anyhow::anyhow!("{key} holds ids as Gmail gives them, not {v}"))
            })
            .collect(),
        _ => bail!("{key} is a list of ids"),
    }
}

async fn label(to: &Gmail<'_>, args: &Value) -> anyhow::Result<String> {
    let messages = ids(args, "messageIds")?;
    let add = ids(args, "addLabelIds")?;
    let remove = ids(args, "removeLabelIds")?;
    if messages.is_empty() {
        bail!("messageIds is needed");
    }
    if messages.len() > IDS_MAX {
        bail!("at most {IDS_MAX} mails at once");
    }
    if add.is_empty() && remove.is_empty() {
        bail!("give addLabelIds or removeLabelIds");
    }
    if let Some(own) = add.iter().chain(&remove).find(|l| LEFT_ALONE.contains(&l.as_str())) {
        bail!("{own} is not changed here: trash_message, untrash_message and the spam tools move mail there and back");
    }
    to.ask(reqwest::Method::POST, "/messages/batchModify", Some(json!({ "ids": messages, "addLabelIds": add, "removeLabelIds": remove }))).await?;
    Ok(json!({ "status": "changed", "messages": messages.len(), "added": add, "removed": remove }).to_string())
}

async fn changes(to: &Gmail<'_>, args: &Value) -> anyhow::Result<String> {
    let since = match args.get("since") {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let Some(since) = since else {
        let profile = to.ask(reqwest::Method::GET, "/profile", None).await?;
        let now = profile.get("historyId").and_then(Value::as_str).context("Gmail gave no point to start from")?;
        return Ok(json!({ "historyId": now, "note": "Nothing is listed the first time. Pass this historyId as since next time to read what changed after now." }).to_string());
    };
    if !since.bytes().all(|b| b.is_ascii_digit()) {
        bail!("since is a historyId, a number an earlier call gave");
    }
    let label = match args.get("labelId").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        Some(_) => Some(gmail_id(args, "labelId")?.to_owned()),
        None => None,
    };
    let mut added: Vec<Value> = Vec::new();
    let mut deleted: Vec<String> = Vec::new();
    let mut labelled: Vec<Value> = Vec::new();
    let mut unlabelled: Vec<Value> = Vec::new();
    let mut page: Option<String> = None;
    let mut last = since.clone();
    let mut newest = None;
    let mut more = false;
    'pages: for n in 0..PAGES_MAX {
        let mut path = format!(
            "/history?startHistoryId={since}&maxResults=500&historyTypes=messageAdded&historyTypes=messageDeleted&historyTypes=labelAdded&historyTypes=labelRemoved"
        );
        if let Some(l) = &label {
            path.push_str(&format!("&labelId={l}"));
        }
        if let Some(p) = &page {
            path.push_str(&format!("&pageToken={}", url::form_urlencoded::byte_serialize(p.as_bytes()).collect::<String>()));
        }
        let got = match to.ask(reqwest::Method::GET, &path, None).await {
            Ok(v) => v,
            Err(e) if format!("{e:#}").contains("not found") || format!("{e:#}").contains("Requested entity") => {
                bail!("Gmail no longer keeps changes from that far back. Call without since to start again from now.")
            }
            Err(e) => return Err(e),
        };
        newest = got.get("historyId").and_then(Value::as_str).map(str::to_owned).or(newest);
        for record in got.get("history").and_then(Value::as_array).into_iter().flatten() {
            // A full list ends the answer at the change before, which the next call goes on from: what does not fit
            // waits for it, rather than being left out while the answer's point moves past it.
            if [added.len(), deleted.len(), labelled.len(), unlabelled.len()].iter().any(|&n| n >= LISTED_MAX) {
                more = true;
                break 'pages;
            }
            if let Some(id) = record.get("id").and_then(Value::as_str) {
                last = id.to_owned();
            }
            let messages = |key: &str| record.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
            for m in messages("messagesAdded") {
                let field = |key: &str| m.get("message").and_then(|x| x.get(key)).cloned().unwrap_or(Value::Null);
                let id = field("id");
                if !added.iter().any(|a| a.get("id") == Some(&id)) {
                    added.push(json!({ "id": id, "threadId": field("threadId"), "labelIds": field("labelIds") }));
                }
            }
            for m in messages("messagesDeleted") {
                if let Some(id) = m.pointer("/message/id").and_then(Value::as_str)
                    && !deleted.iter().any(|d| d == id)
                {
                    deleted.push(id.to_owned());
                }
            }
            for (key, list) in [("labelsAdded", &mut labelled), ("labelsRemoved", &mut unlabelled)] {
                for m in messages(key) {
                    list.push(json!({ "id": m.pointer("/message/id"), "labelIds": m.get("labelIds") }));
                }
            }
        }
        page = got.get("nextPageToken").and_then(Value::as_str).map(str::to_owned);
        if page.is_none() {
            break;
        }
        more = n + 1 == PAGES_MAX;
    }
    // When pages are left, the next call goes on from the last change read; otherwise from Gmail's point now.
    let next = if more { last } else { newest.unwrap_or(last) };
    let mut out = json!({ "historyId": next, "messagesAdded": added, "messagesDeleted": deleted, "labelsAdded": labelled, "labelsRemoved": unlabelled });
    if more && let Some(fields) = out.as_object_mut() {
        fields.insert("note".into(), json!("More changes wait: call again with since set to historyId."));
    }
    Ok(out.to_string())
}
