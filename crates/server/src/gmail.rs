//! Gmail's sending and drafts, run by this server rather than by Gmail's MCP server.
//!
//! Reading, searching and labels come from Gmail's own MCP server through the connection. What it does not do runs
//! here with Gmail's API too: files kept in the bot's folder ([`crate::gmail_files`]), labels changed on many mails
//! at once and what changed since a point ([`crate::gmail_mailbox`]), and filters, the vacation reply and the
//! account's addresses ([`crate::gmail_settings`]). Sending is done here,
//! with the connection's sign-in and Gmail's API, because here a card asks the person first: mail a bot read can
//! hold words written to make it send mail ([`crate::mail_card`], shared with the other mail services). A draft sends
//! nothing, so it is made without asking.
//!
//! A mail may carry files from the bot's own folders, which the card names with their sizes. A forward attaches the
//! whole message it forwards, as Gmail holds it, so its own attachments go with it and nothing in it is retyped by
//! the bot.

use crate::App;
use crate::connections::{Row, StoredTool};
use crate::mail_card::{self, Attached, BODY_MAX, Decision, FILE_BYTES_MAX, FILES_MAX, Mail, RECIPIENTS_MAX, Service, not_sent};
use crate::mcp::Caller;
use crate::outbound;
use anyhow::{Context, bail};
use base64::Engine;
use i18n::{Key, Text};
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use serde_json::{Value, json};

/// Gmail MCP tools that are left out, since these run here instead: the server's own need a confirmation step
/// this client does not offer, and a reply or a forward is a `send_message` with `replyToMessageId`. A file is kept in
/// the bot's folder by `save_attachments`, not given back whole in the answer. A Gmail tool of the same name as one of
/// [`tools`] is left out too ([`left_out`]).
pub const RUN_HERE: &[&str] = &["send_message", "reply", "forward", "create_draft", "update_draft", "send_draft", "download_gmail_attachment"];

/// Whether Gmail's own MCP tool `name` is left out of the connection's tools. One that shares a name with a tool run
/// here goes whatever it does: an agent calls tools by name, the first of a name is the one called, and Gmail's own
/// `create_filter` would add a filter without the card this server's asks for.
pub fn left_out(name: &str) -> bool {
    RUN_HERE.contains(&name) || tools().iter().any(|t| t.name == name)
}

fn mail_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "to": { "type": "array", "items": { "type": "string" }, "description": "Addresses, like \"ada@example.com\" or \"Ada <ada@example.com>\"." },
            "cc": { "type": "array", "items": { "type": "string" } },
            "bcc": { "type": "array", "items": { "type": "string" } },
            "subject": { "type": "string" },
            "body": { "type": "string", "description": "Plain text." },
            "replyToMessageId": { "type": "string", "description": "The Gmail id of a message this answers; the mail joins its thread. The subject may then be left out. When that message asks for answers at another address than its sender's, a mail to its sender is addressed there instead, and the result says so." },
            "toSender": { "type": "boolean", "description": "With replyToMessageId: keep the mail to the message's sender though it asks for answers elsewhere, as for a word to one person of a mailing list." },
            "attachments": { "type": "array", "items": { "type": "string" }, "maxItems": FILES_MAX, "description": "Files to attach: paths in your working folder or the folders beside it." },
            "from": { "type": "string", "description": "Send from this address instead of the account's default: one of its addresses read_mail_settings lists as verified." },
            "signature": { "type": "boolean", "description": "Add the sending address's Gmail signature under the body." },
        },
        "required": ["to", "body"],
    })
}

/// A tool this server runs for a Gmail connection.
pub(crate) fn here_tool(name: &str, title: &str, description: &str, input_schema: Value, annotations: Value) -> StoredTool {
    StoredTool {
        name: name.into(),
        title: Some(title.into()),
        description: Some(description.into()),
        input_schema,
        annotations: Some(annotations),
        enabled: true,
        here: true,
    }
}

/// The tools run here, as the connection lists them.
pub fn tools() -> Vec<StoredTool> {
    let mut all = sending_tools();
    all.extend(crate::gmail_files::tools());
    all.extend(crate::gmail_mailbox::tools());
    all.extend(crate::gmail_settings::tools());
    all
}

fn sending_tools() -> Vec<StoredTool> {
    vec![
        StoredTool {
            name: "send_message".into(),
            title: Some("Send mail".into()),
            description: Some(
                "Sends an email from the person's Gmail. A card shows the person the mail first, and it goes only if they press Send; \
                 the result says whether it went. Only works while the person reads this chat; otherwise make a draft with create_draft. \
                 To answer a message, give its id as replyToMessageId."
                    .into(),
            ),
            input_schema: mail_schema(),
            annotations: Some(json!({ "destructiveHint": false, "openWorldHint": true })),
            enabled: true,
            here: true,
        },
        StoredTool {
            name: "forward_message".into(),
            title: Some("Forward mail".into()),
            description: Some(
                "Forwards a message from the person's Gmail by its id, with its attachments, as Gmail holds it; body is an optional note \
                 above it. A card shows the person the forward first, and it goes only if they press Send. Only works while the \
                 person reads this chat."
                    .into(),
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "messageId": { "type": "string", "description": "The Gmail id of the message to forward." },
                    "to": { "type": "array", "items": { "type": "string" } },
                    "cc": { "type": "array", "items": { "type": "string" } },
                    "bcc": { "type": "array", "items": { "type": "string" } },
                    "subject": { "type": "string", "description": "By default Fwd: and the message's own subject." },
                    "body": { "type": "string", "description": "A note above the forwarded message; plain text." },
                },
                "required": ["messageId", "to"],
            }),
            annotations: Some(json!({ "destructiveHint": false, "openWorldHint": true })),
            enabled: true,
            here: true,
        },
        StoredTool {
            name: "create_draft".into(),
            title: Some("Write a draft".into()),
            description: Some("Saves an email as a draft in the person's Gmail, without sending it. The person sends it from Gmail.".into()),
            input_schema: mail_schema(),
            annotations: Some(json!({ "readOnlyHint": false, "openWorldHint": true })),
            enabled: true,
            here: true,
        },
        StoredTool {
            name: "send_draft".into(),
            title: Some("Send a draft".into()),
            description: Some(
                "Sends a draft from the person's Gmail by its id (create_draft or list_drafts gives it). A card shows the person \
                 the draft as it stands, attachments named, and it goes only if they press Send; a draft changed after the card \
                 was shown is not sent. Only works while the person reads this chat."
                    .into(),
            ),
            input_schema: json!({
                "type": "object",
                "properties": { "draftId": { "type": "string", "description": "The draft's id." } },
                "required": ["draftId"],
            }),
            annotations: Some(json!({ "destructiveHint": false, "openWorldHint": true })),
            enabled: true,
            here: true,
        },
    ]
}

/// The mail a call describes; what it answers is named by an id as Gmail gives one.
fn mail(args: &Value) -> anyhow::Result<Mail> {
    let m = mail_card::read(args)?;
    if let Some(id) = &m.reply_to
        && !id.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        bail!("replyToMessageId is a Gmail message id");
    }
    Ok(m)
}

/// Runs one of [`tools`].
pub async fn call(app: &App, caller: &Caller, row: &Row, token: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    if name == "send_draft" {
        return send_draft(app, caller, row, token, args).await;
    }
    let api = app.connections.gmail().api;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    let to = Gmail { client, api: &api, token };
    if crate::gmail_files::NAMES.contains(&name) {
        return crate::gmail_files::call(app, caller, &to, name, args).await;
    }
    if crate::gmail_mailbox::NAMES.contains(&name) {
        return crate::gmail_mailbox::call(&to, name, args).await;
    }
    if crate::gmail_settings::NAMES.contains(&name) {
        return crate::gmail_settings::call(app, caller, row, &to, name, args).await;
    }
    if name == "forward_message" {
        return forward(app, caller, row, client, &api, token, args).await;
    }
    let mut m = mail(args)?;
    sender(client, &api, token, &mut m).await?;
    if let Some(id) = m.reply_to.clone() {
        m.answered = Some(crate::gmail_reply::read(&to, &id, &mut m.to, m.to_sender).await?);
        if m.to.len() + m.cc.len() + m.bcc.len() > RECIPIENTS_MAX {
            bail!("at most {RECIPIENTS_MAX} addresses, with those the message asks for answers at");
        }
    }
    let files = mail_card::attached(app, caller, &m.files).await?;
    let (raw, thread) = compose(client, &api, token, &m, &files).await?;
    let answer = match name {
        "create_draft" => {
            crate::writing_voice::wrote(app, &row.owner, &m.body).await;
            let mut message = json!({ "raw": raw });
            if let (Some(t), Some(fields)) = (&thread, message.as_object_mut()) {
                fields.insert("threadId".into(), json!(t));
            }
            let v = gmail(client, token, reqwest::Method::POST, &format!("{api}/drafts"), Some(json!({ "message": message }))).await?;
            Ok(json!({ "status": "draft saved", "draftId": v.get("id"), "note": "Nothing was sent. The person sends the draft from Gmail." }).to_string())
        }
        "send_message" => asked_send(app, caller, row, client, &api, token, &m, &files, None, raw, thread).await,
        other => bail!("no tool {other}"),
    }?;
    Ok(crate::gmail_reply::told(answer, m.answered.as_ref(), &m.to))
}

/// Sends `m` once the person presses Send on a card that shows it, or at once when they let their bots mail all its
/// recipients unasked. `forwarding` names the message a forward carries.
#[expect(clippy::too_many_arguments, reason = "the mail and where it goes, each needed on the card or to send it")]
async fn asked_send(
    app: &App,
    caller: &Caller,
    row: &Row,
    client: &reqwest::Client,
    api: &str,
    token: &str,
    m: &Mail,
    files: &[Attached],
    forwarding: Option<&str>,
    raw: String,
    thread: Option<String>,
) -> anyhow::Result<String> {
    let (raw, recipients, changed) = match mail_card::ask(app, caller, row, Service::Gmail, m, files, forwarding).await? {
        Decision::Unasked => (raw, m.recipients(), None),
        Decision::Send { changed, .. } if changed.is_empty() => (raw, m.recipients(), Some(changed)),
        Decision::Send { mail, changed } => (compose(client, api, token, &mail, files).await?.0, mail.recipients(), Some(changed)),
        Decision::Not(why) => return Ok(why),
    };
    let sent = send(client, api, token, raw, thread).await?;
    crate::turn_proof::mail_sent(app, &caller.chat, &recipients).await;
    Ok(mail_card::sent(sent, changed.as_deref()))
}

/// Forwards a message of the person's Gmail: the whole message goes as an attachment, as Gmail holds it.
async fn forward(app: &App, caller: &Caller, row: &Row, client: &reqwest::Client, api: &str, token: &str, args: &Value) -> anyhow::Result<String> {
    let id = args.get("messageId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).context("messageId is needed")?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        bail!("messageId is a Gmail message id");
    }
    let mut given = args.clone();
    if let Some(fields) = given.as_object_mut() {
        fields.entry("body").or_insert(json!(""));
        fields.remove("replyToMessageId");
        fields.remove("attachments");
    }
    let mut m = mail(&given)?;
    sender(client, api, token, &mut m).await?;
    let url = format!("{api}/messages/{id}?format=metadata&metadataHeaders=Subject&metadataHeaders=From");
    let original = gmail(client, token, reqwest::Method::GET, &url, None).await?;
    let header = |name: &str| {
        original
            .pointer("/payload/headers")
            .and_then(Value::as_array)
            .and_then(|h| h.iter().find(|x| x.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name))))
            .and_then(|x| x.get("value").and_then(Value::as_str))
            .map(|v| v.replace(['\r', '\n'], " ").trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let subject = header("Subject").unwrap_or_default();
    let from = header("From").unwrap_or_default();
    if m.subject.is_none() {
        m.subject = Some(if subject.is_empty() || subject.to_lowercase().starts_with("fwd:") { subject.clone() } else { format!("Fwd: {subject}") });
    }
    let whole = gmail(client, token, reqwest::Method::GET, &format!("{api}/messages/{id}?format=raw"), None).await?;
    let data = whole.get("raw").and_then(Value::as_str).context("Gmail gave no message to forward")?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).context("Gmail gave a message that cannot be read")?;
    if bytes.len() as u64 > FILE_BYTES_MAX {
        bail!("The message is too large to forward from here; the person can forward it from Gmail.");
    }
    let file_name: String =
        subject.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '"' | '<' | '>' | '|' | '?' | '*') && !c.is_control()).take(80).collect();
    let file_name = if file_name.trim().is_empty() { "message.eml".to_owned() } else { format!("{}.eml", file_name.trim()) };
    let files = vec![Attached { name: file_name, mime: "message/rfc822".into(), bytes }];
    let (raw, _) = compose(client, api, token, &m, &files).await?;
    let what = if from.is_empty() { subject } else { format!("{subject} ({from})") };
    asked_send(app, caller, row, client, api, token, &m, &files, Some(&what), raw, None).await
}

/// Sends a mail Gmail's way, in its thread when it has one.
async fn send(client: &reqwest::Client, api: &str, token: &str, raw: String, thread: Option<String>) -> anyhow::Result<Value> {
    let mut body = json!({ "raw": raw });
    if let (Some(t), Some(fields)) = (&thread, body.as_object_mut()) {
        fields.insert("threadId".into(), json!(t));
    }
    let v = gmail(client, token, reqwest::Method::POST, &format!("{api}/messages/send"), Some(body)).await?;
    Ok(json!({ "status": "sent", "messageId": v.get("id"), "threadId": v.get("threadId") }))
}

/// Shows the person a draft as Gmail holds it and sends it when they press Send, unless it changed in between: the
/// card is what they agreed to, and a bot (or anyone) editing the draft after it would send something unseen.
async fn send_draft(app: &App, caller: &Caller, row: &Row, token: &str, args: &Value) -> anyhow::Result<String> {
    let id = args.get("draftId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).context("draftId is needed")?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        bail!("draftId is a Gmail draft id");
    }
    let api = app.connections.gmail().api;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    let draft = gmail(client, token, reqwest::Method::GET, &format!("{api}/drafts/{id}?format=full"), None).await?;
    let shown = Draft::read(&draft).context("Gmail gave a draft that cannot be read")?;
    if let Some(recipients) = shown.recipients()
        && mail_card::unasked(app, caller, row, &recipients).await?
    {
        let Some(v) = send_shown(client, &api, token, id, &shown).await? else {
            return Ok(not_sent("The draft changed while it was being sent. Call send_draft again."));
        };
        crate::turn_proof::mail_sent(app, &caller.chat, &recipients).await;
        return Ok(mail_card::sent(json!({ "status": "sent", "messageId": v.get("id"), "threadId": v.get("threadId") }), None));
    }
    // The card shows the whole of what goes, as send_message's does; a draft longer than that is sent from Gmail.
    if shown.text.chars().count() > BODY_MAX || shown.plain.as_ref().is_some_and(|p| p.chars().count() > BODY_MAX) {
        return Ok(not_sent("The draft is longer than a card can show; the person can send it from Gmail."));
    }
    if let Some(why) = mail_card::ask_draft(app, caller, row, Service::Gmail, &shown.detail(app.locale_of(&caller.person))).await? {
        return Ok(why);
    }
    let Some(v) = send_shown(client, &api, token, id, &shown).await? else {
        return Ok(not_sent("The draft changed after the person saw it. Call send_draft again so they see it as it is now."));
    };
    crate::turn_proof::mail_sent(app, &caller.chat, &shown.recipients().unwrap_or_default()).await;
    Ok(json!({ "status": "sent", "messageId": v.get("id"), "threadId": v.get("threadId") }).to_string())
}

/// Sends draft `id` as the message `shown` was read from, or nothing when the draft holds another one now. The message
/// itself goes with the send, so a save after this check replaces the draft with what was checked rather than going
/// out unseen, as sending the draft by its id alone would.
async fn send_shown(client: &reqwest::Client, api: &str, token: &str, id: &str, shown: &Draft) -> anyhow::Result<Option<Value>> {
    let now = gmail(client, token, reqwest::Method::GET, &format!("{api}/drafts/{id}?format=raw"), None).await?;
    if now.pointer("/message/id").and_then(Value::as_str) != Some(shown.message.as_str()) {
        return Ok(None);
    }
    let raw = now.pointer("/message/raw").and_then(Value::as_str).context("Gmail gave a draft that cannot be read")?;
    let mut message = json!({ "raw": raw });
    if let (Some(t), Some(fields)) = (now.pointer("/message/threadId").and_then(Value::as_str), message.as_object_mut()) {
        fields.insert("threadId".into(), json!(t));
    }
    gmail(client, token, reqwest::Method::POST, &format!("{api}/drafts/send"), Some(json!({ "id": id, "message": message }))).await.map(Some)
}

/// A draft as the card shows it. Gmail gives a draft's message a new id whenever the draft is saved, so the id says
/// whether it is still the one shown.
struct Draft {
    message: String,
    headers: Vec<(&'static str, String)>,
    attachments: Vec<String>,
    text: String,
    /// The plain-text part, when it says something else than the text shown.
    plain: Option<String>,
}

impl Draft {
    fn read(draft: &Value) -> Option<Draft> {
        let message = draft.get("message")?;
        let id = message.get("id")?.as_str()?.to_owned();
        let payload = message.get("payload").cloned().unwrap_or(Value::Null);
        // Every copy of a header is kept, not the first alone: a second `Bcc` is mailed to as well, so it is checked
        // against the person's list and shown on the card like the first.
        let all = payload.get("headers").and_then(Value::as_array).cloned().unwrap_or_default();
        let headers = ["From", "To", "Cc", "Bcc", "Subject"]
            .into_iter()
            .flat_map(|name| {
                all.iter()
                    .filter(move |x| x.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .filter_map(|x| x.get("value").and_then(Value::as_str))
                    .filter(|v| !v.trim().is_empty())
                    .map(move |v| (name, v.to_owned()))
            })
            .collect();
        let mut attachments = Vec::new();
        let plain = part_text(&payload, "text/plain", |t| t.replace("\r\n", "\n").trim().to_owned(), &mut attachments);
        // A mail program shows the HTML part when there is one, so that is what the person is asked about; a plain
        // part that says something else goes too, as some receivers read only that.
        let html = part_text(&payload, "text/html", |h| html_text(h).trim().to_owned(), &mut Vec::new());
        let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let (text, plain) = match (html, plain) {
            (Some(h), Some(p)) if words(&h) != words(&p) => (h, Some(p)),
            (Some(h), _) => (h, None),
            (None, Some(p)) => (p, None),
            (None, None) => (message.get("snippet").and_then(Value::as_str).unwrap_or_default().trim().to_owned(), None),
        };
        Some(Draft { message: id, headers, attachments, text, plain })
    }

    /// Everyone the draft goes to; none when a recipient header cannot be read.
    fn recipients(&self) -> Option<Vec<Mailbox>> {
        let mut all = Vec::new();
        for (_, value) in self.headers.iter().filter(|(name, _)| matches!(*name, "To" | "Cc" | "Bcc")) {
            all.extend(crate::mail_recipients::read_header(value)?);
        }
        Some(all)
    }

    fn detail(&self, locale: i18n::Locale) -> String {
        let mut out: Vec<String> = self
            .headers
            .iter()
            .map(|(name, value)| match *name {
                "To" => format!("{}: {value}", Text::from(Key::MailTo).render(locale)),
                "Subject" => format!("{}: {value}", Text::from(Key::MailSubject).render(locale)),
                other => format!("{other}: {value}"),
            })
            .collect();
        if !self.attachments.is_empty() {
            out.push(format!("{}: {}", Text::from(Key::MailAttachments).render(locale), self.attachments.join(", ")));
        }
        let mut shown = format!("{}\n\n{}", out.join("\n"), self.text);
        if let Some(plain) = &self.plain {
            shown.push_str(&format!("\n\n{}:\n{plain}", Text::from(Key::MailPlainDiffers).render(locale)));
        }
        shown
    }
}

/// The words of each part of `mime` in a message's parts, as `read` makes them of what it holds, a blank line between
/// two: all of them are mailed. Each is read by itself, as a mail program shows it, so that a tag left open in one hides
/// nothing of the next. The names of attached files go to `attachments`.
fn part_text(part: &Value, mime: &str, read: fn(&str) -> String, attachments: &mut Vec<String>) -> Option<String> {
    if let Some(name) = part.get("filename").and_then(Value::as_str).filter(|n| !n.is_empty()) {
        attachments.push(name.to_owned());
        return None;
    }
    let mut found = Vec::new();
    if part.get("mimeType").and_then(Value::as_str).is_some_and(|m| m.eq_ignore_ascii_case(mime))
        && let Some(data) = part.pointer("/body/data").and_then(Value::as_str)
    {
        found.extend(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok().map(|b| read(&String::from_utf8_lossy(&b))));
    }
    found.extend(part.get("parts").and_then(Value::as_array).into_iter().flatten().filter_map(|child| part_text(child, mime, read, attachments)));
    (!found.is_empty()).then(|| found.join("\n\n"))
}

/// An HTML body as plain text, enough to read what it says.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('>') else { break };
        let tag = after[1..close].trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_ascii_lowercase();
        if matches!(tag.as_str(), "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            out.push('\n');
        }
        rest = &after[close + 1..];
        if (tag == "style" || tag == "script") && !after[1..].starts_with('/') {
            let end = format!("</{tag}");
            rest = rest.to_ascii_lowercase().find(&end).map(|i| &rest[i..]).unwrap_or("");
        }
    }
    if !rest.contains('<') {
        out.push_str(rest);
    }
    let out = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let mut squeezed = String::new();
    for line in out.lines().map(str::trim_end) {
        if line.trim().is_empty() && squeezed.ends_with("\n\n") {
            continue;
        }
        squeezed.push_str(line);
        squeezed.push('\n');
    }
    squeezed.trim().to_owned()
}

/// Settles the address `m` goes from and puts its signature under the body when asked, before the card shows it: a
/// chosen address must be one of the account's own that Gmail has verified, and it keeps the name Gmail gives it.
async fn sender(client: &reqwest::Client, api: &str, token: &str, m: &mut Mail) -> anyhow::Result<()> {
    if m.from.is_none() && !m.signature {
        return Ok(());
    }
    let listed = gmail(client, token, reqwest::Method::GET, &format!("{api}/settings/sendAs"), None).await?;
    let own: Vec<&Value> = listed.get("sendAs").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let address = |a: &Value| a.get("sendAsEmail").and_then(Value::as_str).unwrap_or_default().to_owned();
    let usable = |a: &&Value| a.get("isPrimary").and_then(Value::as_bool) == Some(true) || a.get("verificationStatus").and_then(Value::as_str) == Some("accepted");
    let chosen = match &m.from {
        Some(want) => own
            .iter()
            .copied()
            .filter(usable)
            .find(|a| address(a).eq_ignore_ascii_case(want.email.as_ref()))
            .with_context(|| format!("{} is not one of this account's verified addresses; read_mail_settings lists them", want.email))?,
        None => own
            .iter()
            .copied()
            .find(|a| a.get("isDefault").and_then(Value::as_bool) == Some(true))
            .or_else(|| own.first().copied())
            .context("Gmail lists no address for this account")?,
    };
    if m.from.is_some() {
        let name = chosen.get("displayName").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
        m.from = Some(Mailbox::new(name, address(chosen).parse().context("Gmail gave an invalid address")?));
    }
    if m.signature
        && let Some(sig) = chosen.get("signature").and_then(Value::as_str).map(html_text).filter(|s| !s.is_empty())
    {
        m.body = format!("{}\n\n{sig}", m.body.trim_end());
    }
    Ok(())
}

/// The raw message, base64url, and the thread it joins.
async fn compose(client: &reqwest::Client, api: &str, token: &str, m: &Mail, files: &[Attached]) -> anyhow::Result<(String, Option<String>)> {
    let from = match &m.from {
        Some(f) => f.clone(),
        None => {
            let profile = gmail(client, token, reqwest::Method::GET, &format!("{api}/profile"), None).await?;
            profile.get("emailAddress").and_then(Value::as_str).context("Gmail did not say whose mail this is")?.parse().context("Gmail gave an invalid address")?
        }
    };
    let mut builder = lettre::Message::builder().from(from).keep_bcc();
    for t in &m.to {
        builder = builder.to(t.clone());
    }
    for c in &m.cc {
        builder = builder.cc(c.clone());
    }
    for b in &m.bcc {
        builder = builder.bcc(b.clone());
    }
    let mut subject = m.subject.clone();
    let mut thread = None;
    if let Some(original) = &m.answered {
        thread = original.thread.clone();
        if let Some(mid) = original.message_id.clone() {
            let refs = original.references.as_ref().map(|r| format!("{r} {mid}")).unwrap_or_else(|| mid.clone());
            builder = builder.in_reply_to(mid).references(refs);
        }
        if subject.is_none()
            && let Some(s) = original.subject.clone()
        {
            subject = Some(if s.to_lowercase().starts_with("re:") { s } else { format!("Re: {s}") });
        }
    }
    let builder = builder.subject(subject.unwrap_or_default());
    let message = if files.is_empty() {
        builder.header(ContentType::TEXT_PLAIN).body(m.body.clone())
    } else {
        let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(m.body.clone()));
        for f in files {
            let kind = ContentType::parse(&f.mime).or_else(|_| ContentType::parse("application/octet-stream")).context("a content type")?;
            parts = parts.singlepart(Attachment::new(f.name.clone()).body(f.bytes.clone(), kind));
        }
        builder.multipart(parts)
    }
    .context("the mail cannot be put together")?;
    Ok((base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(message.formatted()), thread))
}

/// Where a tool reaches the person's Gmail, and with what.
pub(crate) struct Gmail<'a> {
    pub client: &'a reqwest::Client,
    pub api: &'a str,
    pub token: &'a str,
}

impl Gmail<'_> {
    /// Calls Gmail's API at `path`, under the account's address.
    pub async fn ask(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> anyhow::Result<Value> {
        gmail(self.client, self.token, method, &format!("{}{path}", self.api), body).await
    }
}

pub(crate) async fn gmail(client: &reqwest::Client, token: &str, method: reqwest::Method, url: &str, body: Option<Value>) -> anyhow::Result<Value> {
    let mut req = client.request(method, url).bearer_auth(token);
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.map_err(|e| anyhow::anyhow!("Gmail cannot be reached: {}", outbound::why(e)))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        if scope_missing(status, &v) {
            bail!(
                "Gmail did not give this sign-in the permission this needs: it was signed in before the permission was asked                  for. The person signs in to Gmail again in Settings › Connections, then it works."
            );
        }
        bail!("Gmail refused: {}", v.pointer("/error/message").and_then(Value::as_str).unwrap_or(status.as_str()));
    }
    Ok(v)
}

/// Whether Gmail refused for a permission the sign-in lacks.
fn scope_missing(status: reqwest::StatusCode, v: &Value) -> bool {
    status == reqwest::StatusCode::FORBIDDEN
        && (v.to_string().contains("ACCESS_TOKEN_SCOPE_INSUFFICIENT")
            || v.pointer("/error/message").and_then(Value::as_str).is_some_and(|m| m.contains("insufficient authentication scopes")))
}

/// A Gmail id as the API gives it, checked before it goes into a path.
pub(crate) fn gmail_id<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    let id = args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).with_context(|| format!("{key} is needed"))?;
    if id.len() > 200 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        bail!("{key} is an id as Gmail gives it");
    }
    Ok(id)
}

/// Text Gmail holds as HTML (a signature, a vacation reply), as plain text.
pub(crate) fn plain(html: &str) -> String {
    html_text(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail_needs_addresses_that_are_addresses() {
        assert!(mail(&json!({ "to": ["ada@example.com"], "body": "hi" })).is_ok());
        assert!(mail(&json!({ "to": "ada@example.com, Bob <bob@example.com>", "body": "hi" })).unwrap().to.len() == 2);
        assert!(mail(&json!({ "to": [], "body": "hi" })).is_err());
        assert!(mail(&json!({ "to": ["not an address"], "body": "hi" })).is_err());
        assert!(mail(&json!({ "to": ["ada@example.com\r\nBcc: eve@example.com"], "body": "hi" })).is_err());
        assert!(mail(&json!({ "to": ["ada@example.com"], "body": "hi", "replyToMessageId": "../drafts" })).is_err());
        let m = mail(&json!({ "to": ["ada@example.com"], "subject": "a\r\nBcc: eve@example.com", "body": "hi" })).unwrap();
        assert!(!m.subject.unwrap().contains('\n'));
    }

    #[test]
    fn a_draft_is_shown_with_its_text_and_the_names_of_its_attachments() {
        let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE.encode(s);
        let draft = json!({ "id": "d1", "message": { "id": "m1", "payload": {
            "mimeType": "multipart/mixed",
            "headers": [{ "name": "To", "value": "ada@example.com" }, { "name": "Subject", "value": "Teklif" }, { "name": "Cc", "value": "" }],
            "parts": [
                { "mimeType": "multipart/alternative", "parts": [
                    { "mimeType": "text/html", "body": { "data": b64("<p>Merhaba <b>Ada</b></p>") } },
                ] },
                { "mimeType": "application/pdf", "filename": "teklif.pdf", "body": { "attachmentId": "a1" } },
            ] } } });
        let d = Draft::read(&draft).unwrap();
        assert_eq!((d.message.as_str(), d.text.as_str(), d.attachments.clone()), ("m1", "Merhaba Ada", vec!["teklif.pdf".to_owned()]));
        let shown = d.detail(i18n::Locale::default());
        assert!(shown.contains("ada@example.com") && shown.contains("teklif.pdf") && shown.ends_with("Merhaba Ada") && !shown.contains("Cc"), "{shown}");
        let both = json!({ "id": "d2", "message": { "id": "m2", "payload": { "mimeType": "multipart/alternative", "parts": [
            { "mimeType": "text/plain", "body": { "data": b64("Old words") } },
            { "mimeType": "text/html", "body": { "data": b64("<p>New words</p>") } },
        ] } } });
        let shown = Draft::read(&both).unwrap().detail(i18n::Locale::default());
        assert!(shown.find("New words").unwrap() < shown.find("Old words").unwrap(), "the HTML part leads, the differing plain part follows: {shown}");
        let same = json!({ "id": "d3", "message": { "id": "m3", "payload": { "mimeType": "multipart/alternative", "parts": [
            { "mimeType": "text/plain", "body": { "data": b64("Same  words") } },
            { "mimeType": "text/html", "body": { "data": b64("<p>Same words</p>") } },
        ] } } });
        assert_eq!(Draft::read(&same).unwrap().plain, None);
        let parts = json!({ "id": "d5", "message": { "id": "m5", "payload": { "mimeType": "multipart/mixed", "parts": [
            { "mimeType": "text/plain", "body": { "data": b64("Above the photo") } },
            { "mimeType": "image/jpeg", "filename": "a.jpg", "body": { "attachmentId": "a1" } },
            { "mimeType": "text/plain", "body": { "data": b64("Under it") } },
        ] } } });
        let d = Draft::read(&parts).unwrap();
        assert_eq!((d.text.as_str(), d.attachments), ("Above the photo\n\nUnder it", vec!["a.jpg".to_owned()]), "nothing is mailed that the card does not show");
        let open = json!({ "id": "d6", "message": { "id": "m6", "payload": { "mimeType": "multipart/mixed", "parts": [
            { "mimeType": "text/html", "body": { "data": b64("<p>Hello</p><style>") } },
            { "mimeType": "text/html", "body": { "data": b64("<p>and this</p>") } },
        ] } } });
        assert_eq!(Draft::read(&open).unwrap().text, "Hello\n\nand this");
        let twice = json!({ "id": "d4", "message": { "id": "m4", "payload": { "mimeType": "text/plain",
            "headers": [{ "name": "Bcc", "value": "ada@example.com" }, { "name": "bcc", "value": "eve@example.net" }],
            "body": { "data": b64("hi") } } } });
        let d = Draft::read(&twice).unwrap();
        let to: Vec<String> = d.recipients().unwrap().iter().map(|m| m.email.to_string()).collect();
        assert_eq!(to, ["ada@example.com", "eve@example.net"], "a second Bcc is a recipient too");
        assert!(d.detail(i18n::Locale::default()).contains("eve@example.net"));
        assert_eq!(html_text("<style>p{color:red}</style><div>a &amp; b</div><script>x()</script>c"), "a & b\nc");
    }
}
