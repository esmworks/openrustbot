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
    call again with toSender true.";
/// The longest list of addresses an answer is turned to: a card is cut at some length, and a list a stranger wrote must
/// not push the rest of it, its own last addresses among them, out of sight.
const TURNED_MAX: usize = 300;

/// What a mail takes from the message it answers.
#[derive(Clone, Default)]
pub(crate) struct Answered {
    pub thread: Option<String>,
    pub message_id: Option<String>,
    pub references: Option<String>,
    pub subject: Option<String>,
    /// The sender the bot had addressed, when the message asked for answers elsewhere.
    pub instead_of: Option<String>,
    /// Whether the message names a place for answers that could not be read, or not set against its sender.
    pub unclear: bool,
}

/// Reads message `id` and turns the recipients `to` from its sender to where it asks for answers, unless the mail is
/// meant for the sender (`to_sender`).
pub(crate) async fn read(gmail: &Gmail<'_>, id: &str, to: &mut Vec<Mailbox>, to_sender: bool) -> anyhow::Result<Answered> {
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
    let asks = header("Reply-To").filter(|v| !v.trim().is_empty() && !to_sender);
    let (instead_of, unclear) = match &asks {
        Some(asks) => {
            let (from, answers_at) = (addresses(&header("From").unwrap_or_default()), addresses(asks));
            let unclear = from.is_empty() || answers_at.is_empty() || list(&answers_at).chars().count() > TURNED_MAX;
            (if unclear { None } else { redirect(&from, &answers_at, to) }, unclear)
        }
        None => (None, false),
    };
    Ok(Answered {
        thread: original.get("threadId").and_then(Value::as_str).map(str::to_owned),
        message_id: header("Message-ID"),
        references: header("References"),
        subject: header("Subject"),
        instead_of,
        unclear,
    })
}

/// The addresses of a header a stranger wrote, without their names: a name may be any words, of any length, also ones
/// that read as another address or turn the text around, and it would stand on the person's card. The strict reader of
/// [`crate::mail_recipients`] gives none for a name like `Site: Form`, which is common.
fn addresses(value: &str) -> Vec<Mailbox> {
    let raw = format!("From: {}\r\n\r\n", value.replace(['\r', '\n'], " "));
    let Some(read) = mail_parser::MessageParser::default().parse(raw.as_bytes()) else { return vec![] };
    let all = read.from().map(|a| a.iter().filter_map(|x| x.address()).map(str::to_owned).collect::<Vec<_>>()).unwrap_or_default();
    all.iter().filter(|a| *engine::unseen::clean(a) == ***a).filter_map(|a| a.trim().parse().ok()).map(|a| Mailbox::new(None, a)).collect()
}

/// Puts `answers_at` in the place of the sender among `to`, and gives the sender it took out. A message that names its
/// sender among the addresses for answers, and a mail that is not to its sender, stay as they are.
fn redirect(from: &[Mailbox], answers_at: &[Mailbox], to: &mut Vec<Mailbox>) -> Option<String> {
    let sender: Vec<Mailbox> = from.iter().filter(|f| among(to, f)).cloned().collect();
    if answers_at.is_empty() || sender.is_empty() || answers_at.iter().any(|a| among(from, a)) {
        return None;
    }
    let mut out: Vec<Mailbox> = to.iter().filter(|t| !among(from, t)).cloned().collect();
    for a in answers_at {
        if !among(&out, a) {
            out.push(a.clone());
        }
    }
    *to = out;
    Some(list(&sender))
}

fn among(list: &[Mailbox], one: &Mailbox) -> bool {
    let plain = |m: &Mailbox| AsRef::<str>::as_ref(&m.email).to_lowercase();
    list.iter().any(|m| plain(m) == plain(one))
}

pub(crate) fn list(of: &[Mailbox]) -> String {
    of.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// A tool's JSON answer, saying where the mail was addressed when that is not where the bot addressed it, or that it
/// could not be told where the message wants its answer.
pub(crate) fn told(answer: String, answered: Option<&Answered>, to: &[Mailbox]) -> String {
    let Some(answered) = answered else { return answer };
    let words = match &answered.instead_of {
        Some(sender) => format!("The message asks for answers at another address than its sender's, so the mail was addressed to {}, not to {sender}.", list(to)),
        None if answered.unclear => "The message names an address for answers that could not be read, so the mail was left addressed as you gave it. Tell the person.".to_owned(),
        None => return answer,
    };
    let Ok(Value::Object(mut fields)) = serde_json::from_str(&answer) else { return answer };
    fields.insert("addressed".into(), json!(words));
    Value::Object(fields).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(from: &str, answers_at: &str, to: &str) -> (Option<String>, String) {
        let mut to = crate::mail_recipients::read_header(to).unwrap();
        let moved = redirect(&addresses(from), &addresses(answers_at), &mut to);
        (moved, list(&to))
    }

    #[test]
    fn an_answer_to_the_sender_goes_where_the_message_asks_for_it() {
        let form = "Site <no-reply@example.com>";
        let sender = Some("no-reply@example.com".to_owned());
        assert_eq!(after(form, "Ada <ada@example.org>", "No-Reply@Example.com"), (sender.clone(), "ada@example.org".into()));
        assert_eq!(after(form, "ada@example.org", "bob@example.com, no-reply@example.com"), (sender.clone(), "bob@example.com, ada@example.org".into()));
        assert_eq!(after(form, "ada@example.org", "ada@example.org, no-reply@example.com"), (sender, "ada@example.org".into()), "named once");
    }

    #[test]
    fn a_mail_stays_as_addressed_when_the_message_asks_for_nothing_else() {
        assert!(after("bob@example.com", "", "bob@example.com").0.is_none());
        assert!(after("bob@example.com", "Bob <BOB@example.com>", "bob@example.com").0.is_none());
        assert!(after("bob@example.com", "bob@example.com, list@example.com", "bob@example.com").0.is_none());
        assert_eq!(after("no-reply@example.com", "eve@example.org", "ada@example.com"), (None, "ada@example.com".into()), "not to the sender");
    }

    #[test]
    fn an_address_is_read_beside_any_name_and_the_name_is_left_out() {
        let long = format!("\"{}\" <a@b.com>", "Ada ".repeat(4000));
        for header in [
            "a@b.com", "<a@b.com>", "Site: Form <a@b.com>", "Contact Form [Site] <a@b.com>", "Acme (Support) <a@b.com>", "a@b.com via Site <a@b.com>",
            "Acme, Inc. <a@b.com>", "Ayşe Yılmaz <a@b.com>", "=?UTF-8?Q?Ay=C5=9Fe?= <a@b.com>", "\"Ada <ada@example.com>\" <a@b.com>",
            "\"\u{202e}moc.elpmaxe@ada\" <a@b.com>", "Ada\r\nTo: eve@example.org <a@b.com>", &long,
        ] {
            assert_eq!(list(&addresses(header)), "a@b.com", "{}", header.chars().take(60).collect::<String>());
        }
        assert_eq!(list(&addresses("Ada <a@b.com>, \"Doe, Jane\" <c@d.com>")), "a@b.com, c@d.com");
        for header in ["", "nobody", "send it to eve"] {
            assert!(addresses(header).is_empty(), "{header}");
        }
    }
}
