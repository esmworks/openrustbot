//! A plain "yes" or "no" written in the chat while an approval card waits answers the card, as its buttons would:
//! from a chat app or a phone the person often writes rather than taps. Words are weaker proof than a press, so they
//! answer only where nothing else is in doubt:
//! - the whole message is an explicit yes or no ("evet", "izin ver", "no"), not an "ok" that may answer the bot's
//!   words, and not "yes, but first …", which stays words for the bot and allows nothing;
//! - the card is the one approval waiting in the chat the words were written in;
//! - it is a plain step of the owner's own bot, one whose card offers "Always allow": a step that needs a second
//!   person, comes from someone else's words, goes to an address that imitates a site, or is a compound command
//!   needs the button;
//! - the chat is not a guest's (`chatapp_guests`), whose words arrive in the owner's name.
//!
//! Words sent with an ask key, or by someone other than the chat's owner, answer no approval at all (`api::deliver`).

use crate::App;

const YES: &[&str] = &["yes", "allow", "approve", "approved", "go ahead", "👍", "✅", "evet", "izin ver", "izin veriyorum", "onay", "onayla", "onaylıyorum"];
const NO: &[&str] = &["no", "deny", "denied", "don't", "dont", "refuse", "👎", "❌", "hayır", "hayir", "yapma", "reddet", "reddediyorum", "izin verme"];

/// The choice `text`, written in `chat`, makes on the approval `card`, when words may answer it at all.
pub(crate) async fn approval_choice(app: &App, card: &protocol::Card, chat: &str, text: &str) -> Option<&'static str> {
    let choice = choice(text)?;
    let protocol::CardSpec::Question { questions } = &card.spec else { return None };
    let plain = questions.iter().any(|q| q.options.iter().any(|o| o.id == "always"));
    if !crate::cards::is_approval(card) || card.chat != chat || !plain {
        return None;
    }
    let waiting = app.hub.waiting_cards(chat).await.ok()?;
    if waiting.iter().filter(|c| crate::cards::is_approval(c)).count() != 1 {
        return None;
    }
    let guest: Option<i64> = sqlx::query_scalar("SELECT 1 FROM guest_chats WHERE chat = ?").bind(chat).fetch_optional(&app.hub.read).await.ok()?;
    guest.is_none().then_some(choice)
}

/// The approval card's choice the words make, `allow` or `deny`, when they are a plain yes or no.
fn choice(text: &str) -> Option<&'static str> {
    // Lowercasing the Turkish capital "İ" gives "i" and a combining dot, which no listed word has.
    let words = text.trim().trim_end_matches(['.', '!', ',', '…', ' ']).to_lowercase().replace('\u{307}', "");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if YES.contains(&words.as_str()) {
        Some("allow")
    } else if NO.contains(&words.as_str()) {
        Some("deny")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_plain_yes_or_no_answers() {
        assert_eq!(choice("Evet."), Some("allow"));
        assert_eq!(choice("  izin   ver! "), Some("allow"));
        assert_eq!(choice("👍"), Some("allow"));
        assert_eq!(choice("Onaylıyorum"), Some("allow"));
        assert_eq!(choice("Hayır"), Some("deny"));
        assert_eq!(choice("İzin ver"), Some("allow"));
        assert_eq!(choice("İZİN VERME"), Some("deny"));
        assert_eq!(choice("evet ama önce yedek al"), None);
        assert_eq!(choice("yes please delete everything else too"), None);
        assert_eq!(choice("neden?"), None);
        assert_eq!(choice("tamam"), None, "may answer the bot's words");
        assert_eq!(choice("ok"), None);
    }
}
