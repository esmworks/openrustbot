//! The email trigger: new mail in the routine owner's Gmail inbox, found by asking Gmail every [`EVERY`]; with
//! `outlook`, in their Outlook inbox, asked as often (`outlook/watch.rs`); or, with `own`, mail to the bot's own
//! address, read from what the server keeps of it as it arrives.
//!
//! Mail counts from when the trigger was turned on (`since:email` in `routine_events`), so what is in the inbox
//! already never starts a run. Each poll asks for the inbox's mail since then, reads each message it has not read
//! yet and offers it to the routine's filter; the message's key keeps one mail from starting two runs, which lets the
//! point mail counts from move on only a little behind the poll (Gmail may show a mail a while after its date).

use crate::App;
use crate::gmail::gmail;
use crate::routine_filter;
use crate::routine_triggers::{self as triggers, Fired};
use base64::Engine;
use protocol::Routine;
use serde_json::Value;
use std::time::Duration;

/// How often the inbox is looked at.
pub const EVERY: i64 = 2 * 60_000;
/// How far behind a poll the point mail counts from is kept.
pub(crate) const OVERLAP: i64 = 5 * 60_000;
/// The most mail one poll of one routine reads.
pub(crate) const BATCH: usize = 30;
/// The ids one page of Gmail's list gives, and the most pages one poll asks for.
const PAGE: usize = 100;
const PAGES_MAX: usize = 10;
const ONE_POLL: Duration = Duration::from_secs(60);

/// The mailbox an email trigger watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mailbox {
    Gmail,
    Outlook,
    /// The bot's own address.
    Own,
}

impl Mailbox {
    pub fn named(t: &protocol::EmailTrigger) -> Mailbox {
        match (t.own, t.outlook) {
            (true, _) => Mailbox::Own,
            (false, true) => Mailbox::Outlook,
            (false, false) => Mailbox::Gmail,
        }
    }

    /// The one the routine watches now: none while it is off or has no email trigger.
    pub fn of(routine: &Routine) -> Option<Mailbox> {
        routine.settings.email.as_ref().filter(|_| routine.enabled).map(Mailbox::named)
    }
}

/// A message as the filter and the run read it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Mail {
    pub id: String,
    pub at: i64,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// The addresses of a header, each as written (`Ada <ada@example.com>`) and as the bare address.
pub(crate) fn addresses(header: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut quoted = false;
    let mut piece = String::new();
    let mut pieces = Vec::new();
    for c in header.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                piece.push(c);
            }
            ',' if !quoted => pieces.push(std::mem::take(&mut piece)),
            _ => piece.push(c),
        }
    }
    pieces.push(piece);
    for p in pieces.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        out.push(p.to_owned());
        if let (Some(open), Some(close)) = (p.rfind('<'), p.rfind('>'))
            && open < close
        {
            out.push(p[open + 1..close].trim().to_owned());
        }
    }
    out
}

fn header(message: &Value, name: &str) -> String {
    message
        .pointer("/payload/headers")
        .and_then(Value::as_array)
        .and_then(|h| h.iter().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))))
        .and_then(|x| x["value"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// The words of the `text/plain` parts, whole message or nested, a blank line between two: what is written under a
/// picture is a part of its own. An attached file is none of them, nor what another mail attached to it says.
pub(crate) fn plain_part(part: &Value) -> Option<String> {
    if part["filename"].as_str().is_some_and(|n| !n.is_empty()) || part["mimeType"].as_str().is_some_and(|m| m.starts_with("message/")) {
        return None;
    }
    if part["mimeType"].as_str() == Some("text/plain")
        && let Some(data) = part.pointer("/body/data").and_then(Value::as_str)
    {
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()?;
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    let all: Vec<String> = part["parts"].as_array()?.iter().filter_map(plain_part).collect();
    (!all.is_empty()).then(|| all.join("\n\n"))
}

pub(crate) fn read(message: &Value) -> Mail {
    let text = message
        .get("payload")
        .and_then(plain_part)
        .filter(|t| !t.trim().is_empty())
        .or_else(|| message["snippet"].as_str().map(str::to_owned))
        .unwrap_or_default();
    Mail {
        id: message["id"].as_str().unwrap_or_default().to_owned(),
        at: message["internalDate"].as_str().and_then(|d| d.parse().ok()).unwrap_or_default(),
        from: header(message, "From"),
        to: header(message, "To"),
        subject: header(message, "Subject"),
        text,
    }
}

pub(crate) fn passes(filter: &str, mail: &Mail) -> bool {
    routine_filter::passes(filter, |field| match field {
        "from" => addresses(&mail.from),
        "to" => addresses(&mail.to),
        "subject" => vec![mail.subject.clone()],
        "text" => vec![mail.text.clone()],
        _ => vec![],
    })
}

/// Refuses mail to the bot's own address for a bot that has none.
pub async fn check_own(app: &App, bot: &str, t: Option<&protocol::EmailTrigger>) -> Result<(), crate::notes::Error> {
    if t.is_some_and(|t| t.own) && crate::bot_mail::address_of(app, bot).await?.is_none() {
        return Err(crate::notes::Error::Refused(i18n::Key::RoutineMailNoAddress.into()));
    }
    Ok(())
}

/// A mail reached `bot`'s own address: the routines that watch it look now, not at the next poll.
pub async fn arrived(app: &App, bot: &str) {
    let now = crate::now_ms();
    for (owner, routine) in triggers::with(app, "email", None).await.into_iter().filter(|(_, r)| r.bot == bot && Mailbox::of(r) == Some(Mailbox::Own)) {
        if let Err(e) = poll_own(app, &owner, &routine, now).await {
            tracing::debug!(routine = routine.id, "cannot read the bot's mail: {e:#}");
        }
    }
}

/// A kept mail: its id, sender's address and name, recipient, subject, words, when it came and where it asks for answers.
type Kept = (String, String, String, String, String, String, i64, String);

/// The mail kept for the routine's bot since the trigger came on, oldest first, offered to its filter as Gmail's is.
async fn poll_own(app: &App, owner: &str, routine: &Routine, now: i64) -> anyhow::Result<()> {
    let Some(since) = triggers::noted(app, &routine.id, "since:email").await else {
        triggers::note(app, &routine.id, "since:email", now).await;
        return Ok(());
    };
    let rows: Vec<Kept> = sqlx::query_as(
        "SELECT id, from_addr, from_name, to_addr, subject, text, received_at, reply_to FROM bot_mails WHERE bot = ? AND received_at >= ?
         ORDER BY received_at, rowid LIMIT ?",
    )
    .bind(&routine.bot)
    .bind(since)
    .bind(BATCH as i64)
    .fetch_all(&app.hub.read)
    .await?;
    let filter = routine.settings.email.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
    let mut upto = since;
    for (id, from_addr, from_name, to, subject, text, at, reply_to) in rows {
        let key = format!("botmail:{id}");
        if !triggers::seen(app, &routine.id, &key).await {
            let from = if from_name.trim().is_empty() { from_addr } else { format!("{from_name} <{from_addr}>") };
            let mail = Mail { id, at, from, to, subject, text };
            if !passes(filter, &mail) {
                let _ = triggers::claim(app, &routine.id, &key).await;
            } else {
                let answers = crate::bot_mail::answers_line(&reply_to);
                let given = triggers::cut(&format!("New email to your address\nFrom: {}\n{answers}To: {}\nSubject: {}\n\n{}", mail.from, mail.to, mail.subject, mail.text));
                if triggers::fire(app, owner, routine, &key, given).await == Fired::Later {
                    // The previous run still goes: this mail and those after it are offered again later.
                    break;
                }
            }
        }
        upto = at;
    }
    if upto > since {
        triggers::note(app, &routine.id, "since:email", upto).await;
    }
    Ok(())
}

/// Looks in each owner's inbox for the routines that watch mail.
pub async fn poll(app: &App, now: i64) {
    for (owner, routine) in triggers::with(app, "email", None).await {
        let (looked, problem) = match Mailbox::of(&routine) {
            Some(Mailbox::Gmail) => (tokio::time::timeout(ONE_POLL, poll_one(app, &owner, &routine, now)).await, "problem:email"),
            Some(Mailbox::Outlook) => (tokio::time::timeout(ONE_POLL, crate::outlook::watch(app, &owner, &routine, now)).await, "problem:outlook"),
            Some(Mailbox::Own) => {
                if let Err(e) = poll_own(app, &owner, &routine, now).await {
                    tracing::debug!(routine = routine.id, "cannot read the bot's mail: {e:#}");
                }
                continue;
            }
            None => continue,
        };
        match looked {
            Ok(Ok(())) => triggers::forget(app, &routine.id, problem).await,
            Ok(Err(why)) => {
                tracing::debug!(routine = routine.id, "cannot look for new mail: {why:#}");
                triggers::note(app, &routine.id, problem, now).await;
            }
            Err(_) => tracing::debug!(routine = routine.id, "the mailbox did not answer in time"),
        }
    }
}

async fn poll_one(app: &App, owner: &str, routine: &Routine, now: i64) -> anyhow::Result<()> {
    let Some(token) = crate::connections::token_of(app, owner, &routine.bot, crate::connections::GMAIL).await? else { anyhow::bail!("the person has no Gmail connection signed in") };
    let Some(since) = triggers::noted(app, &routine.id, "since:email").await else {
        // A routine that got here without being saved after the trigger came (a restored one): count from now.
        triggers::note(app, &routine.id, "since:email", now).await;
        return Ok(());
    };
    let api = app.connections.gmail().api;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, owner));
    // Gmail lists the newest first, a page at a time: every page is asked for, so the oldest new mail is read first
    // and none is passed over when more came than one poll reads.
    let mut ids: Vec<String> = vec![];
    let mut page: Option<String> = None;
    let mut all_listed = false;
    for _ in 0..PAGES_MAX {
        let token_part = page.as_deref().map(|p| format!("&pageToken={p}")).unwrap_or_default();
        let list_url = format!("{api}/messages?labelIds=INBOX&maxResults={PAGE}&q=after:{}{token_part}", since / 1000);
        let listed = gmail(client, &token, reqwest::Method::GET, &list_url, None).await?;
        ids.extend(listed.get("messages").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x["id"].as_str()).map(str::to_owned));
        page = listed.get("nextPageToken").and_then(Value::as_str).filter(|p| p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))).map(str::to_owned);
        if page.is_none() {
            all_listed = true;
            break;
        }
    }
    let filter = routine.settings.email.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
    // What is left for a later poll keeps the point mail counts from where it is.
    let mut later = !all_listed;
    let mut read_now = 0;
    for id in ids.iter().rev() {
        if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let key = format!("mail:{id}");
        if triggers::seen(app, &routine.id, &key).await {
            continue;
        }
        if read_now == BATCH {
            later = true;
            break;
        }
        read_now += 1;
        let message = gmail(client, &token, reqwest::Method::GET, &format!("{api}/messages/{id}?format=full"), None).await?;
        let mail = read(&message);
        // Older than the trigger: what was in the inbox before it was turned on stays unread by it.
        if mail.at < since {
            continue;
        }
        if !passes(filter, &mail) {
            // Seen and left: a later change of the filter does not bring old mail back.
            let _ = triggers::claim(app, &routine.id, &key).await;
            continue;
        }
        let given = triggers::cut(&format!("New email\nFrom: {}\nTo: {}\nSubject: {}\n\n{}", mail.from, mail.to, mail.subject, mail.text));
        if triggers::fire(app, owner, routine, &key, given).await == Fired::Later {
            later = true;
            break;
        }
    }
    if !later {
        triggers::note(app, &routine.id, "since:email", since.max(now - OVERLAP)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_header_gives_each_address_as_written_and_bare() {
        assert_eq!(addresses("Ada <ada@x.io>, bob@y.io"), ["Ada <ada@x.io>", "ada@x.io", "bob@y.io"]);
        assert_eq!(addresses("\"Lovelace, Ada\" <ada@x.io>"), ["\"Lovelace, Ada\" <ada@x.io>", "ada@x.io"], "a comma in a quoted name is not a separator");
        assert!(addresses("").is_empty());
    }

    #[test]
    fn the_plain_part_is_read_wherever_it_nests_and_the_snippet_stands_in() {
        let enc = |t: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(t);
        let nested = json!({ "id": "m1", "internalDate": "1700000000000", "snippet": "snip", "payload": {
            "headers": [{ "name": "subject", "value": "Hi" }], "mimeType": "multipart/alternative",
            "parts": [{ "mimeType": "text/html", "body": { "data": enc("<b>x</b>") } }, { "mimeType": "text/plain", "body": { "data": enc("Merhaba dünya") } }] } });
        let m = read(&nested);
        assert_eq!((m.text.as_str(), m.subject.as_str(), m.at), ("Merhaba dünya", "Hi", 1_700_000_000_000));
        let photo = json!({ "id": "m3", "payload": { "mimeType": "multipart/mixed", "parts": [
            { "mimeType": "text/plain", "filename": "", "body": { "data": enc("Above") } }, { "mimeType": "image/png", "filename": "a.png", "body": {} },
            { "mimeType": "text/plain", "body": { "data": enc("Under") } }, { "mimeType": "text/plain", "filename": "log.txt", "body": { "data": enc("error 1") } },
            { "mimeType": "message/rfc822", "filename": "", "parts": [{ "mimeType": "text/plain", "body": { "data": enc("Someone else's") } }] }] } });
        assert_eq!(read(&photo).text, "Above\n\nUnder");
        let html_only = json!({ "id": "m2", "snippet": "snip", "payload": { "mimeType": "text/html", "body": { "data": enc("<b>x</b>") } } });
        assert_eq!(read(&html_only).text, "snip");
    }
}
