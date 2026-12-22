//! Sending mail from the person's Outlook, answering and forwarding, and drafts.
//!
//! Every mail is made as a draft first and sent as one. Outlook fills in an answer's people itself, so the draft is
//! read back before it goes, and one that would reach anyone the person did not see on the card is taken away
//! instead of sent.

use super::files::File;
use super::{AS_TEXT, Graph, checked, id, person, text};
use crate::App;
use crate::connections::{Row, StoredTool};
use crate::gmail::here_tool;
use crate::mail_card::{self, Attached, Decision, Mail, Service};
use crate::mcp::Caller;
use anyhow::{Context, bail};
use base64::Engine;
use i18n::{Key, Text};
use lettre::message::Mailbox;
use serde_json::{Value, json};

pub(super) const NAMES: &[&str] = &["send_message", "forward_message", "create_draft", "send_draft"];

/// Graph takes a file with one request only under 3 MB.
const FILE_MAX: usize = 3 * 1024 * 1024 - 1;
const DRAFT: &str = "id,changeKey,isDraft,subject,from,toRecipients,ccRecipients,bccRecipients,body";

fn mail_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "to": { "type": "array", "items": { "type": "string" }, "description": "Addresses, like \"ada@example.com\" or \"Ada <ada@example.com>\"." },
            "cc": { "type": "array", "items": { "type": "string" } },
            "bcc": { "type": "array", "items": { "type": "string" } },
            "subject": { "type": "string" },
            "body": { "type": "string", "description": "Plain text." },
            "replyToMessageId": { "type": "string", "description": "The id of a mail this answers; the mail joins its conversation. The subject may then be left out." },
            "attachments": { "type": "array", "items": { "type": "string" }, "description": "Files to attach, each under 3 MB: paths in your working folder or the folders beside it." },
        },
        "required": ["to", "body"],
    })
}

pub(super) fn tools() -> Vec<StoredTool> {
    let sends = || json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true });
    vec![
        here_tool(
            "send_message",
            "Send mail",
            "Sends an email from the person's Outlook. A card shows the person the mail first, and it goes only if they press Send; the \
             result says whether it went. Only works while the person reads this chat; otherwise make a draft with create_draft. To \
             answer a mail, give its id as replyToMessageId.",
            mail_schema(),
            sends(),
        ),
        here_tool(
            "forward_message",
            "Forward mail",
            "Forwards a mail of the person's Outlook by its id, with its files; body is an optional note above it. A card shows the \
             person the forward first, and it goes only if they press Send. Only works while the person reads this chat.",
            json!({
                "type": "object",
                "properties": {
                    "messageId": { "type": "string" },
                    "to": { "type": "array", "items": { "type": "string" } },
                    "cc": { "type": "array", "items": { "type": "string" } },
                    "bcc": { "type": "array", "items": { "type": "string" } },
                    "subject": { "type": "string", "description": "By default the one Outlook gives a forward." },
                    "body": { "type": "string", "description": "A note above the forwarded mail; plain text." },
                },
                "required": ["messageId", "to"],
            }),
            sends(),
        ),
        here_tool(
            "create_draft",
            "Write a draft",
            "Saves an email as a draft in the person's Outlook, without sending it. The person sends it from Outlook, or send_draft does.",
            mail_schema(),
            sends(),
        ),
        here_tool(
            "send_draft",
            "Send a draft",
            "Sends a draft of the person's Outlook by its id (create_draft gives it, and search_messages in the drafts folder). A card \
             shows the person the draft as it stands, files named, and it goes only if they press Send; a draft changed after the card \
             was shown is not sent. Only works while the person reads this chat.",
            json!({ "type": "object", "properties": { "draftId": { "type": "string" } }, "required": ["draftId"] }),
            sends(),
        ),
    ]
}

pub(super) async fn call(app: &App, caller: &Caller, row: &Row, graph: &Graph<'_>, name: &str, args: &Value) -> anyhow::Result<String> {
    if name == "send_draft" {
        return send_draft(app, caller, row, graph, args).await;
    }
    let mut given = args.clone();
    if let Some(fields) = given.as_object_mut() {
        // Outlook sends from the account's own address and puts no signature under a mail made here.
        fields.remove("from");
        fields.remove("signature");
        if name == "forward_message" {
            fields.entry("body").or_insert(json!(""));
            fields.remove("replyToMessageId");
            fields.remove("attachments");
        }
    }
    let m = mail_card::read(&given)?;
    if let Some(id) = &m.reply_to {
        checked(id, "replyToMessageId")?;
    }
    let files = mail_card::attached(app, caller, &m.files).await?;
    if let Some(large) = files.iter().find(|f| f.bytes.len() > FILE_MAX) {
        bail!("{} is too large to attach from here, where a file goes up to 3 MB; make a draft without it for the person to attach it in Outlook.", large.name);
    }
    let from = match name {
        "forward_message" => Made::Forward(id(args, "messageId")?.to_owned()),
        _ => m.reply_to.clone().map_or(Made::New, Made::Reply),
    };
    if name == "create_draft" {
        crate::writing_voice::wrote(app, &row.owner, &m.body).await;
        let id = make(graph, &m, &files, &from).await?;
        return Ok(json!({ "status": "draft saved", "draftId": id, "note": "Nothing was sent. The draft waits in the person's Outlook." }).to_string());
    }
    let forwarding = match &from {
        Made::Forward(id) => {
            let original = graph.get(&["messages", id], &[("$select", "subject,from")], None).await?;
            let subject = original.get("subject").and_then(Value::as_str).unwrap_or_default();
            Some(match original.get("from").and_then(person) {
                Some(who) => format!("{subject} ({who})"),
                None => subject.to_owned(),
            })
        }
        _ => None,
    };
    let (m, changed) = match mail_card::ask(app, caller, row, Service::Outlook, &m, &files, forwarding.as_deref()).await? {
        Decision::Unasked => (m, None),
        Decision::Send { mail, changed } => (*mail, Some(changed)),
        Decision::Not(why) => return Ok(why),
    };
    let id = make(graph, &m, &files, &from).await?;
    send(graph, &id).await?;
    crate::turn_proof::mail_sent(app, &caller.chat, &m.recipients()).await;
    Ok(mail_card::sent(json!({ "status": "sent", "messageId": id }), changed.as_deref()))
}

/// What a mail starts as.
enum Made {
    New,
    Reply(String),
    Forward(String),
}

fn to_graph(list: &[Mailbox]) -> Value {
    list.iter()
        .map(|m| match &m.name {
            Some(name) => json!({ "emailAddress": { "address": m.email.to_string(), "name": name } }),
            None => json!({ "emailAddress": { "address": m.email.to_string() } }),
        })
        .collect()
}

/// Makes `m` a draft and gives its id. One that could not be finished, or would go to others than `m` names, is taken
/// away again rather than left looking whole.
async fn make(graph: &Graph<'_>, m: &Mail, files: &[Attached], from: &Made) -> anyhow::Result<String> {
    let mut fields = json!({
        "toRecipients": to_graph(&m.to),
        "ccRecipients": to_graph(&m.cc),
        "bccRecipients": to_graph(&m.bcc),
        "body": { "contentType": "text", "content": m.body },
    });
    if let (Some(s), Some(fields)) = (&m.subject, fields.as_object_mut()) {
        fields.insert("subject".into(), json!(s));
    }
    let made = match from {
        Made::New => graph.post(&["messages"], Some(fields.clone())).await?,
        Made::Reply(id) => graph.post(&["messages", id, "createReply"], None).await?,
        Made::Forward(id) => graph.post(&["messages", id, "createForward"], Some(json!({ "toRecipients": to_graph(&m.to) }))).await?,
    };
    let id = made.get("id").and_then(Value::as_str).context("Outlook gave no id for the mail")?.to_owned();
    let finished = async {
        match from {
            Made::New => {}
            Made::Reply(_) => {
                graph.patch(&["messages", &id], fields.clone()).await?;
            }
            Made::Forward(_) => {
                // The mail forwarded is in the draft's text already, as Outlook writes it: the note goes above it.
                let whole = graph.get(&["messages", &id], &[("$select", "body")], None).await?;
                let html = whole.pointer("/body/content").and_then(Value::as_str).unwrap_or_default();
                if let Some(fields) = fields.as_object_mut() {
                    fields.insert("body".into(), json!({ "contentType": "html", "content": with_note(html, &m.body) }));
                }
                graph.patch(&["messages", &id], fields.clone()).await?;
            }
        }
        for f in files {
            let bytes = base64::engine::general_purpose::STANDARD.encode(&f.bytes);
            let file = json!({ "@odata.type": "#microsoft.graph.fileAttachment", "name": f.name, "contentType": f.mime, "contentBytes": bytes });
            graph.post(&["messages", &id, "attachments"], Some(file)).await?;
        }
        let back = graph.get(&["messages", &id], &[("$select", "toRecipients,ccRecipients,bccRecipients")], None).await?;
        if everyone(&back)? != sorted(m.recipients()) {
            bail!("Outlook put other people on the mail than the ones named");
        }
        anyhow::Ok(())
    };
    if let Err(e) = finished.await {
        if let Err(left) = graph.delete(&["messages", &id]).await {
            tracing::warn!("an unfinished draft stays in Outlook: {left:#}");
        }
        return Err(e.context("The mail could not be put together, and nothing was sent"));
    }
    Ok(id)
}

/// `note` above the mail in `html`, inside its body when it names one.
fn with_note(html: &str, note: &str) -> String {
    let note = note.trim();
    if note.is_empty() {
        return html.to_owned();
    }
    let escaped = note.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace("\r\n", "\n").replace('\n', "<br>");
    let block = format!("<div>{escaped}</div><br>");
    let lower = html.to_ascii_lowercase();
    let after = lower.find("<body").and_then(|at| lower.get(at..).and_then(|rest| rest.find('>')).map(|end| at + end + 1));
    match after.and_then(|at| html.split_at_checked(at)) {
        Some((before, rest)) => format!("{before}{block}{rest}"),
        None => format!("{block}{html}"),
    }
}

fn sorted(list: Vec<Mailbox>) -> Vec<String> {
    let mut all: Vec<String> = list.iter().map(|m| m.email.to_string().to_lowercase()).collect();
    all.sort();
    all.dedup();
    all
}

/// Everyone `draft` goes to, by address. A recipient without one is an error: it cannot be shown or checked.
fn mailboxes(draft: &Value) -> anyhow::Result<Vec<Mailbox>> {
    ["toRecipients", "ccRecipients", "bccRecipients"]
        .iter()
        .flat_map(|k| draft.get(k).and_then(Value::as_array).into_iter().flatten())
        .map(|r| {
            let address = r.pointer("/emailAddress/address").and_then(Value::as_str).unwrap_or_default();
            Ok(Mailbox::new(None, address.parse().with_context(|| format!("{address:?} on the draft is not an email address"))?))
        })
        .collect()
}

fn everyone(draft: &Value) -> anyhow::Result<Vec<String>> {
    Ok(sorted(mailboxes(draft)?))
}

async fn send(graph: &Graph<'_>, id: &str) -> anyhow::Result<()> {
    graph.post(&["messages", id, "send"], None).await.map(|_| ()).context(
        "The mail was made but it is not known that it went: look in the sent mail and in the drafts before trying again",
    )
}

/// A draft with its files, as it stands.
async fn standing(graph: &Graph<'_>, id: &str) -> anyhow::Result<(Value, Vec<File>)> {
    let draft = graph.get(&["messages", id], &[("$select", DRAFT)], Some(AS_TEXT)).await?;
    if draft.get("isDraft").and_then(Value::as_bool) != Some(true) {
        bail!("this mail is not a draft; it may have been sent already");
    }
    Ok((draft, super::files::of(graph, id).await?))
}

/// Shows the person a draft as Outlook holds it and sends it when they press Send, unless it changed in between.
async fn send_draft(app: &App, caller: &Caller, row: &Row, graph: &Graph<'_>, args: &Value) -> anyhow::Result<String> {
    let id = id(args, "draftId")?;
    let (draft, files) = standing(graph, id).await?;
    let recipients = mailboxes(&draft)?;
    if recipients.is_empty() {
        bail!("The draft names nobody to send it to.");
    }
    let unasked = mail_card::unasked(app, caller, row, &recipients).await?;
    if !unasked {
        let words = draft.pointer("/body/content").and_then(Value::as_str).unwrap_or_default().replace("\r\n", "\n");
        if words.chars().count() > mail_card::BODY_MAX {
            return Ok(mail_card::not_sent("The draft is longer than a card can show; the person can send it from Outlook."));
        }
        let locale = app.locale_of(&caller.person);
        let mut lines = Vec::new();
        for (label, key) in [(Text::from(Key::MailTo).render(locale), "toRecipients"), ("Cc".into(), "ccRecipients"), ("Bcc".into(), "bccRecipients")] {
            let people = super::people(&draft, key);
            if !people.is_empty() {
                lines.push(format!("{label}: {}", people.join(", ")));
            }
        }
        if let Some(s) = text(&draft, "subject") {
            lines.push(format!("{}: {s}", Text::from(Key::MailSubject).render(locale)));
        }
        if !files.is_empty() {
            let names: Vec<String> = files.iter().map(|f| format!("{} ({})", f.name, mail_card::size(f.size))).collect();
            lines.push(format!("{}: {}", Text::from(Key::MailAttachments).render(locale), names.join(", ")));
        }
        let detail = format!("{}\n\n{}", lines.join("\n"), words.trim());
        if let Some(why) = mail_card::ask_draft(app, caller, row, Service::Outlook, &detail).await? {
            return Ok(why);
        }
    }
    // What goes is the draft as it is now, so it must still be the one the person saw.
    if standing(graph, id).await? != (draft, files) {
        return Ok(mail_card::not_sent("The draft changed after it was read. Call send_draft again so the person sees it as it is now."));
    }
    send(graph, id).await?;
    crate::turn_proof::mail_sent(app, &caller.chat, &recipients).await;
    Ok(mail_card::sent(json!({ "status": "sent", "messageId": id }), if unasked { None } else { Some(&[]) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_goes_above_the_forwarded_mail_as_words() {
        assert_eq!(with_note("<html><BODY dir=\"ltr\"><p>old</p></body></html>", "see <b>\nthis"), "<html><BODY dir=\"ltr\"><div>see &lt;b&gt;<br>this</div><br><p>old</p></body></html>");
        assert_eq!(with_note("<p>old</p>", "hi"), "<div>hi</div><br><p>old</p>");
        assert_eq!(with_note("<p>old</p>", " "), "<p>old</p>");
    }

    #[test]
    fn a_drafts_people_are_told_apart_by_address_alone() {
        let draft = json!({ "toRecipients": [{ "emailAddress": { "name": "Ada", "address": "Ada@Example.com" } }], "bccRecipients": [{ "emailAddress": { "address": "eve@example.com" } }] });
        assert_eq!(everyone(&draft).unwrap(), sorted(vec!["eve@example.com".parse().unwrap(), "ada@example.com".parse().unwrap()]));
        assert!(everyone(&json!({ "toRecipients": [{ "emailAddress": { "name": "a group" } }] })).is_err());
    }
}
