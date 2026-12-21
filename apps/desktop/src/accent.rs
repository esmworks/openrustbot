//! The tone of the app's accent: the colour of what is chosen, sent and on. Green is the app's own; a person who
//! sees the app all day may want another, and the tone is laid into the app's theme so every part of the app that
//! reads the accent from the palette follows it (`shell::register_theme`).

use rune::{Color, El, row};
use session_view::palette::Pal;

use crate::Host;
use crate::text::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Green,
    Blue,
    Purple,
    Pink,
    Orange,
    Teal,
    Graphite,
}

impl Accent {
    pub const ALL: [Accent; 7] = [Accent::Green, Accent::Blue, Accent::Purple, Accent::Pink, Accent::Orange, Accent::Teal, Accent::Graphite];

    /// How it is saved.
    pub fn key(self) -> &'static str {
        match self {
            Accent::Green => "green",
            Accent::Blue => "blue",
            Accent::Purple => "purple",
            Accent::Pink => "pink",
            Accent::Orange => "orange",
            Accent::Teal => "teal",
            Accent::Graphite => "graphite",
        }
    }

    pub fn from_key(key: &str) -> Option<Accent> {
        Accent::ALL.into_iter().find(|a| a.key() == key)
    }

    /// The filled accent, then its text on a dark and on a light background, each dark enough or light enough to
    /// read there.
    pub fn colors(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Accent::Green => ("#2b8152ff", "#4fb07dff", "#2b8152ff"),
            Accent::Blue => ("#2f6fd0ff", "#6aa2f2ff", "#2563c4ff"),
            Accent::Purple => ("#7247c9ff", "#a687ecff", "#6a3fc2ff"),
            Accent::Pink => ("#c03b7aff", "#ec7fb0ff", "#b3336fff"),
            Accent::Orange => ("#c25e14ff", "#f0995aff", "#b05410ff"),
            Accent::Teal => ("#16807cff", "#4cbcb5ff", "#11736fff"),
            Accent::Graphite => ("#4e5560ff", "#a3abb7ff", "#454b55ff"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Accent::Green => t!("accent_green"),
            Accent::Blue => t!("accent_blue"),
            Accent::Purple => t!("accent_purple"),
            Accent::Pink => t!("accent_pink"),
            Accent::Orange => t!("accent_orange"),
            Accent::Teal => t!("accent_teal"),
            Accent::Graphite => t!("accent_graphite"),
        }
    }
}

/// A dot of each tone; the one in use is ringed.
pub(crate) fn swatches(s: &Host, p: &Pal) -> El {
    let mut out = row().key("accent-tones").gap(6.0).center_y();
    for a in Accent::ALL {
        let on = s.prefs.accent == a;
        let fill = rune::color::hex(a.colors().0).unwrap_or(p.accent);
        out = out.child(
            rune::el()
                .key(format!("accent-{}", a.key()))
                .role("button")
                .label(a.label().to_owned())
                .w(30.0)
                .h(30.0)
                .radius(15.0)
                .center()
                .border(2.0, if on { p.text } else { Color::TRANSPARENT })
                .child(rune::el().key("dot").w(22.0).h(22.0).radius(11.0).fill(fill))
                .on_press(move |s: &mut Host| {
                    s.prefs.accent = a;
                    s.save_prefs();
                }),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tone_is_saved_by_a_key_of_its_own_and_has_colours_that_parse() {
        for a in Accent::ALL {
            assert_eq!(Accent::from_key(a.key()), Some(a));
            let (fill, dark, light) = a.colors();
            for c in [fill, dark, light] {
                assert!(rune::color::hex(c).is_some(), "{c}");
            }
        }
        assert_eq!(Accent::from_key("rainbow"), None);
    }
}
