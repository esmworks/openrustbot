//! The app's own items in the menu bar: looking for an update, the window's size, and stopping every bot at work.

use crate::prefs::ZOOMS;
use crate::{Host, t};
use rune::{MenuItem, Shortcut};

fn keys(chord: &str) -> Option<Shortcut> {
    chord.parse().ok()
}

fn with_keys(item: MenuItem<Host>, chord: &str) -> MenuItem<Host> {
    match keys(chord) {
        Some(k) => item.key_equivalent(k),
        None => item,
    }
}

/// The items, in their menus. Their words are the language the app started in.
pub fn items() -> Vec<MenuItem<Host>> {
    let view = "View";
    vec![
        MenuItem::new(t!("menu_check_updates"), |s: &mut Host, _| s.show_updates()).id("check-updates"),
        with_keys(MenuItem::new(t!("menu_zoom_in"), |s: &mut Host, _| s.zoom_by(1)).id("zoom-in").menu(view), "mod+equal"),
        with_keys(MenuItem::new(t!("menu_zoom_out"), |s: &mut Host, _| s.zoom_by(-1)).id("zoom-out").menu(view), "mod+minus"),
        with_keys(MenuItem::new(t!("menu_zoom_reset"), |s: &mut Host, _| s.zoom_by(0)).id("zoom-reset").menu(view), "mod+0"),
        MenuItem::separator().menu(view),
        with_keys(MenuItem::new(t!("menu_stop_all"), |s: &mut Host, _| s.stop_all()).id("stop-all").menu(view), "mod+shift+period"),
    ]
}

/// The size `by` steps from `now` among the sizes Settings offers; 0 is the usual size.
pub fn zoom_step(now: f32, by: i32) -> f32 {
    if by == 0 {
        return 1.0;
    }
    let at = ZOOMS.iter().position(|z| (z - now).abs() < 0.001).unwrap_or(3) as i32;
    let next = (at + by).clamp(0, ZOOMS.len() as i32 - 1) as usize;
    ZOOMS.get(next).copied().unwrap_or(1.0)
}

impl Host {
    /// Makes the window's words and controls a size larger (1), smaller (-1) or the usual size (0).
    pub(crate) fn zoom_by(&mut self, by: i32) {
        self.prefs.zoom = zoom_step(self.prefs.zoom, by);
        self.save_prefs();
    }

    /// Stops every turn running, in every chat.
    pub(crate) fn stop_all(&mut self) {
        let chats: Vec<String> = self.store.chats().iter().filter(|c| self.store.live(&c.id).is_some()).map(|c| c.id.clone()).collect();
        for chat in chats {
            self.stop_thread(chat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_moves_a_step_at_a_time_within_the_offered_sizes() {
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.0, -1), 0.9);
        assert_eq!(zoom_step(2.0, 1), 2.0);
        assert_eq!(zoom_step(0.67, -1), 0.67);
        assert_eq!(zoom_step(1.5, 0), 1.0);
        assert_eq!(zoom_step(1.33, 1), 1.1, "a size not offered moves from the usual one");
        for chord in ["mod+equal", "mod+minus", "mod+0", "mod+shift+period"] {
            assert!(keys(chord).is_some(), "{chord}");
        }
        assert_eq!(items().len(), 6);
    }
}
