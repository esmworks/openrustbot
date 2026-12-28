//! All the words of a mail. A mail with a picture between its words comes in parts: the words before it, the picture,
//! the words after it. Read by its first part alone, a mail that goes on under a photo loses its end, and the bot
//! answers half of what was asked.

use mail_parser::{Message, PartType};

/// The mail's words, those between and after its pictures included, a blank line between two parts.
pub(crate) fn whole(mail: &Message) -> String {
    let later = (1..mail.text_body_count()).filter_map(|n| later_part(mail, n));
    std::iter::once(crate::bot_mail::words(mail)).chain(later).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The words of the part at `n`; none for a picture or a sound.
fn later_part(mail: &Message, n: usize) -> Option<String> {
    let n = u32::try_from(n).ok()?;
    let words = match &mail.text_part(n)?.body {
        PartType::Html(html) => crate::fetch::page_text(html),
        PartType::Text(text) => text.to_string(),
        _ => return None,
    };
    Some(words.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_parser::MessageParser;

    fn mixed(parts: &[&str]) -> String {
        let parts: String = parts.iter().map(|p| format!("--b\r\n{p}\r\n")).collect();
        let raw = format!("From: a@example.com\r\nSubject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n{parts}--b--\r\n");
        whole(&MessageParser::default().parse(raw.as_bytes()).unwrap())
    }

    const PHOTO: &str = "Content-Type: image/jpeg; name=\"a.jpg\"\r\nContent-Disposition: inline; filename=\"a.jpg\"\r\nContent-Transfer-Encoding: base64\r\n\r\n/9j/4AAQ";

    #[test]
    fn the_words_after_a_photo_are_read_too() {
        let plain = |t: &str| format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{t}");
        assert_eq!(mixed(&[&plain("Before."), PHOTO, &plain("Between."), PHOTO, &plain("After.")]), "Before.\n\nBetween.\n\nAfter.");
        assert_eq!(mixed(&[PHOTO, &plain("Only under it.")]), "Only under it.");
        assert_eq!(mixed(&[&plain("Before."), PHOTO, "Content-Type: text/html\r\n\r\n<p>In <b>HTML</b>.</p>"]), "Before.\n\nIn HTML.");
    }

    #[test]
    fn a_part_in_two_forms_is_read_once_and_an_attached_file_not_at_all() {
        let both = "Content-Type: multipart/alternative; boundary=\"c\"\r\n\r\n--c\r\nContent-Type: text/plain\r\n\r\nHello.\r\n--c\r\nContent-Type: text/html\r\n\r\n<p>Hello.</p>\r\n--c--";
        let file = "Content-Type: text/plain; name=\"log.txt\"\r\nContent-Disposition: attachment; filename=\"log.txt\"\r\n\r\nerror 1";
        assert_eq!(mixed(&[both]), "Hello.");
        assert_eq!(mixed(&[both, PHOTO, both, file]), "Hello.\n\nHello.", "each part once, the file left to the attachments");
    }
}
