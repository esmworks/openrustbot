//! The number an account goes by. In Brazil and Mexico one mobile line is written two ways: Brazil put a 9 before the
//! old eight-digit mobile numbers, and Mexico dropped the 1 it had after its country code. WhatsApp keeps an account
//! under the way it was registered, so a message to the other way reaches nobody. Before such a number is written to for
//! the first time WhatsApp is asked which of the two has an account; an answer that does not come leaves the number as
//! it was given.

use crate::App;
use std::time::Duration;

/// How long WhatsApp may take to say whether a number has an account.
const ASK: Duration = Duration::from_secs(10);

/// The other way the same line is written, for a number (digits with the country code) that has one.
pub fn other_form(number: &str) -> Option<String> {
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Only the lines that were mobile before the 9 came have both ways: they began with 6 to 9. The rest of the
    // eight-digit numbers are landlines, which are someone else's.
    let was_mobile = |rest: &str| rest.starts_with(['6', '7', '8', '9']);
    if let Some(rest) = number.strip_prefix("55") {
        let (area, line) = rest.split_at_checked(2)?;
        return match (line.len(), line.strip_prefix('9')) {
            (9, Some(old)) if was_mobile(old) => Some(format!("55{area}{old}")),
            (8, _) if was_mobile(line) => Some(format!("55{area}9{line}")),
            _ => None,
        };
    }
    let rest = number.strip_prefix("52")?;
    match (rest.len(), rest.strip_prefix('1')) {
        (11, Some(line)) => Some(format!("52{line}")),
        (10, _) => Some(format!("521{rest}")),
        _ => None,
    }
}

/// The chat as the link knows it: the other way its number is written when only that one is a chat of the link's.
pub async fn known(app: &App, link: &str, chat: String) -> anyhow::Result<String> {
    let Some(other) = other_form(&chat) else { return Ok(chat) };
    let found: Vec<String> =
        sqlx::query_scalar("SELECT chat FROM whatsapp_chats WHERE link = ? AND chat IN (?, ?)").bind(link).bind(&chat).bind(&other).fetch_all(&app.hub.read).await?;
    Ok(if found.contains(&other) && !found.contains(&chat) { other } else { chat })
}

/// The chat a message to `chat` goes to: of the two ways its number is written, the one WhatsApp has an account for. A
/// number with one way only is not asked for, one that wrote to the link is known to be right, and one WhatsApp knows
/// neither way goes as it was given: the send itself then says what is wrong.
pub async fn reached(app: &App, link: &str, chat: String) -> anyhow::Result<String> {
    let Some(other) = other_form(&chat) else { return Ok(chat) };
    let wrote: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM whatsapp_messages WHERE link = ? AND chat = ? AND from_me = 0)").bind(link).bind(&chat).fetch_one(&app.hub.read).await?;
    let Some(session) = app.whatsapp.session(link).filter(|_| !wrote) else { return Ok(chat) };
    for number in [&chat, &other] {
        match tokio::time::timeout(ASK, session.account_of(number)).await {
            // Never a number that is not the line's own, whatever the answer names.
            Ok(Ok(Some(account))) => return Ok(if account == chat || account == other { account } else { number.clone() }),
            Ok(Ok(None)) => {}
            Ok(Err(e)) => {
                tracing::debug!("cannot ask WhatsApp for a number's account: {e:#}");
                break;
            }
            Err(_) => break,
        }
    }
    Ok(chat)
}

/// The chat a rule the person sets for `chat` belongs to. One the link knows is taken as it is; a number written two
/// ways that is new to it is asked for, so the rule holds for the messages that come under the account's own number.
pub async fn ruled(app: &App, link: &str, chat: String) -> anyhow::Result<String> {
    if other_form(&chat).is_none() {
        return Ok(chat);
    }
    let chat = known(app, link, chat).await?;
    let there: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM whatsapp_chats WHERE link = ? AND chat = ?)").bind(link).bind(&chat).fetch_one(&app.hub.read).await?;
    if there {
        return Ok(chat);
    }
    reached(app, link, chat).await
}

#[cfg(test)]
mod tests {
    use super::other_form;

    #[test]
    fn a_line_written_two_ways_is_known_by_either() {
        for (one, two) in [("5511987654321", "551187654321"), ("5215512345678", "525512345678")] {
            assert_eq!(other_form(one).as_deref(), Some(two));
            assert_eq!(other_form(two).as_deref(), Some(one));
        }
    }

    #[test]
    fn a_number_with_one_way_only_stays_as_it_is() {
        // A Brazilian landline, and a mobile given out after the 9 came whose rest would be a landline's.
        assert_eq!(other_form("551133334444"), None);
        assert_eq!(other_form("5511933334444"), None);
        assert_eq!(other_form("905321234567"), None);
        assert_eq!(other_form("55"), None);
        assert_eq!(other_form("120363042@g.us"), None);
    }
}
