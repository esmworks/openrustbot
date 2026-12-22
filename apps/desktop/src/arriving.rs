//! The window while it opens, and while it moves to a server the person picked: the name, with the app's own round
//! green bot for its "o", and a row of the figures a bot can be given running in from the left to stand side by side
//! in the middle. It covers the window until the
//! server it opens on has said who the person is and what their bots are, and has sent all it has saved (the
//! chats' messages and cards come over the live feed, a little at a time), so the window shows everything at once
//! rather than fill in piece by piece, and never shows one server's bots and then another's: a server through
//! openrustbot.com is opened only once its tunnel is up, and the window waits on this computer's server meanwhile.
//!
//! The figures are any, picked at random, so nothing has to be read before they set off. The one going furthest
//! sets off first so none runs through another; once there they breathe. A server that does not answer is not
//! waited on for ever: after `GIVE_UP_MS` the window shows what it has, with what went wrong. On a move the figures
//! set off with the press, over the server being left, and get to their places even when the next one is quicker.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;

use protocol::Bot;
use rune::{Beat, Easing, El, LoopSpec, Sequence, TextStyle, Tx, el, row, text};
use session_view::palette::Pal;

use crate::shell::{self, Doing};
use crate::text::t;
use crate::{Host, mascots};

/// How many run in at most: one row that still fits a narrow window.
const COUNT: usize = 9;
/// How large a figure is drawn at most and at least; the space between them is a quarter of that.
const MAX_SIZE: f32 = 104.0;
const MIN_SIZE: f32 = 44.0;
/// A figure smaller than this reads as a dot, so fewer run in instead.
const MIN_READABLE: f32 = 60.0;
/// The room kept free at the row's two ends together.
const PADDING: f32 = 64.0;
/// How long one figure takes to run in, and how far apart they set off, in seconds.
const RUN: f64 = 0.95;
const GAP: f64 = 0.11;
/// How long the whole row takes to get to its places and stand for a moment.
const RUN_ALL_MS: i64 = ((RUN + (COUNT - 1) as f64 * GAP) * 1000.0) as i64 + 250;
/// How long the window waits for its server before showing what it has.
const GIVE_UP_MS: i64 = 15_000;
/// The app's own colour, that of its icon: its round green bot stands in for the name's "o".
const MASCOT_COLOR: &str = "#56b47f";
/// How many letter heights wide the name is drawn, its bot included, so it is made smaller where it would not fit.
const SIGN_EMS: f32 = 6.6;

impl Host {
    /// The window may have what it opened for: the server it stays on has said who the person is and its first
    /// catch-up has landed; both are asked for, whichever comes last lifts the screen. A server still to be moved to,
    /// or being moved to, keeps the window waiting.
    pub(crate) fn arrived(&mut self) {
        if !self.switching && self.then_open.is_none() && self.me.is_some() && self.caught_up && !crate::setup::deciding(self) {
            self.arriving = false;
        }
    }
}

impl Host {
    /// The person picked another server: the figures run in until it is there.
    pub(crate) fn run_in_for_move(&mut self) {
        self.arriving = true;
        self.moving_since = Some(crate::now_ms());
    }

    /// The move did not come off: the window shows the server it has.
    pub(crate) fn stay_here(&mut self) {
        self.arriving = false;
        self.moving_since = None;
    }

    /// Reads the bots, groups, chats, routines and places again: the feed passed over their changes from before it
    /// connected, as the lists read on opening were newer, and what changed between that read and the feed
    /// connecting is read now.
    pub(crate) fn read_catalog_again(&self) {
        let api = self.api.clone();
        self.spawn(async move { api.state().await.ok().map(crate::Incoming::Catalog) });
    }

    pub(crate) fn catalog_read_again(&mut self, state: protocol::ServerState) {
        self.store.set_catalog(state.bots, state.groups, state.chats);
        self.store.set_routines(state.routines);
        self.store.set_places(state.places);
        self.people = state.people;
    }
}

/// Whether the window is still opening.
pub(crate) fn shown(s: &Host) -> bool {
    ends_at(s.arriving, s.moving_since, s.started_ms) > s.now_ms
}

/// Whether the opening screen, up at the last look if `was`, has gone. Nothing else may happen when its time runs out,
/// as when the server answered before the figures were in place, so the window asks to be woken for it.
pub(crate) fn lifted(s: &Host, was: bool, now: f64, tx: &mut Tx) -> bool {
    let left = ends_at(s.arriving, s.moving_since, s.started_ms) - s.now_ms;
    if left > 0 {
        tx.wake_at(now + left as f64 / 1000.0);
    }
    was && left <= 0
}

/// When the opening screen goes at the latest; long past when nothing opens. `moving_since` is when the person picked
/// another server, if that is why it opens; `started_ms` when the window on the server it has was made.
fn ends_at(arriving: bool, moving_since: Option<i64>, started_ms: i64) -> i64 {
    let given_up = if arriving { moving_since.map_or(started_ms, |at| at.max(started_ms)) + GIVE_UP_MS } else { 0 };
    given_up.max(moving_since.map_or(0, |at| at + RUN_ALL_MS))
}

/// As large as `count` figures and their gaps let them be across `width`, up to `MAX_SIZE`.
fn size_for(count: usize, width: f32) -> f32 {
    let n = count.max(1) as f32;
    let fit = ((width - PADDING) / (n + (n - 1.0) / 4.0)).floor();
    fit.clamp(MIN_SIZE, MAX_SIZE)
}

/// The name's letter height: a little over a figure's, and no wider than the window.
fn sign_size(figure: f32, width: f32) -> f32 {
    (figure * 1.1).min((width - PADDING) / SIGN_EMS).round()
}

/// As many as fit across `width` while each stays large enough to read, at most `COUNT`.
fn count_for(width: f32) -> usize {
    (4..=COUNT).rev().find(|n| size_for(*n, width) >= MIN_READABLE).unwrap_or(3)
}

/// The figures that run in, picked once for the life of the app, so the same ones stay while the window moves
/// from this computer's server to another.
fn runners() -> Vec<&'static str> {
    thread_local! {
        static PICKED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    PICKED.with(|picked| {
        let mut picked = picked.borrow_mut();
        if picked.is_empty() {
            let mut all: Vec<&'static str> = mascots::ids().collect();
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9, |d| d.subsec_nanos() ^ d.as_secs() as u32)
                | 1;
            // A small xorshift is enough to shuffle a handful of figures.
            for i in (1..all.len()).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                all.swap(i, seed as usize % (i + 1));
            }
            all.truncate(COUNT);
            *picked = all;
        }
        picked.clone()
    })
}

/// A sequence's beats kept for the life of the app, as a sequence holds them by reference; one set for each key.
fn kept(key: String, make: impl FnOnce() -> Vec<Beat>) -> &'static [Beat] {
    thread_local! {
        static MADE: RefCell<HashMap<String, &'static [Beat]>> = RefCell::new(HashMap::new());
    }
    MADE.with(|made| *made.borrow_mut().entry(key).or_insert_with(|| Box::leak(make().into_boxed_slice())))
}

fn deg(d: f32) -> f32 {
    d * PI / 180.0
}

/// From off the window's left edge to its place, fast at first and braking as it arrives.
fn run_in(from: f32) -> &'static [Beat] {
    kept(format!("run-{}", from.round()), || {
        vec![Beat::new(0.0).translate(-from, 0.0), Beat::new(RUN).easing(Easing::cubic(0.22, 0.75, 0.32, 1.0))]
    })
}

/// Hops while running, leaning into the run; brakes, leans back as it lands and stands up. The hops come early,
/// while the run is still fast, and are as high as the figure is large.
fn hops(size: f32) -> &'static [Beat] {
    kept(format!("hops-{}", size.round()), || {
        let up = |at: f64, k: f32, lean: f32| Beat::new(RUN * at).translate(0.0, -size * k).rotate(deg(lean)).easing(Easing::LINEAR);
        vec![
            Beat::new(0.0).rotate(deg(10.0)),
            up(0.09, 0.22, 10.0),
            up(0.18, 0.0, 10.0),
            up(0.28, 0.17, 8.0),
            up(0.38, 0.0, 8.0),
            up(0.50, 0.11, 5.0),
            up(0.62, 0.0, 3.0),
            Beat::new(RUN * 0.76).rotate(deg(-6.0)).scale(0.96).easing(Easing::EASE_OUT),
            Beat::new(RUN * 0.88).translate(0.0, -size * 0.05).rotate(deg(1.0)).scale(1.02).easing(Easing::EASE_IN_OUT),
            Beat::new(RUN).easing(Easing::EASE_IN_OUT),
        ]
    })
}

/// Once there, rises a little and fills out as it breathes in, from its feet.
fn breath(size: f32) -> &'static [Beat] {
    kept(format!("breath-{}", size.round()), || {
        vec![Beat::new(0.0), Beat::new(1.7).translate(0.0, -size * 0.012).scale(1.015), Beat::new(3.4)]
    })
}

/// The name comes up as they arrive.
fn sign_up() -> &'static [Beat] {
    kept("sign".into(), || vec![Beat::new(0.0).opacity(0.0).translate(0.0, 8.0), Beat::new(0.6).easing(Easing::EASE_OUT)])
}

/// The name in heavy letters, the app's round green bot standing in for its "o"; it moves and blinks as bots do.
fn wordmark(p: &Pal, size: f32) -> El {
    let letters = |key: &'static str, words: &str| text(words.to_owned()).key(key).font(TextStyle::new(size, 800.0)).color(p.text);
    let face = (size * 0.7).round();
    let bot = Bot { id: "arriving-wordmark".into(), avatar: Some("object:circle".into()), color: Some(MASCOT_COLOR.into()), ..Default::default() };
    row()
        .key("arriving-sign")
        .center_y()
        .gap(size * 0.02)
        .looping(LoopSpec::sequence(Sequence::new(sign_up()).delay(0.25)))
        .child(letters("arriving-sign-head", "OpenRustB"))
        .child(el().key("arriving-sign-o").w(face).h(face).child(shell::lively(&bot, face, Some(Doing::Idle), "arriving")))
        .child(letters("arriving-sign-tail", "t"))
}

/// The opening screen over the whole window, `width` points wide.
pub(crate) fn view(p: &Pal, width: f32) -> El {
    let picked = runners();
    let count = count_for(width).min(picked.len());
    let size = size_for(count, width);
    let mut line = row().key("arriving-row").center_y().gap((size / 4.0).round()).min_h(size);
    for (i, id) in picked.iter().take(count).enumerate() {
        // The one going furthest, on the right, sets off first.
        let delay = (count - 1 - i) as f64 * GAP;
        let figure = match mascots::picture(id) {
            Some(px) => el().w(size).h(size).pixels(&px),
            None => el().w(size).h(size),
        };
        let breathes = el()
            .key("breathes")
            .w(size)
            .h(size)
            .origin(0.5, 1.0)
            .looping(LoopSpec::sequence(Sequence::new(breath(size)).repeating().delay(delay + RUN)))
            .child(figure);
        let hopping = el()
            .key("hops")
            .w(size)
            .h(size)
            .origin(0.5, 1.0)
            .looping(LoopSpec::sequence(Sequence::new(hops(size)).delay(delay)))
            .child(breathes);
        line = line.child(
            el().key(format!("arriving-{id}"))
                .w(size)
                .h(size)
                .looping(LoopSpec::sequence(Sequence::new(run_in(width)).delay(delay)))
                .child(hopping),
        );
    }
    rune::col()
        .key("arriving")
        .role("status")
        .label(t!("arriving_opening"))
        .w_full()
        .h_full()
        .fill(p.bg_base)
        .window_drag()
        .center()
        .gap((size * 0.7).round())
        .child(wordmark(p, sign_size(size, width)))
        .child(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_fits_the_window_and_stays_readable() {
        for width in [360.0_f32, 600.0, 900.0, 1400.0, 2400.0] {
            let n = count_for(width);
            let size = size_for(n, width);
            assert!((3..=COUNT).contains(&n), "{width}");
            assert!(n as f32 * size + (n as f32 - 1.0) * size / 4.0 <= width.max(PADDING + n as f32 * MIN_SIZE * 1.25), "{width}");
            assert!((MIN_SIZE..=MAX_SIZE).contains(&size), "{width}");
        }
        assert_eq!(count_for(2400.0), COUNT);
    }

    #[test]
    fn the_name_stays_inside_a_narrow_window_and_a_little_over_a_figure_in_a_wide_one() {
        for width in [360.0_f32, 600.0, 900.0] {
            assert!(sign_size(size_for(count_for(width), width), width) * SIGN_EMS <= width - PADDING + 1.0, "{width}");
        }
        assert_eq!(sign_size(MAX_SIZE, 2400.0), (MAX_SIZE * 1.1).round());
    }

    fn covers(arriving: bool, moving_since: Option<i64>, started_ms: i64, now_ms: i64) -> bool {
        ends_at(arriving, moving_since, started_ms) > now_ms
    }

    #[test]
    fn a_move_shows_the_whole_run_and_is_not_waited_on_for_ever() {
        // The next server was there at once: its window, made at 1100, waits for the figures.
        assert!(covers(false, Some(1000), 1100, 1000 + RUN_ALL_MS - 1));
        assert!(!covers(false, Some(1000), 1100, 1000 + RUN_ALL_MS));
        // It is slow: the wait starts again once it answered, and ends.
        assert!(covers(true, Some(1000), 0, 1000 + GIVE_UP_MS - 1));
        assert!(!covers(true, Some(1000), 0, 1000 + GIVE_UP_MS));
        assert!(covers(true, Some(1000), 9000, 9000 + GIVE_UP_MS - 1));
        // The app's own start is over as soon as its server is there.
        assert!(covers(true, None, 1000, 1001) && !covers(false, None, 1000, 1001));
    }

    #[test]
    fn the_runners_are_different_figures_and_stay_the_same() {
        let first = runners();
        assert_eq!(first.len(), COUNT.min(mascots::ids().count()));
        let mut unique = first.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), first.len());
        assert_eq!(runners(), first);
    }
}
