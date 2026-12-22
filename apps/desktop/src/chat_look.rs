//! How the chat's messages look against the page. The person's words take the colour of the bot they write to. On
//! the light page a reply sits on a grey of its own rather than on a white card barely apart from the near-white page,
//! so where a reply starts and ends reads at a glance; the dark page keeps its raised layer, which already stands
//! apart. Only the chat draws with these; the settings keep the theme.

use rune::Color;
use session_view::palette::Pal;

use crate::{Host, shell};

/// The person's bubble takes the colour of the bot they write to, a little darker so white words read on it.
pub(crate) fn bubble_fill(s: &Host) -> Option<Color> {
    let bot = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id))?;
    Some(shell::bot_color(bot).mix(Color::BLACK, 0.18))
}

/// Whether someone else wrote the message, in a chat several people write in; the person's own keep the right side and
/// the bot's colour to themselves.
pub(crate) fn prompt_of_another(s: &Host, chat: &str, id: &str) -> bool {
    let Some(me) = s.me.as_ref() else { return false };
    s.store.messages(chat).iter().any(|m| m.id == id && matches!(&m.author, protocol::Author::Person { id, .. } if *id != me.id))
}

/// Code in a reply breaks its long lines: a command a bot gives is read and copied whole, and a line running past the
/// card's edge hides its end with nothing to show it goes on. Each block's button still unwraps it.
pub(crate) const WRAP_CODE: bool = true;

/// Code blocks the person wrapped or unwrapped by hand, by `"{row_key}:{block_index}"`.
pub(crate) type CodeWraps = std::collections::HashMap<String, bool>;

/// Notes a block wrapped or unwrapped by hand; none follows `WRAP_CODE` again.
pub(crate) fn set_wrap(wraps: &mut CodeWraps, key: String, wrapped: Option<bool>) {
    match wrapped {
        Some(w) => wraps.insert(key, w),
        None => wraps.remove(&key),
    };
}

/// The fill of a reply's card, and of a card that shows what bots wrote beside it.
pub(crate) fn reply_fill(p: &Pal) -> Color {
    if p.dark { p.layer1 } else { p.layer3 }
}
