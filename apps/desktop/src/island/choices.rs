//! What the person chose for the strip (`crate::notch` shows the choices): its size, what it shows at rest, and which
//! of its habits are on. Kept with the computer's other choices (`crate::prefs`), as they fit one screen and not
//! another.

/// The percent of its own size the strip may be drawn at. Narrower, a face would not fit beside the camera notch;
/// lower, the shape would end above the notch's own edge.
pub(crate) const WIDTHS: std::ops::RangeInclusive<u16> = 75..=160;
pub(crate) const HEIGHTS: std::ops::RangeInclusive<u16> = 100..=150;

/// What the strip shows while nothing waits and no bot works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Rest {
    /// The face of the bot a talk would start with.
    #[default]
    Bot,
    /// The app's own icon.
    App,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choices {
    /// Percent of the strip's own width and height, within [`WIDTHS`] and [`HEIGHTS`].
    pub(crate) width: u16,
    pub(crate) height: u16,
    /// Bots at work show in the strip. One that uses the person's screen shows either way, as they should know.
    pub(crate) work: bool,
    /// During a talk, what is answered is written below the strip too, not only said.
    pub(crate) answers: bool,
    pub(crate) rest: Rest,
    /// On a display without a camera notch the strip stays at rest too, rather than come only with something to show.
    pub(crate) plain: bool,
    /// The trackpad taps back at a press in the strip.
    pub(crate) haptics: bool,
    /// A card that comes while the app is not in front drops down for a moment.
    pub(crate) cards: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self { width: 100, height: 100, work: true, answers: true, rest: Rest::Bot, plain: true, haptics: true, cards: true }
    }
}

impl Choices {
    /// Takes one saved `name=value` line; an unknown or broken one leaves things as they are.
    pub(crate) fn read(&mut self, name: &str, value: &str) {
        let percent = |within: std::ops::RangeInclusive<u16>| value.parse::<u16>().ok().filter(|v| within.contains(v));
        let on = value != "no";
        match name {
            "strip-width" => self.width = percent(WIDTHS).unwrap_or(self.width),
            "strip-height" => self.height = percent(HEIGHTS).unwrap_or(self.height),
            "strip-work" => self.work = on,
            "strip-answers" => self.answers = on,
            "strip-rest" => self.rest = if value == "app" { Rest::App } else { Rest::Bot },
            "strip-plain" => self.plain = on,
            "strip-haptics" => self.haptics = on,
            "strip-cards" => self.cards = on,
            _ => {}
        }
    }

    /// The lines [`Self::read`] takes, only for what differs from the start.
    pub(crate) fn lines(&self) -> String {
        let start = Self::default();
        let mut out = String::new();
        let mut line = |name: &str, value: String, changed: bool| {
            if changed {
                out.push_str(&format!("{name}={value}\n"));
            }
        };
        line("strip-width", self.width.to_string(), self.width != start.width);
        line("strip-height", self.height.to_string(), self.height != start.height);
        line("strip-rest", "app".into(), self.rest == Rest::App);
        for (name, on) in [
            ("strip-work", self.work),
            ("strip-answers", self.answers),
            ("strip-plain", self.plain),
            ("strip-haptics", self.haptics),
            ("strip-cards", self.cards),
        ] {
            line(name, "no".into(), !on);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(lines: &str) -> Choices {
        let mut out = Choices::default();
        for (name, value) in lines.lines().filter_map(|l| l.split_once('=')) {
            out.read(name, value);
        }
        out
    }

    #[test]
    fn the_choices_come_back_as_they_were_written() {
        let all = Choices { width: 130, height: 115, work: false, answers: false, rest: Rest::App, plain: false, haptics: false, cards: false };
        assert_eq!(back(&all.lines()), all);
        assert_eq!(Choices::default().lines(), "");
    }

    #[test]
    fn a_size_that_would_not_clear_the_notch_is_not_taken() {
        assert_eq!(back("strip-width=20\nstrip-height=50\nstrip-width=wide\n"), Choices::default());
    }
}
