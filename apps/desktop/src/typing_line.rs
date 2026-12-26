//! "Ada is typing…" in a chat others write in too: under the messages of the chat on screen, and in place of the last
//! words in the lists; and telling those others when the person writes here.

use crate::text::t;
use crate::{Host, group};
use rune::{Beat, El, LoopSpec, Sequence, TextStyle, Tx, el, row, text};
use session_view::palette::Pal;

/// A dot's rise and fall, one after another along the three.
static HOP: [Beat; 4] = [
    Beat::new(0.0).opacity(0.45),
    Beat::new(0.25).opacity(1.0).translate(0.0, -3.0),
    Beat::new(0.5).opacity(0.45),
    Beat::new(1.2).opacity(0.45),
];
/// Enough for so small a move, and little work for a window left open beside a long message being written.
const FPS: f32 = 30.0;

/// Who writes in `chat` now, in words.
pub(crate) fn words(s: &Host, chat: &str) -> Option<String> {
    let names: Vec<&str> = s.store.typing(chat).map(|p| p.name.as_str()).collect();
    said(&names)
}

fn said(names: &[&str]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(t!("typing_one", name = one)),
        [one, other] => Some(t!("typing_two", name = one, other = other)),
        _ => Some(t!("typing_many").to_owned()),
    }
}

/// Under the messages of the chat on screen: the face of the one who writes, moving dots and their name.
pub(crate) fn line(s: &Host, p: &Pal) -> Option<El> {
    let chat = s.chat.as_deref()?;
    let words = words(s, chat)?;
    let mut dots = row().key("typing-dots").h(20.0).px(8.0).gap(3.0).radius(10.0).fill(p.layer2).center_y();
    for i in 0..3_u8 {
        let hop = Sequence::new(&HOP).repeating().delay(f64::from(i) * 0.16).fps(FPS);
        dots = dots.child(el().key(format!("typing-dot-{i}")).w(5.0).h(5.0).radius(2.5).fill(p.muted).looping(LoopSpec::sequence(hop)));
    }
    Some(
        row()
            .key("typing-line")
            .role("status")
            .label(words.clone())
            .mx(24.0)
            .mb(8.0)
            .gap(8.0)
            .center_y()
            .children(s.store.typing(chat).next().map(|who| group::person_face(p, &who.name, 20.0)))
            .child(dots)
            .child(text(words).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0)),
    )
}

/// Lets go of those who wrote no more, and looks again when the next would be.
pub(crate) fn poll(s: &mut Host, now: f64, tx: &mut Tx) -> bool {
    let changed = s.store.drop_old_typing();
    if let Some(left) = s.store.typing_ends_in() {
        tx.wake_at(now + left.as_secs_f64());
    }
    changed
}

impl Host {
    /// The person changed what is in the message box of the chat on screen: the others who read it are told, now and
    /// then. A secret a card asks for is no message, and its field says nothing.
    pub(crate) fn typing_here(&mut self) {
        let Some(chat) = self.chat.clone().filter(|c| self.connected && !self.edit.is_secure() && self.store.read_by_others(c)) else { return };
        let Some(on) = self.typing_told.changed(&chat, self.edit.text.trim().is_empty()) else { return };
        let api = self.api.clone();
        self.spawn(async move {
            // Lost, it is made up for by the next; a server from before this knows nothing of it. Neither is the
            // person's to hear of.
            let _ = api.set_typing(&chat, on).await;
            None
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_to_two_are_named_and_more_are_several() {
        crate::text::for_tests();
        assert_eq!(said(&[]), None);
        assert_eq!(said(&["Ada"]).as_deref(), Some("Ada yazıyor…"));
        assert_eq!(said(&["Ada", "Bo"]).as_deref(), Some("Ada ve Bo yazıyor…"));
        assert_eq!(said(&["Ada", "Bo", "Cem"]).as_deref(), Some("Birkaç kişi yazıyor…"));
    }
}
