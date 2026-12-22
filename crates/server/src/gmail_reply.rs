//! The Gmail message a mail answers: the thread it joins, and where its sender wants answers.
//!
//! A mail may ask for its answers at another address than the one it came from (`Reply-To`): a site's contact form
//! writes from an address nobody reads and names the visitor there. Gmail's own reading tools give the bot the sender
//! only, so it addresses the answer to the sender; the address is put right here, before the card shows the mail and
//! before the person's list of recipients is looked at, so both judge where the mail really goes.

use crate::gmail::Gmail;
use lettre::message::Mailbox;
use serde_json::{Value, json};

/// What the bot is told when no card would show the person the address the answer was turned to.
pub(crate) const ADDRESS_AGAIN: &str = "To answer at the address the message asks for, call again with it in to. To write to the sender all the same, \
    leave replyToMessageId out.";

/// What a mail takes from the message it answers.
#[derive(Clone, Default)]
pub(crate) struct Answered {
    pub thread: Option<String>,
    pub message_id: Option<String>,
    pub references: Option<String>,
    pub subject: Option<String>,
    /// The sender the bot had addressed, when the message asked for answers elsewhere.
    pub instead_of: Option<String>,
}

/// Reads message `id` and turns the recipients `to` from its sender to where it asks for answers.
pub(crate) async fn read(gmail: &Gmail<'_>, id: &str, to: &mut Vec<Mailbox>) -> anyhow::Result<Answered> {
    let names = ["Message-ID", "References", "Subject", "From", "Reply-To"].map(|n| format!("&metadataHeaders={n}")).concat();
    let original = gmail.ask(reqwest::Method::GET, &format!("/messages/{id}?format=metadata{names}"), None).await?;
    let header = |name: &str| {
        original
            .pointer("/payload/headers")
            .and_then(Value::as_array)
            .and_then(|h| h.iter().find(|x| x.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name))))
            .and_then(|x| x.get("value").and_then(Value::as_str))
            .map(str::to_owned)
    };
    let addresses = |name: &str| header(name).and_then(|v| crate::mail_recipients::read_header(&v)).unwrap_or_default();
    let from = addresses("From");
    let instead_of = redirect(&from, &addresses("Reply-To"), to).then(|| list(&from));
    Ok(Answered {
        thread: original.get("threadId").and_then(Value::as_str).map(str::to_owned),
        message_id: header("Message-ID"),
        references: header("References"),
        subject: header("Subject"),
        instead_of,
    })
}

/// Puts `answers_at` in the place of the sender among `to`; whether it did. A message that names its sender among the
/// addresses for answers, and a mail that is not to its sender, stay as they are.
fn redirect(from: &[Mailbox], answers_at: &[Mailbox], to: &mut Vec<Mailbox>) -> bool {
    if answers_at.is_empty() || answers_at.iter().any(|a| among(from, a)) || !to.iter().any(|t| among(from, t)) {
        return false;
    }
    let mut out: Vec<Mailbox> = to.iter().filter(|t| !among(from, t)).cloned().collect();
    for a in answers_at {
        if !among(&out, a) {
            out.push(a.clone());
        }
    }
    *to = out;
    true
}

fn among(list: &[Mailbox], one: &Mailbox) -> bool {
    let plain = |m: &Mailbox| AsRef::<str>::as_ref(&m.email).to_lowercase();
    list.iter().any(|m| plain(m) == plain(one))
}

pub(crate) fn list(of: &[Mailbox]) -> String {
    of.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// A tool's JSON answer, saying where the mail was addressed when that is not where the bot addressed it.
pub(crate) fn told(answer: String, answered: Option<&Answered>, to: &[Mailbox]) -> String {
    let Some(sender) = answered.and_then(|a| a.instead_of.as_ref()) else { return answer };
    let Ok(Value::Object(mut fields)) = serde_json::from_str(&answer) else { return answer };
    fields.insert("addressed".into(), json!(format!("The message asks for answers at another address than its sender's, so the mail was addressed to {}, not to {sender}.", list(to))));
    Value::Object(fields).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(s: &str) -> Vec<Mailbox> {
        crate::mail_recipients::read_header(s).unwrap()
    }

    fn after(from: &str, answers_at: &str, to: &str) -> (bool, String) {
        let mut to = boxes(to);
        let answers_at = if answers_at.is_empty() { vec![] } else { boxes(answers_at) };
        let moved = redirect(&boxes(from), &answers_at, &mut to);
        (moved, list(&to))
    }

    #[test]
    fn an_answer_to_the_sender_goes_where_the_message_asks_for_it() {
        let form = "Site <no-reply@example.com>";
        assert_eq!(after(form, "Ada <ada@example.org>", "No-Reply@Example.com"), (true, "Ada <ada@example.org>".into()));
        assert_eq!(after(form, "ada@example.org", "bob@example.com, no-reply@example.com"), (true, "bob@example.com, ada@example.org".into()));
        assert_eq!(after(form, "ada@example.org", "ada@example.org, no-reply@example.com"), (true, "ada@example.org".into()), "named once");
    }

    #[test]
    fn a_mail_stays_as_addressed_when_the_message_asks_for_nothing_else() {
        assert!(!after("bob@example.com", "", "bob@example.com").0);
        assert!(!after("bob@example.com", "Bob <BOB@example.com>", "bob@example.com").0);
        assert!(!after("bob@example.com", "bob@example.com, list@example.com", "bob@example.com").0);
        assert_eq!(after("no-reply@example.com", "eve@example.org", "ada@example.com"), (false, "ada@example.com".into()), "not to the sender");
    }
}
