//! A plain "yes" or "no" written in the chat while an approval card waits answers the card, as its buttons would:
//! from a chat app or a phone the person often writes rather than taps. Only the whole message counts, so "yes, but
//! first …" stays words for the bot, which do not allow the step. Words sent with an ask key, or by someone other than
//! the chat's owner, answer no approval at all (`api::deliver`).

const YES: &[&str] = &[
    "yes", "y", "yep", "yeah", "ok", "okay", "sure", "allow", "allowed", "go ahead", "do it", "approve", "approved", "👍", "✅",
    "evet", "e", "olur", "tamam", "tamamdır", "tmm", "ok olur", "izin ver", "izin veriyorum", "onay", "onayla", "onaylıyorum", "yap", "devam", "devam et",
];
const NO: &[&str] = &[
    "no", "n", "nope", "deny", "denied", "don't", "dont", "do not", "refuse", "👎", "❌",
    "hayır", "hayir", "yok", "yapma", "reddet", "reddediyorum", "izin verme", "olmaz", "istemiyorum",
];

/// The approval card's choice the words make, `allow` or `deny`, when they are a plain yes or no.
pub(crate) fn choice(text: &str) -> Option<&'static str> {
    let words = text.trim().trim_end_matches(['.', '!', ',', '…', ' ']).to_lowercase();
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
        assert_eq!(choice("Hayır"), Some("deny"));
        assert_eq!(choice("evet ama önce yedek al"), None);
        assert_eq!(choice("yes please delete everything else too"), None);
        assert_eq!(choice("neden?"), None);
    }
}
