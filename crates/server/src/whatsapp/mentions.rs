//! Whom a message names with an @. WhatsApp's words hold only a number there (`@905321234567`), or the hidden id of a
//! person whose number the group does not show, and the phone draws a name over it; a bot reading `@111222333` could not
//! tell who is meant. So the name is written into the words as they are kept.

use crate::App;

/// Someone a message names.
#[derive(Debug, Clone)]
pub struct Mention {
    /// What stands after the @ in the words.
    pub written: String,
    /// Their number (digits), when known.
    pub number: Option<String>,
    /// It is the linked account itself.
    pub me: bool,
}

/// `text` with a name in place of each mention's digits, as a message's writer is named to a bot: "me" for the person,
/// `Ali (+905551112233)` for one whose name is known, their number for another; one of whom nothing is known stays.
/// A name is known only from the messages kept of the chats this link reads.
pub async fn named(app: &App, link: &str, text: &str, mentions: &[Mention]) -> anyhow::Result<String> {
    let mut known: Vec<(&str, String)> = vec![];
    for m in mentions {
        let who = match &m.number {
            _ if m.me => "me".to_owned(),
            Some(number) => match name_of(app, link, number).await? {
                Some(name) => format!("{name} (+{number})"),
                None => format!("+{number}"),
            },
            None => continue,
        };
        known.push((&m.written, who));
    }
    Ok(replaced(text, &known))
}

/// The newest name `number` wrote under.
async fn name_of(app: &App, link: &str, number: &str) -> anyhow::Result<Option<String>> {
    let name: Option<String> =
        sqlx::query_scalar("SELECT sender_name FROM whatsapp_messages WHERE link = ? AND sender = ? AND from_me = 0 AND sender_name IS NOT NULL ORDER BY at DESC LIMIT 1")
            .bind(link)
            .bind(number)
            .fetch_optional(&app.hub.read)
            .await?;
    // On one line, so a name cannot pass for a line of its own.
    Ok(name.map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty()))
}

fn replaced(text: &str, known: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('@') {
        out.push_str(before);
        out.push('@');
        // The whole run of digits, so a number that starts with another's is not taken for it.
        let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        let (written, left) = after.split_at(end);
        out.push_str(known.iter().find(|(w, _)| *w == written).map_or(written, |(_, who)| who));
        rest = left;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::replaced;

    #[test]
    fn only_a_mentions_own_digits_give_way_to_its_name() {
        let known = [("905551112233", "Ali (+905551112233)".to_owned()), ("111222333", "+905321234567".to_owned())];
        assert_eq!(replaced("@905551112233 ve @111222333, bakar mısınız?", &known), "@Ali (+905551112233) ve @+905321234567, bakar mısınız?");
        assert_eq!(replaced("@9055511122334 başka biri", &known), "@9055511122334 başka biri");
        assert_eq!(replaced("ada@example.com, 905551112233", &known), "ada@example.com, 905551112233");
        assert_eq!(replaced("sonda @111222333", &known), "sonda @+905321234567");
    }
}
