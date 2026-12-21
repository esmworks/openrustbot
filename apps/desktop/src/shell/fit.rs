//! How the window's width is shared once the text size is applied. A larger text size draws the same window in fewer
//! of the view's points (window points over the size), so a size that fits a wide window leaves a narrow one without
//! room for the list and a chat; every width here is in the view's points, the ones the layout is built in.

use crate::Host;
use crate::prefs::{SIDEBAR_MIN, ZOOMS};

/// The narrowest view the window is drawn in: the list at its narrowest beside a chat that still reads. A text size
/// that would leave less is drawn smaller until the window is widened, but never smaller than the usual size.
pub const VIEW_MIN: f32 = 560.0;

/// The room a chat keeps before the list gives up any of its width.
pub const CHAT_ROOM: f32 = 480.0;

/// Below this a chat's header leaves out how much of the plan is used, which the bot's panel also shows.
pub const HEADER_FULL: f32 = 560.0;

/// Below this the header leaves out the model too, for the bot's chip and the buttons to stay whole; the bot's settings
/// still choose it.
pub const HEADER_MODEL: f32 = 420.0;

/// Below this view height an empty chat's welcome is drawn small, so the bot's name stays above the composer.
pub const SHORT_VIEW: f32 = 560.0;

/// The settings' list at its narrowest, and the room it leaves the page before it narrows: a window drawn at a large
/// text size gives the page its width first.
pub const SETTINGS_NAV_MIN: f32 = 180.0;
pub const SETTINGS_PAGE_MIN: f32 = 360.0;

/// How wide a settings row's words (with the icon before them) count when the row is laid out: a row too narrow for
/// them beside its controls puts the controls on a line of their own under them, instead of squeezing the words to one
/// a line under a control drawn over them.
pub const ITEM_WORDS: f32 = 240.0;

/// The window as it was last drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// The view's width and height, in its own points.
    pub w: f32,
    pub h: f32,
    /// The text size the window was drawn at: the one chosen, or a smaller one a narrow window needs.
    pub zoom: f32,
}

impl Default for Room {
    fn default() -> Self {
        Self { w: 0.0, h: 0.0, zoom: 1.0 }
    }
}

/// The text size to draw a window `window_w` points wide at, for the size `chosen`: one of the sizes Settings offers,
/// so a window being resized steps between sizes instead of rescaling at every point it moves.
pub fn zoom(chosen: f32, window_w: f32) -> f32 {
    let chosen = chosen.max(0.5);
    if window_w <= 0.0 || window_w / chosen >= VIEW_MIN {
        return chosen;
    }
    let floor = chosen.min(1.0);
    let fits = window_w / VIEW_MIN;
    ZOOMS.iter().copied().filter(|z| *z >= floor && *z <= fits).fold(floor, f32::max)
}

/// A side column's width in a view `view_w` wide, for its own width `chosen`: it narrows, down to `least`, so what is
/// beside it keeps `keep`.
pub fn share(chosen: f32, least: f32, keep: f32, view_w: f32) -> f32 {
    if view_w <= 0.0 {
        return chosen;
    }
    chosen.min((view_w - keep).max(least.min(chosen)))
}

/// The list's width in a view `view_w` wide, for the width the person gave it: it narrows, down to its narrowest, so
/// the chat keeps its room.
pub fn sidebar_w(chosen: f32, view_w: f32) -> f32 {
    share(chosen, SIDEBAR_MIN, CHAT_ROOM, view_w)
}

impl Host {
    /// The list's width in the window as last drawn.
    pub(crate) fn sidebar_w(&self) -> f32 {
        sidebar_w(if self.rail() { crate::prefs::SIDEBAR_RAIL } else { self.prefs.sidebar }, self.window.get().w)
    }

    /// Whether the list is drawn folded to its faces: as the person left it, or while a file is open on the chat
    /// screen, which wants the room; the width they chose comes back when the file is closed.
    pub(crate) fn rail(&self) -> bool {
        self.prefs.rail() || self.folded_for_file()
    }

    /// Whether the list is folded only because a file is open beside or in place of the chat.
    pub(crate) fn folded_for_file(&self) -> bool {
        !self.prefs.rail() && self.preview.is_some() && self.screen == crate::panels::Screen::Chat
    }

    /// A side column's width in the window as last drawn: `chosen`, narrowed down to `least` so `keep` is left beside it.
    pub(crate) fn side_w(&self, chosen: f32, least: f32, keep: f32) -> f32 {
        share(chosen, least, keep, self.window.get().w)
    }

    /// Whether the window as last drawn is too low for things drawn at their full height.
    pub(crate) fn short(&self) -> bool {
        let h = self.window.get().h;
        h > 0.0 && h < SHORT_VIEW
    }

    /// The text size the window is drawn at.
    pub(crate) fn zoom_now(&self) -> f32 {
        self.window.get().zoom
    }

    /// Whether the bot's panel has room beside the list and a readable chat, and beside a chat open next to it.
    /// A file open beside the chat takes the panel's place.
    pub(crate) fn panel_fits(&self) -> bool {
        crate::file_preview::beside(self).is_none() && self.window.get().w >= self.sidebar_w() + super::PANEL_W + 520.0 + self.beside_w()
    }

    /// The width of what is open beside the chat: a file, or else another chat.
    fn beside_w(&self) -> f32 {
        crate::file_preview::beside(self).or(crate::side_chat::shown(self).map(|_| crate::side_chat::SIDE_W)).unwrap_or(0.0)
    }

    /// The width a chat's header has: the window less the list and whatever is shown beside the chat.
    pub(crate) fn stage_w(&self) -> f32 {
        let panel = if self.panel_open && self.panel_fits() { super::PANEL_W } else { 0.0 };
        self.window.get().w - self.sidebar_w() - self.beside_w() - panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_window_keeps_the_chosen_size() {
        assert_eq!(zoom(1.75, 1440.0), 1.75);
        assert_eq!(zoom(1.0, 900.0), 1.0);
    }

    #[test]
    fn a_narrow_window_draws_a_large_size_smaller_but_not_below_the_usual() {
        assert_eq!(zoom(2.0, 840.0), 1.5);
        assert_eq!(zoom(2.0, 900.0), 1.5, "the size steps down to one Settings offers");
        assert_eq!(zoom(1.75, 1000.0), 1.75, "1000 points at 175% still leave the list and a chat their room");
        assert_eq!(zoom(1.75, 500.0), 1.0, "a window narrower than the view's minimum stays at the usual size");
        assert_eq!(zoom(0.8, 300.0), 0.8, "a size smaller than the usual is the person's own");
        assert_eq!(zoom(1.5, 0.0), 1.5, "before the window's size is known");
    }

    #[test]
    fn the_list_narrows_before_the_chat_does() {
        assert_eq!(sidebar_w(340.0, 1200.0), 340.0);
        assert_eq!(sidebar_w(340.0, 780.0), 300.0);
        assert_eq!(sidebar_w(340.0, 560.0), SIDEBAR_MIN);
        assert_eq!(sidebar_w(256.0, 0.0), 256.0);
        assert_eq!(share(200.0, 240.0, 480.0, 600.0), 200.0, "a column never widens past its own width");
    }
}
