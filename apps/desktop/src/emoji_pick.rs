//! An emoji for a bot's face, picked from a grid of the ones that suit a helper, or written by hand: the server
//! already kept an emoji as a face, but the page gave no way to choose one.

use rune::{Color, El, TextEdit, TextStyle, col, el, row, text};
use session_view::palette::Pal;

use crate::panels::BotPanel;
use crate::text::t;
use crate::{Host, shell};

/// The emoji offered, seven to a row: helpers and animals, growing things, light and weather, work, home and food,
/// making and caring.
pub const OFFERED: [&str; 42] = [
    "🤖", "🦊", "🐱", "🐶", "🦉", "🐝", "🐢", //
    "🐙", "🦄", "🐼", "🐨", "🦁", "🐸", "🐧", //
    "🌱", "🌿", "🍀", "🌸", "🌻", "🌳", "🍄", //
    "⭐", "🌙", "☀️", "⚡", "🔥", "💡", "🌈", //
    "📚", "📈", "💼", "🛒", "✈️", "🏠", "☕", //
    "🎨", "🎵", "🎯", "🧠", "🔧", "🩺", "💬",
];

/// The grid, then a field to write any other; both write the bot page's emoji.
pub(crate) fn picker(p: &Pal, f: &BotPanel) -> El {
    const TILE: f32 = 54.0;
    let chosen = f.emoji.text.trim();
    let mut grid = col().key("emoji-grid").w_full().gap(6.0);
    for (r, chunk) in OFFERED.chunks(7).enumerate() {
        let mut line = row().key(format!("emoji-{r}")).gap(6.0);
        for &e in chunk {
            let on = chosen == e;
            line = line.child(
                el().key(format!("emoji-{e}"))
                    .role("button")
                    .label(t!("botpage_emoji", emoji = e))
                    .w(TILE)
                    .h(TILE)
                    .radius(12.0)
                    .center()
                    .fill(if on { shell::soft(p) } else { Color::TRANSPARENT })
                    .border(if on { 2.0 } else { 0.0 }, p.border)
                    .hover(shell::soft(p))
                    .child(text(e).font(TextStyle::new(30.0, 400.0)))
                    .on_press(move |s: &mut Host| {
                        s.bot_panel.emoji = TextEdit::new(e);
                        s.bot_panel.picture.shown = None;
                    }),
            );
        }
        grid = grid.child(line);
    }
    let own = crate::botpage::input(p, "emoji-own", t!("botpage_emoji_write"), "🦔", &f.emoji, false, |s| &mut s.bot_panel.emoji);
    col().key("emoji-tab")
        .w_full()
        .gap(12.0)
        .child(grid)
        .child(text(t!("botpage_emoji_write")).font(rune::tok::type_::LABEL).color(p.muted))
        .child(own)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_offered_emoji_fits_what_the_server_keeps_and_is_offered_once() {
        let mut seen = std::collections::HashSet::new();
        for e in super::OFFERED {
            assert!(e.chars().count() <= 16 && seen.insert(e), "{e}");
        }
    }
}
