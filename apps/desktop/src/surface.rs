//! The shade of the dark look: the greys the window, the columns and the cards are drawn in. Neutral grey is the
//! app's own and the one the others are made from; a person who keeps the app open all day may find a cooler, a
//! warmer or a violet dark easier on the eyes. Those are the same ladder of lightness with a little colour in it, so
//! text and borders read the same on them; black has a darker ladder of its own.

use crate::text::t;

/// The lightness of each ground of a dark shade, from the page up to what stands highest. The list's column stands a
/// little over the page, a card a clear step over both, and each layer above it a smaller one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grounds {
    pub base: f32,
    pub side: f32,
    pub layer_1: f32,
    pub layer_2: f32,
    pub layer_3: f32,
    pub layer_4: f32,
}

/// The page is a dark grey rather than near black: on near black a card a few steps up is barely apart from the page,
/// and light words glare.
const GREY: Grounds = Grounds { base: 0.209, side: 0.255, layer_1: 0.309, layer_2: 0.335, layer_3: 0.356, layer_4: 0.385 };

/// For a person who wants the page black, as on a screen whose black pixels are off. The steps over it are wider than
/// the grey's, as the eye tells the darkest greys apart least.
const BLACK: Grounds = Grounds { base: 0.0, side: 0.165, layer_1: 0.225, layer_2: 0.262, layer_3: 0.29, layer_4: 0.325 };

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
    Black,
    Harbor,
    Umber,
    Dusk,
}

impl Surface {
    pub const ALL: [Surface; 5] = [Surface::Graphite, Surface::Black, Surface::Harbor, Surface::Umber, Surface::Dusk];

    /// How it is saved.
    pub fn key(self) -> &'static str {
        match self {
            Surface::Graphite => "graphite",
            Surface::Black => "black",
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
            Surface::Black => t!("look_surface_black"),
            Surface::Harbor => t!("look_surface_harbor"),
            Surface::Umber => t!("look_surface_umber"),
            Surface::Dusk => t!("look_surface_dusk"),
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Surface::Graphite => t!("look_surface_graphite_hint"),
            Surface::Black => t!("look_surface_black_hint"),
            Surface::Harbor => t!("look_surface_harbor_hint"),
            Surface::Umber => t!("look_surface_umber_hint"),
            Surface::Dusk => t!("look_surface_dusk_hint"),
        }
    }

    /// The colour in its greys, as OKLCH chroma and hue: none for graphite and black, a slate blue, a warm brown, a violet.
    /// The backgrounds take it whole; the text a third of it, so words stay plain.
    fn tint(self) -> (f32, f32) {
        match self {
            Surface::Graphite | Surface::Black => (0.0, 0.0),
            Surface::Harbor => (0.018, 255.0),
            Surface::Umber => (0.013, 65.0),
            Surface::Dusk => (0.032, 295.0),
        }
    }

    pub(crate) fn grounds(self) -> Grounds {
        if self == Surface::Black { BLACK } else { GREY }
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
        assert_eq!(Surface::Black.ground(Surface::Black.grounds().base), rune::Color::BLACK);
    }

    #[test]
    fn quiet_words_stay_readable_on_a_card_in_every_shade() {
        let light = |c: rune::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let contrast = |words: f32, on: f32, s: Surface| (light(s.ink(words)) + 0.05) / (light(s.ground(on)) + 0.05);
        for s in Surface::ALL {
            let ground = s.grounds();
            assert!(contrast(ink::BASE, ground.layer_1, s) > 7.0, "{} text", s.key());
            assert!(contrast(ink::MUTED, ground.layer_3, s) > 4.5, "{} muted text", s.key());
            assert!(contrast(ink::FAINT, ground.layer_1, s) > 3.0, "{} hints", s.key());
        }
        let grey = |l: f32| light(rune::oklch(l, 0.0, 0.0)) + 0.05;
        assert!(grey(super::light::SIDE) / grey(super::light::MUTED) > 4.5, "muted text on the light look's list");
    }
}
