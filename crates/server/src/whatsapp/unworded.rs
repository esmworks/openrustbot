//! What a message without words says, in words a bot can read: a place, a poll, a person's card. Such a message used to
//! be let go, so a bot asked what was sent saw nothing where the person sees something.

use whatsapp_rust::waproto::whatsapp as wa;

/// The most options of a poll, or people of a card, told.
const LISTED: usize = 20;
/// The longest any one part of it is told: the sender writes them.
const PART_MAX: usize = 300;

/// The words for `message`, already out of its wrappers; none for one of another kind.
pub(super) fn words(message: &wa::Message) -> Option<String> {
    if let Some(l) = message.location_message.as_option() {
        let at = place(l.degrees_latitude, l.degrees_longitude);
        return Some(bracketed("Location", [l.name.as_deref(), l.address.as_deref(), l.comment.as_deref(), at.as_deref()]));
    }
    if let Some(l) = message.live_location_message.as_option() {
        let at = place(l.degrees_latitude, l.degrees_longitude);
        return Some(bracketed("Live location, as it was when it began", [l.caption.as_deref(), at.as_deref()]));
    }
    let polls = [
        &message.poll_creation_message,
        &message.poll_creation_message_v2,
        &message.poll_creation_message_v3,
        &message.poll_creation_message_v5,
        &message.poll_creation_message_v6,
    ];
    if let Some(p) = polls.into_iter().find_map(|p| p.as_option()) {
        let options: Vec<String> = p.options.iter().filter_map(|o| part(o.option_name.as_deref())).take(LISTED).map(|o| format!("\n- {o}")).collect();
        return Some(format!("{}{}", bracketed("Poll", [p.name.as_deref()]), options.concat()));
    }
    let people: Vec<&wa::message::ContactMessage> = match message.contacts_array_message.as_option() {
        Some(many) => many.contacts.iter().take(LISTED).collect(),
        None => message.contact_message.as_option().into_iter().collect(),
    };
    if people.is_empty() {
        return message.sticker_message.as_option().map(|s| bracketed("Sticker", [s.emojis.as_deref(), s.accessibility_label.as_deref()]));
    }
    Some(people.iter().map(|c| bracketed("Contact", [c.display_name.as_deref(), numbers(c.vcard.as_deref().unwrap_or_default()).as_deref()])).collect::<Vec<_>>().join("\n"))
}

fn place(latitude: Option<f64>, longitude: Option<f64>) -> Option<String> {
    let (latitude, longitude) = latitude.zip(longitude)?;
    Some(format!("{latitude:.6},{longitude:.6} (https://maps.google.com/?q={latitude:.6},{longitude:.6})"))
}

/// The phone numbers of a contact's card.
fn numbers(vcard: &str) -> Option<String> {
    let found: Vec<&str> = vcard.lines().filter(|l| l.split([':', ';']).next().is_some_and(|k| k.rsplit('.').next().is_some_and(|k| k.eq_ignore_ascii_case("TEL")))).filter_map(|l| l.rsplit(':').next()).map(str::trim).filter(|n| !n.is_empty()).take(5).collect();
    (!found.is_empty()).then(|| found.join(", "))
}

/// One line of what the sender wrote, cut at [`PART_MAX`]; none when it is empty.
fn part(text: Option<&str>) -> Option<String> {
    let line = text?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| line.chars().take(PART_MAX).collect())
}

fn bracketed<const N: usize>(kind: &str, parts: [Option<&str>; N]) -> String {
    let told: Vec<String> = parts.into_iter().filter_map(part).collect();
    if told.is_empty() { format!("[{kind}]") } else { format!("[{kind}: {}]", told.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatsapp_rust::waproto::protobuf::MessageField;

    /// The messages of the protocol can only be made empty and filled in.
    fn made<T: Default>(fill: impl FnOnce(&mut T)) -> T {
        let mut out = T::default();
        fill(&mut out);
        out
    }

    fn said(fill: impl FnOnce(&mut wa::Message)) -> Option<String> {
        words(&made(fill))
    }

    #[test]
    fn a_place_a_poll_a_contact_and_a_sticker_are_told_in_words() {
        let place = said(|m| {
            m.location_message = MessageField::some(made(|l: &mut wa::message::LocationMessage| {
                (l.degrees_latitude, l.degrees_longitude) = (Some(41.0082), Some(28.9784));
                (l.name, l.address) = (Some("Depo".into()), Some("Sultanahmet,\nİstanbul".into()));
            }));
        });
        assert_eq!(place.unwrap(), "[Location: Depo, Sultanahmet, İstanbul, 41.008200,28.978400 (https://maps.google.com/?q=41.008200,28.978400)]");

        let option = |name: &str| made(|o: &mut wa::message::poll_creation_message::Option| o.option_name = Some(name.into()));
        let poll = said(|m| {
            m.poll_creation_message_v3 = MessageField::some(made(|p: &mut wa::message::PollCreationMessage| {
                p.name = Some("Toplantı ne zaman?".into());
                p.options = vec![option("Salı"), option("Perşembe")];
            }));
        });
        assert_eq!(poll.unwrap(), "[Poll: Toplantı ne zaman?]\n- Salı\n- Perşembe");

        let contact = said(|m| {
            m.contact_message = MessageField::some(made(|c: &mut wa::message::ContactMessage| {
                c.display_name = Some("Ali Usta".into());
                c.vcard = Some("BEGIN:VCARD\nFN:Ali Usta\nitem1.TEL;waid=905321234567:+90 532 123 45 67\nEND:VCARD".into());
            }));
        });
        assert_eq!(contact.unwrap(), "[Contact: Ali Usta, +90 532 123 45 67]");

        let sticker = said(|m| m.sticker_message = MessageField::some(made(|s: &mut wa::message::StickerMessage| s.emojis = Some("👍".into()))));
        assert_eq!(sticker.unwrap(), "[Sticker: 👍]");
        assert_eq!(said(|m| m.conversation = Some("merhaba".into())), None);
    }
}
