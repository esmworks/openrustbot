//! The shade of the dark look: the greys the window, the columns and the cards are drawn in. Neutral grey is the
//! app's own and the one the others are made from; a person who keeps the app open all day may find a cooler, a
//! warmer or a violet dark easier on the eyes. Each is the same ladder of lightness with a little colour in it, so
//! text and borders read the same on all.

use crate::text::t;

/// The lightness of each ground of the dark look, from the page up to what stands highest. The page is a dark grey
/// rather than near black: on near black a card a few steps up is barely apart from the page, and light words glare.
/// The list's column stands a little over the page, a card a clear step over both, and each layer above it a smaller
/// one.
pub(crate) mod ground {
    pub const BASE: f32 = 0.209;
    pub const SIDE: f32 = 0.255;
    pub const LAYER_1: f32 = 0.309;
    pub const LAYER_2: f32 = 0.335;
    pub const LAYER_3: f32 = 0.356;
    pub const LAYER_4: f32 = 0.385;
}

/// The lightness of the dark look's words: the text, what is quieter beside it, and the faintest hints.
pub(crate) mod ink {
    pub const BASE: f32 = 0.925;
    pub const MUTED: f32 = 0.767;
    pub const FAINT: f32 = 0.65;
}

/// The light look's lightness, in neutral greys: a white page, the list's column a light grey beside it, a reply on a
/// grey of its own between the two, and cards white with an edge.
pub(crate) mod light {
    pub const BASE: f32 = 1.0;
    pub const SIDE: f32 = 0.947;
    pub const LAYER_1: f32 = 1.0;
    pub const LAYER_2: f32 = 0.975;
    pub const LAYER_3: f32 = 0.964;
    pub const LAYER_4: f32 = 0.945;
    pub const BORDER: f32 = 0.92;
    pub const TEXT: f32 = 0.2;
    pub const MUTED: f32 = 0.5;
}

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

    #[test]
    fn quiet_words_stay_readable_on_a_card_in_every_shade() {
        let light = |c: rune::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let contrast = |words: f32, on: f32, s: Surface| (light(s.ink(words)) + 0.05) / (light(s.ground(on)) + 0.05);
        for s in Surface::ALL {
            assert!(contrast(ink::BASE, ground::LAYER_1, s) > 7.0, "{} text", s.key());
            assert!(contrast(ink::MUTED, ground::LAYER_3, s) > 4.5, "{} muted text", s.key());
            assert!(contrast(ink::FAINT, ground::LAYER_1, s) > 3.0, "{} hints", s.key());
        }
        let grey = |l: f32| light(rune::oklch(l, 0.0, 0.0)) + 0.05;
        assert!(grey(super::light::SIDE) / grey(super::light::MUTED) > 4.5, "muted text on the light look's list");
    }
}
