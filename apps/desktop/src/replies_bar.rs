//! The short answers a bot offered under its reply (`quick_replies`), over the composer while that reply is the
//! chat's last message: a press sends those words as the person's next message. A message of anyone's after it, or a
//! turn that runs, takes them away.

use crate::{Host, t};
use protocol::{Author, Part};
use rune::{El, Tx, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The answers the open chat's last message offers.
fn offered(s: &Host) -> Option<(String, Vec<String>)> {
    let chat = s.chat.clone()?;
    if s.store.live(&chat).is_some() {
        return None;
    }
    let last = s.store.messages(&chat).last()?;
    if !matches!(last.author, Author::Bot { .. }) {
        return None;
    }
    let options = last.parts.iter().rev().find_map(|p| if let Part::Replies { options } = p { Some(options.clone()) } else { None })?;
    (!options.is_empty()).then_some((chat, options))
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    // A chat between two bots is read, not written in.
    if crate::chat_marks::pair_bar(s, p).is_some() {
        return None;
    }
    let (chat, options) = offered(s)?;
    let mut out = row().key("replies").mx(16.0).mb(8.0).gap(6.0).wrap().label(t!("replies_label").to_owned());
    for (i, option) in options.into_iter().enumerate() {
        let (chat, words) = (chat.clone(), option.clone());
        out = out.child(button(p, &format!("reply-{i}"), &option, Variant::Neutral, None, true).on_press_tx(move |s: &mut Host, tx: &mut Tx| {
            s.send_in(chat.clone(), words.clone());
            tx.instant();
            s.to_latest(&chat, tx);
        }));
    }
    Some(out)
}
