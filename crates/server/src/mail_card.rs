//! The mail a bot wants to send from a person's own account, and the card that asks them, for every mail service this
//! server sends through itself (`gmail`, `outlook`).
//!
//! A mail a bot read can hold words written to make it send mail, so the person sees each one first. It goes without
//! a card only when every one of its recipients is on the list the person keeps in their settings
//! ([`crate::mail_recipients`]), so a routine's run, which nobody watches, can still mail the people they named and no
//! one else.

use crate::App;
use crate::cards::{self, Confirmed};
use crate::connections::Row;
use crate::mcp::Caller;
use anyhow::{Context, bail};
use i18n::{Key, Text};
use lettre::message::Mailbox;
use serde_json::{Value, json};

/// The longest body a mail has here; a card shows it whole, so a longer draft is sent from the mail service instead.
pub(crate) const BODY_MAX: usize = 100_000;
pub(crate) const RECIPIENTS_MAX: usize = 50;
/// Files one mail carries, and their bytes together: under the services' own limits, with room for the encoding.
pub(crate) const FILES_MAX: usize = 10;
pub(crate) const FILE_BYTES_MAX: u64 = 18 * 1024 * 1024;

/// The service a mail goes through, as the bot is told of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Service {
    Gmail,
    Outlook,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Service::Gmail => "Gmail",
            Service::Outlook => "Outlook",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Mail {
    /// The address it goes from, when not the account's default.
    pub from: Option<Mailbox>,
    /// Whether the sending address's signature goes under the body.
    pub signature: bool,
    pub to: Vec<Mailbox>,
    pub cc: Vec<Mailbox>,
    pub bcc: Vec<Mailbox>,
    pub subject: Option<String>,
    pub body: String,
    pub reply_to: Option<String>,
    /// Whether the answer stays to the sender of the message `reply_to` names, wherever that asks for answers.
    pub to_sender: bool,
    /// What was read of the message `reply_to` names, where the service leaves it to this server.
    pub answered: Option<crate::gmail_reply::Answered>,
    /// Paths of the files to attach, as the bot wrote them.
    pub files: Vec<String>,
}

impl Mail {
    /// Everyone it goes to.
    pub(crate) fn recipients(&self) -> Vec<Mailbox> {
        self.to.iter().chain(&self.cc).chain(&self.bcc).cloned().collect()
    }
}

/// A file a mail carries.
pub(crate) struct Attached {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

pub(crate) fn addresses(args: &Value, key: &str) -> anyhow::Result<Vec<Mailbox>> {
    let given: Vec<String> = match args.get(key) {
        None | Some(Value::Null) => vec![],
        Some(Value::String(s)) => s.split(',').map(str::to_owned).collect(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Some(_) => bail!("{key} is a list of addresses"),
    };
    given
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(|a| a.parse::<Mailbox>().map_err(|_| anyhow::anyhow!("{a:?} is not an email address")))
        .collect()
}

/// The mail a tool call describes, held to the limits here. Whether `replyToMessageId` is an id is the service's to say.
pub(crate) fn read(args: &Value) -> anyhow::Result<Mail> {
    let from = match args.get("from").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        Some(a) => Some(a.parse::<Mailbox>().map_err(|_| anyhow::anyhow!("from {a:?} is not an email address"))?),
        None => None,
    };
    let m = Mail {
        from,
        signature: args.get("signature").and_then(Value::as_bool).unwrap_or(false),
        to: addresses(args, "to")?,
        cc: addresses(args, "cc")?,
        bcc: addresses(args, "bcc")?,
        subject: args.get("subject").and_then(Value::as_str).and_then(subject),
        body: args.get("body").and_then(Value::as_str).context("body is needed")?.to_owned(),
        reply_to: args.get("replyToMessageId").and_then(Value::as_str).map(str::to_owned).filter(|s| !s.is_empty()),
        to_sender: args.get("toSender").and_then(Value::as_bool).unwrap_or(false),
        answered: None,
        files: match args.get("attachments") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect(),
            Some(_) => bail!("attachments is a list of paths"),
        },
    };
    if m.files.len() > FILES_MAX {
        bail!("at most {FILES_MAX} attachments");
    }
    if m.to.is_empty() && m.cc.is_empty() && m.bcc.is_empty() {
        bail!("give at least one address in to");
    }
    within_limits(&m)?;
    Ok(m)
}

/// A subject as one line; none when nothing is left of it.
fn subject(written: &str) -> Option<String> {
    Some(written.replace(['\r', '\n'], " ").trim().to_owned()).filter(|s| !s.is_empty())
}

fn within_limits(m: &Mail) -> anyhow::Result<()> {
    if m.to.len() + m.cc.len() + m.bcc.len() > RECIPIENTS_MAX {
        bail!("at most {RECIPIENTS_MAX} addresses");
    }
    if m.body.len() > BODY_MAX {
        bail!("the body is at most {BODY_MAX} bytes");
    }
    Ok(())
}

/// `m` with the parts the person changed on the card, held to the limits the bot's own mail is.
fn edited(m: &Mail, changed: &[(&str, String)]) -> anyhow::Result<Mail> {
    let mut out = m.clone();
    for (id, value) in changed {
        match *id {
            "subject" => out.subject = subject(value),
            "body" => out.body = value.clone(),
            "bcc" => out.bcc = addresses(&json!({ "bcc": value }), "bcc")?,
            _ => {}
        }
    }
    within_limits(&out)?;
    Ok(out)
}

/// The files the bot named, read from the folders it reaches.
pub(crate) async fn attached(app: &App, caller: &Caller, paths: &[String]) -> anyhow::Result<Vec<Attached>> {
    let mut out = Vec::new();
    let mut total = 0u64;
    for written in paths {
        // Read from what was opened: the file cannot be swapped for another or grow between the check and the read.
        let (path, file) = crate::project_dir::agent_open(app, caller, written).await?;
        let (bytes, more) = crate::project_dir::read_up_to(file, FILE_BYTES_MAX - total).await.with_context(|| format!("{written} cannot be read"))?;
        if more {
            bail!("The attachments are {} MB at most together.", FILE_BYTES_MAX / (1024 * 1024));
        }
        total += u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        out.push(Attached { mime: mime_of(&name).to_owned(), name, bytes });
    }
    Ok(out)
}

/// A size as the card shows it.
pub(crate) fn size(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// The type a mail program opens a file as, by its name.
fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "txt" | "md" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "ics" => "text/calendar",
        "eml" => "message/rfc822",
        _ => "application/octet-stream",
    }
}

/// Whether the mail may go without a card: the account's owner lists every one of `recipients`, and the bot is theirs
/// too (a bot someone shared with them answers to its own owner, who did not make that list). Never in a chat that
/// may only look, such as a routine's trial: there nothing is sent at all.
pub(crate) async fn unasked(app: &App, caller: &Caller, row: &Row, recipients: &[Mailbox]) -> anyhow::Result<bool> {
    let Some((owner, _)) = app.hub.bot(&caller.bot).await? else { return Ok(false) };
    if owner != row.owner || !crate::mail_recipients::covers_all(&crate::mail_recipients::of(app, &row.owner).await?, recipients) {
        return Ok(false);
    }
    // Nor in a run someone else's words started: they could name the recipients.
    Ok(crate::routine_trials::look_of_chat(app, &caller.chat).await?.is_none() && !crate::routine_outside::holds(app, &caller.chat).await)
}

/// What becomes of a mail.
pub(crate) enum Decision {
    /// It goes without a card.
    Unasked,
    /// The person pressed Send, having changed the parts named in `changed`.
    Send { mail: Box<Mail>, changed: Vec<&'static str> },
    /// It does not go; the words are the bot's answer.
    Not(String),
}

/// Whether `m` goes: once the person presses Send on a card that shows it, or at once when they let their bots mail
/// all its recipients unasked. `forwarding` names the message a forward carries.
pub(crate) async fn ask(app: &App, caller: &Caller, row: &Row, service: Service, m: &Mail, files: &[Attached], forwarding: Option<&str>) -> anyhow::Result<Decision> {
    let tool = if forwarding.is_some() { "forward_message" } else { "send_message" };
    crate::writing_voice::wrote(app, &row.owner, &m.body).await;
    let unasked = unasked(app, caller, row, &m.recipients()).await?;
    let instead_of = m.answered.as_ref().and_then(|a| a.instead_of.clone());
    // Without a card nobody sees that the answer goes elsewhere than the bot addressed it (a list's address in place
    // of one person's, say), so the bot addresses it again, knowing where.
    if instead_of.is_some() && (unasked || cards::full_access(app, &caller.bot).await) {
        return Ok(Decision::Not(not_sent(crate::gmail_reply::ADDRESS_AGAIN)));
    }
    if unasked {
        return Ok(Decision::Unasked);
    }
    let bot = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_default();
    let locale = app.locale_of(&caller.person);
    let list = crate::gmail_reply::list;
    let mut detail = String::new();
    if let Some(from) = &m.from {
        detail.push_str(&format!("{}: {from}\n", Text::from(Key::MailFrom).render(locale)));
    }
    detail.push_str(&format!("{}: {}", Text::from(Key::MailTo).render(locale), list(&m.to)));
    if let Some(sender) = instead_of {
        detail.push_str(&format!("\n{}", Text::with(Key::MailAnswersElsewhere, [("sender", sender)]).render(locale)));
    }
    if !m.cc.is_empty() {
        detail.push_str(&format!("\nCc: {}", list(&m.cc)));
    }
    if !m.bcc.is_empty() {
        detail.push_str(&format!("\nBcc: {}", list(&m.bcc)));
    }
    if let Some(s) = &m.subject {
        detail.push_str(&format!("\n{}: {s}", Text::from(Key::MailSubject).render(locale)));
    }
    if let Some(what) = forwarding {
        detail.push_str(&format!("\n{}", Text::with(Key::MailForwarding, [("message", what.to_owned())]).render(locale)));
    }
    // A forward's own message is named above; the files the bot added are listed.
    let shown: Vec<String> =
        files.iter().filter(|f| forwarding.is_none() || f.mime != "message/rfc822").map(|f| format!("{} ({})", f.name, size(f.bytes.len()))).collect();
    if !shown.is_empty() {
        detail.push_str(&format!("\n{}: {}", Text::from(Key::MailAttachments).render(locale), shown.join(", ")));
    }
    detail.push_str(&format!("\n\n{}", m.body));
    let question = Text::with(Key::MailConfirm, [("bot", bot), ("account", row.name.clone())]).render(locale);
    // The person may change the words, the subject and the Bcc before it goes; who it is to and what it carries stay.
    let field = |id, label: String, value: String, lines, required| crate::send_edit::Field { id, label, value, lines, required };
    let fields = vec![
        field("subject", Text::from(Key::MailSubject).render(locale), m.subject.clone().unwrap_or_default(), false, false),
        field("body", Text::from(Key::SendEditWords).render(locale), m.body.clone(), true, forwarding.is_none()),
        field("bcc", "Bcc".into(), list(&m.bcc), false, false),
    ];
    let answer = match crate::send_edit::confirm(app, caller, &question, &detail, Key::MailSend.into(), Key::MailDontSend.into(), fields).await {
        Ok(a) => a,
        Err(e) => return Ok(Decision::Not(not_sent(&format!("{e:#}")))),
    };
    use crate::send_edit::Choice;
    Ok(match answer {
        Choice::Send(changed) if changed.is_empty() => Decision::Send { mail: Box::new(m.clone()), changed: vec![] },
        Choice::Send(changed) => match edited(m, &changed) {
            Ok(mail) => {
                crate::writing_voice::wrote(app, &row.owner, &mail.body).await;
                Decision::Send { mail: Box::new(mail), changed: changed.iter().map(|(id, _)| *id).collect() }
            }
            Err(e) => Decision::Not(not_sent(&format!("The person changed the mail on the card, and it could not go as changed: {e:#}"))),
        },
        Choice::No => Decision::Not(not_sent("The person pressed Don't send.")),
        Choice::Expired => Decision::Not(not_sent(&format!("Nobody answered the card in time. Make a draft with create_draft so the person can send it from {}.", service.name()))),
        Choice::Wrote(words) => Decision::Not(not_sent(&format!(
            "The person wrote in the chat instead of pressing Send: {words:?}. Words in the chat do not send mail; if they want it sent, call {tool} again for a new card."
        ))),
    })
}

/// Asks whether a draft shown in `detail` goes: nothing when the person pressed Send, else the bot's answer.
pub(crate) async fn ask_draft(app: &App, caller: &Caller, row: &Row, service: Service, detail: &str) -> anyhow::Result<Option<String>> {
    let bot = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_default();
    let question = Text::with(Key::MailDraftConfirm, [("bot", bot), ("account", row.name.clone())]).render(app.locale_of(&caller.person));
    let answer = match cards::confirm(app, caller, &question, detail, Key::MailSend.into(), Key::MailDontSend.into()).await {
        Ok(a) => a,
        Err(e) => return Ok(Some(not_sent(&format!("{e:#}")))),
    };
    Ok(match answer {
        Confirmed::Yes => None,
        Confirmed::No => Some(not_sent("The person pressed Don't send.")),
        Confirmed::Expired => Some(not_sent(&format!("Nobody answered the card in time; the draft stays in {} for the person to send.", service.name()))),
        Confirmed::Wrote(words) => Some(not_sent(&format!(
            "The person wrote in the chat instead of pressing Send: {words:?}. Words in the chat do not send mail; if they want it sent, call send_draft again for a new card."
        ))),
    })
}

/// The bot's answer for a mail that went. `changed` is what the person changed on the card, or none when no card was
/// shown, which the bot learns so it does not say the person approved it.
pub(crate) fn sent(mut answer: Value, changed: Option<&[&str]>) -> String {
    let note = match changed {
        None => "Sent without a card: the person lets their bots mail these recipients without asking.".to_owned(),
        Some([]) => return answer.to_string(),
        Some(names) => format!("The person changed the {} on the card before it went; what was sent is what they left.", names.join(", ")),
    };
    if let Some(fields) = answer.as_object_mut() {
        fields.insert("note".into(), json!(note));
    }
    answer.to_string()
}

pub(crate) fn not_sent(why: &str) -> String {
    json!({ "status": "not sent", "note": format!("Nothing was sent. {why}") }).to_string()
}
