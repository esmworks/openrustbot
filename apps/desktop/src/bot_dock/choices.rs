//! What the person chose for the dock (`super::page` shows the choices): where it stands, how large it is, its habits
//! and the bots on it. Kept with the computer's other choices (`crate::prefs`), as they fit one screen and not another.

/// The percent of its own size the dock may be drawn at.
pub(crate) const SIZES: [u16; 6] = [60, 80, 100, 120, 140, 160];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    #[default]
    Right,
}

/// The display the dock stands on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Screen {
    #[default]
    Main,
    /// The one the pointer is on, the dock moving with it.
    Pointer,
    /// One by its name, as the system numbers displays anew each time it starts; the main one while it is away.
    Named(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choices {
    pub(crate) on: bool,
    pub(crate) side: Side,
    /// On the desktop, under the windows, rather than above them.
    pub(crate) under: bool,
    pub(crate) screen: Screen,
    /// One of [`SIZES`].
    pub(crate) size: u16,
    /// Out of sight until the pointer comes to the edge.
    pub(crate) hide: bool,
    /// While out of sight, a thin line shows where it is.
    pub(crate) line: bool,
    /// A bot with a reply not read yet has a dot.
    pub(crate) dots: bool,
    /// A bot not on the dock joins it while it has something new.
    pub(crate) guests: bool,
    /// The bots on it, by id, in order. A bot of another server stays in the list while this one does not have it.
    pub(crate) bots: Vec<String>,
}

impl Default for Choices {
    fn default() -> Self {
        // Off at first: it takes room at the edge of a screen other apps use.
        Self { on: false, side: Side::Right, under: false, screen: Screen::Main, size: 100, hide: false, line: true, dots: true, guests: false, bots: Vec::new() }
    }
}

impl Choices {
    /// Takes one saved `name=value` line; an unknown or broken one leaves things as they are.
    pub(crate) fn read(&mut self, name: &str, value: &str) {
        match (name, value) {
            ("dock-on", v) => self.on = v == "yes",
            ("dock-side", v) => self.side = if v == "left" { Side::Left } else { Side::Right },
            ("dock-under", v) => self.under = v == "yes",
            ("dock-screen", "pointer") => self.screen = Screen::Pointer,
            ("dock-screen-name", v) if !v.is_empty() => self.screen = Screen::Named(v.to_owned()),
            ("dock-size", v) => self.size = v.parse().ok().filter(|v| SIZES.contains(v)).unwrap_or(self.size),
            ("dock-hide", v) => self.hide = v == "yes",
            ("dock-line", v) => self.line = v != "no",
            ("dock-dots", v) => self.dots = v != "no",
            ("dock-guests", v) => self.guests = v == "yes",
            ("dock-bot", v) if !v.is_empty() && !self.bots.iter().any(|b| b == v) => self.bots.push(v.to_owned()),
            _ => {}
        }
    }

    /// The lines [`Self::read`] takes, only for what differs from the start.
    pub(crate) fn lines(&self) -> String {
        let start = Self::default();
        let mut out = String::new();
        for (name, now, first) in [
            ("dock-on", self.on, start.on),
            ("dock-under", self.under, start.under),
            ("dock-hide", self.hide, start.hide),
            ("dock-line", self.line, start.line),
            ("dock-dots", self.dots, start.dots),
            ("dock-guests", self.guests, start.guests),
        ] {
            if now != first {
                out.push_str(&format!("{name}={}\n", if now { "yes" } else { "no" }));
            }
        }
        if self.side == Side::Left {
            out.push_str("dock-side=left\n");
        }
        match &self.screen {
            Screen::Main => {}
            Screen::Pointer => out.push_str("dock-screen=pointer\n"),
            // A line break in a name would start a line of its own.
            Screen::Named(name) => out.push_str(&format!("dock-screen-name={}\n", name.replace(['\n', '\r'], " "))),
        }
        if self.size != start.size {
            out.push_str(&format!("dock-size={}\n", self.size));
        }
        for bot in &self.bots {
            out.push_str(&format!("dock-bot={bot}\n"));
        }
        out
    }

    /// Moves `bot` one place towards the top.
    pub(crate) fn raise(&mut self, bot: &str) {
        if let Some(at) = self.bots.iter().position(|b| b == bot).filter(|at| *at > 0) {
            self.bots.swap(at, at - 1);
        }
    }

    pub(crate) fn add(&mut self, bot: &str) {
        if !self.bots.iter().any(|b| b == bot) {
            self.bots.push(bot.to_owned());
        }
    }

    pub(crate) fn remove(&mut self, bot: &str) {
        self.bots.retain(|b| b != bot);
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
        let all = Choices {
            on: true,
            side: Side::Left,
            under: true,
            screen: Screen::Named("Studio Display = 2".into()),
            size: 140,
            hide: true,
            line: false,
            dots: false,
            guests: true,
            bots: vec!["b".into(), "a".into()],
        };
        assert_eq!(back(&all.lines()), all);
        let pointer = Choices { screen: Screen::Pointer, ..Choices::default() };
        assert_eq!(back(&pointer.lines()), pointer);
        assert_eq!(Choices::default().lines(), "");
        assert_eq!(back("dock-size=999\ndock-size=big\ndock-bot=\n"), Choices::default());
    }

    #[test]
    fn a_bot_is_on_the_dock_once_and_moves_up_to_the_top_and_no_further() {
        let mut c = Choices::default();
        for bot in ["a", "b", "b", "c"] {
            c.add(bot);
        }
        assert_eq!(c.bots, ["a", "b", "c"]);
        c.raise("c");
        c.raise("c");
        c.raise("c");
        assert_eq!(c.bots, ["c", "a", "b"]);
        c.remove("a");
        assert_eq!(c.bots, ["c", "b"]);
    }
}
