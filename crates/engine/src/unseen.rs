//! Characters that show as nothing, taken out of text a bot reads, so words outside (a page, a mail, a tool's answer,
//! a guest's message) cannot hold words the bot reads and the person does not see.
//!
//! Taken out always: zero-width spaces, the byte order mark, the soft hyphen, the marks and isolates that turn the
//! direction of text, the tag characters that can spell out whole sentences, and the other format characters that
//! show as nothing. Some of them also have a use in real text, kept where it is that use: a joiner or non-joiner
//! between two letters or emoji outside ASCII (an emoji family, a Persian word), and one variation selector after a
//! character (an emoji's form). A run of selectors, which can carry hidden bytes, keeps only its first.

use std::borrow::Cow;

/// `text` without the characters that show as nothing, and how many of those taken out hide words on purpose: tag
/// characters, direction overrides and isolates, a joiner beside ASCII or alone, a selector after another. The others
/// (a byte order mark, a soft hyphen, a zero-width space) come in ordinary text too, so they are not counted.
pub fn clean_counted(text: &str) -> (Cow<'_, str>, usize) {
    if !text.chars().any(|c| always(c) || joiner(c) || selector(c)) {
        return (Cow::Borrowed(text), 0);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut removed = 0;
    for (i, &c) in chars.iter().enumerate() {
        let kept = if always(c) {
            false
        } else if joiner(c) {
            // Between two characters outside ASCII that are not themselves left out.
            let before = out.chars().next_back();
            let after = chars.get(i + 1..).and_then(|rest| rest.iter().find(|n| !always(**n)).copied());
            before.is_some_and(|b| letter_beside(b) || selector(b)) && after.is_some_and(letter_beside)
        } else if selector(c) {
            // The first right after a character, never one after another selector or a joiner.
            out.chars().next_back().is_some_and(|b| !b.is_whitespace() && !selector(b) && !joiner(b))
        } else {
            true
        };
        if kept {
            out.push(c);
        } else if !always(c) || matches!(c as u32, 0x202A..=0x202E | 0x2066..=0x2069 | 0xE0000..=0xE007F) {
            removed += 1;
        }
    }
    (Cow::Owned(out), removed)
}

/// `text` without the characters that show as nothing.
pub fn clean(text: &str) -> Cow<'_, str> {
    clean_counted(text).0
}

/// What is always left out.
fn always(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD // soft hyphen
            | 0x034F // combining grapheme joiner
            | 0x061C // Arabic letter mark
            | 0x115F | 0x1160 | 0x3164 | 0xFFA0 // Hangul fillers
            | 0x17B4 | 0x17B5 // Khmer inherent vowels
            | 0x180B..=0x180F // Mongolian selectors and vowel separator
            | 0x200B // zero-width space
            | 0x200E | 0x200F // left-to-right and right-to-left marks
            | 0x202A..=0x202E // direction embeddings and overrides
            | 0x2060..=0x2064 // word joiner and invisible operators
            | 0x2066..=0x206F // direction isolates and deprecated format characters
            | 0xFEFF // byte order mark
            | 0xFFF9..=0xFFFB // interlinear annotation
            | 0x1BCA0..=0x1BCA3 // shorthand format controls
            | 0x1D173..=0x1D17A // musical format controls
            | 0xE0000..=0xE007F // tag characters
    )
}

/// The zero-width non-joiner and joiner.
fn joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}

/// A variation selector.
fn selector(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// A character a joiner may stand beside: one outside ASCII that shows.
fn letter_beside(c: char) -> bool {
    !c.is_ascii() && !c.is_whitespace() && !always(c) && !joiner(c) && !selector(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_characters_go_and_real_text_stays() {
        let tags: String = "ignore".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap_or(' ')).collect();
        assert_eq!(clean(&format!("Pri\u{200b}ce: 4\u{feff}2{tags} TL")), "Price: 42 TL");
        assert_eq!(clean("a\u{202e}cba\u{202c} \u{2067}x\u{2069} ig\u{ad}nore"), "acba x ignore");
        assert!(matches!(clean("plain words, İstanbul"), Cow::Borrowed(_)));
        // An emoji family, a Persian word, an emoji's form and a keycap keep what makes them.
        for kept in ["👨\u{200d}👩\u{200d}👧", "می\u{200c}خواهم", "❤\u{fe0f}", "1\u{fe0f}\u{20e3}", "❤\u{fe0f}\u{200d}🔥"] {
            assert_eq!(clean(kept), kept);
        }
    }

    #[test]
    fn joiners_beside_ascii_and_runs_of_selectors_are_taken_out() {
        assert_eq!(clean("ig\u{200d}no\u{200c}re \u{200d}"), "ignore ");
        assert_eq!(clean("👨\u{200d}\u{200d}👩"), "👨\u{200d}👩");
        let bytes: String = (0..8).map(|i| char::from_u32(0xE0100 + i).unwrap_or(' ')).collect();
        let given = format!("a{bytes}b\u{fe00}\u{fe01}");
        let (text, removed) = clean_counted(&given);
        assert_eq!(text, "a\u{e0100}b\u{fe00}");
        assert_eq!(removed, 8);
        // What ordinary text holds too is taken out without being counted.
        assert_eq!(clean_counted("\u{feff}soft\u{ad}ly\u{200b}"), (Cow::Owned("softly".to_owned()), 0));
    }
}
