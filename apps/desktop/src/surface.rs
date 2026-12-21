//! The shade of the dark look: the greys the window, the columns and the cards are drawn in. Neutral grey is the
//! app's own; a person who keeps the app open all day may find a cooler, a warmer or a violet dark easier on the
//! eyes. Each is the same ladder of lightness with a little colour in it, so text and borders read the same on all.

use crate::text::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Graphite,
    Harbor,
    Umber,
    Dusk,
}

impl Surface {
    pub const ALL: [Surface; 4] = [Surface::Graphite, Surface::Harbor, Surface::Umber, Surface::Dusk];

    /// How it is saved.
    pub fn key(self) -> &'static str {
        match self {
            Surface::Graphite => "graphite",
            Surface::Harbor => "harbor",
            Surface::Umber => "umber",
            Surface::Dusk => "dusk",
        }
    }

    pub fn from_key(key: &str) -> Option<Surface> {
        Surface::ALL.into_iter().find(|s| s.key() == key)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Surface::Graphite => t!("look_surface_graphite"),
            Surface::Harbor => t!("look_surface_harbor"),
            Surface::Umber => t!("look_surface_umber"),
            Surface::Dusk => t!("look_surface_dusk"),
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Surface::Graphite => t!("look_surface_graphite_hint"),
            Surface::Harbor => t!("look_surface_harbor_hint"),
            Surface::Umber => t!("look_surface_umber_hint"),
            Surface::Dusk => t!("look_surface_dusk_hint"),
        }
    }

    /// The colour in its greys, as OKLCH chroma and hue: none for graphite, a slate blue, a warm brown, a violet.
    /// The backgrounds take it whole; the text a third of it, so words stay plain.
    fn tint(self) -> (f32, f32) {
        match self {
            Surface::Graphite => (0.0, 0.0),
            Surface::Harbor => (0.018, 255.0),
            Surface::Umber => (0.013, 65.0),
            Surface::Dusk => (0.032, 295.0),
        }
    }

    /// A background of lightness `l` in this shade.
    pub(crate) fn ground(self, l: f32) -> rune::Color {
        let (c, h) = self.tint();
        rune::oklch(l, c, h)
    }

    /// Text of lightness `l` in this shade.
    pub(crate) fn ink(self, l: f32) -> rune::Color {
        let (c, h) = self.tint();
        rune::oklch(l, c / 3.0, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shade_is_saved_by_a_key_of_its_own_and_graphite_has_no_colour() {
        for s in Surface::ALL {
            assert_eq!(Surface::from_key(s.key()), Some(s));
        }
        assert_eq!(Surface::from_key("neon"), None);
        let grey = Surface::Graphite.ground(0.2);
        assert_eq!(grey, rune::oklch(0.2, 0.0, 0.0));
        assert_ne!(Surface::Dusk.ground(0.2), grey);
    }
}
