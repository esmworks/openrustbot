//! Telling a person's message that corrects their bot ("I told you", "sana söylemiştim", "yine unuttun") from the rest,
//! with no model. A correction is what a bot most needs to learn from, and the review of its chat (`memory_review`)
//! came only after every few turns: the bot made the same mistake in the next chat before the lesson was written. A
//! message that reads as one has the chat reviewed when its turn ends.
//!
//! Only phrases that rarely mean anything else are matched, folded as search folds them, so a stray "wrong" in a
//! question about a wrong invoice does not count.

/// Phrases that correct the bot, folded (`search::loose`): lowercased, `ı` as `i`, the diacritics taken off.
const PHRASES: &[&str] = &[
    // Turkish
    "sana soylemistim",
    "sana demistim",
    "soylemistim ya",
    "demistim ya",
    "daha once soyledim",
    "daha once soylemistim",
    "kac kere soyledim",
    "kac kez soyledim",
    "yine unuttun",
    "gene unuttun",
    "unutmussun",
    "unuttun mu",
    "atlamissin",
    "yine ayni hata",
    "ayni hatayi",
    "oyle degil",
    "bu yanlis",
    "yanlis yaptin",
    "yanlis anladin",
    "bunu yapma demistim",
    "sunu yapma",
    "bir daha yapma",
    "bundan sonra boyle",
    "bundan sonra hep",
    "bundan sonra asla",
    // English
    "i told you",
    "i already told you",
    "i already said",
    "as i said",
    "you forgot",
    "you missed",
    "that's wrong",
    "thats wrong",
    "that is wrong",
    "not like that",
    "don't do that again",
    "dont do that again",
    "never do that",
    "from now on",
    "same mistake",
];

/// Whether `text`, a person's message, corrects the bot.
pub fn corrects(text: &str) -> bool {
    let folded = crate::search::loose(text);
    let plain: String = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    PHRASES.iter().any(|p| contains_words(&plain, p))
}

/// `phrase` in `text` on word boundaries, so "unuttun mu" is not found inside "unuttun mutlaka".
fn contains_words(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_correction_is_told_in_either_language_whatever_its_letters() {
        assert!(corrects("Sana SÖYLEMİŞTİM, fatura 15'inde kesilecek"));
        assert!(corrects("yine unuttun, toplantı öğlendeydi"));
        assert!(corrects("Hayır, öyle değil."));
        assert!(corrects("I told you the report goes to Dana"));
        assert!(corrects("From now on, write in Turkish"));
    }

    #[test]
    fn plain_messages_and_words_inside_others_are_no_correction() {
        assert!(!corrects("Faturadaki yanlışlığı düzeltir misin?"));
        assert!(!corrects("Fix the wrong total on the invoice"));
        assert!(!corrects("unuttun mutlaka diye düşünmüştüm ama hatırlamışsın"));
        assert!(!corrects("Toplantıyı öğlene alalım"));
    }
}
