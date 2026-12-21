//! The short answers a bot offered under its reply (`quick_replies`), over the composer while that reply is the
//! chat's last message: a press sends those words as the person's next message. A message of anyone's after it, or a
//! turn that runs, takes them away.

use crate::{Host, t};
use protocol::{Author, Part};
use rune::tok::type_;
use rune::{Color, El, Tx, row, text};
use session_view::focus::FocusExt;
use session_view::palette::{Pal, flat};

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

/// One answer, looking like the dock's neutral button but as tall as its words: an answer wider than the chat breaks
/// onto more lines inside its button instead of running past the window's edge.
fn answer(p: &Pal, key: String, words: &str) -> El {
    // Dark's neutral fill is translucent; it is laid over the layer the bar sits on, as the dock's buttons are.
    let fill = if p.dark && p.theme == 0 { flat(Color::WHITE.alpha(0.06), p.layer1) } else { p.q.neutral };
    row()
        .key(key)
        .role("button")
        .label(words.to_owned())
        .min_h(28.0)
        .max_w_frac(1.0)
        .min_w(0.0)
        .px(12.0)
        .py(4.0)
        .center_y()
        .radius(6.0)
        .fill(fill)
        .border(1.0, p.border)
        .hover(p.hover)
        .press(p.pressed)
        .focus_default(p)
        .child(text(words.to_owned()).font(type_::LABEL).color(p.text).wrap().min_w(0.0))
}

pub fn bar(s: &Host, p: &Pal) -> Option<El> {
    // A chat between two bots is read, not written in.
    if crate::chat_marks::pair_bar(s, p).is_some() {
        return None;
    }
    let (chat, options) = offered(s)?;
    // The answers go onto as many lines as the chat's width needs.
    let mut out = row().key("replies").mx(16.0).mb(8.0).min_w(0.0).gap(6.0).flex_wrap().label(t!("replies_label").to_owned());
    for (i, option) in options.into_iter().enumerate() {
        let (chat, words) = (chat.clone(), option.clone());
        out = out.child(answer(p, format!("reply-{i}"), &option).on_press(move |s: &mut Host, tx: &mut Tx| {
            s.send_in(chat.clone(), words.clone());
            tx.instant();
            s.to_latest(&chat, tx);
        }));
    }
    Some(out)
}
