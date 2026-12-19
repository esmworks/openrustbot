//! A bot's face that moves, so a bot on the screen reads as someone there rather than a picture. Its big eyes look
//! about, its lids slide over them, its body leans after them, rises and breathes, all of it gliding; how depends on
//! what it is doing (`pose`): at rest it looks about and blinks, thinking or running its tools it works a thing out and
//! reads, writing it is bent over the work, and just done with a turn it is glad for a few seconds, its eyes smiling
//! arcs as it hops from foot to foot. Waiting on the person (a question, an approval), its face gives way to an
//! exclamation mark in its colour, which pops and wobbles every couple of seconds. Where the face only names the bot
//! (a list, a picker, a card) it stays still (`shell::avatar`).
//!
//! The eyes also turn to the pointer wherever it is in the window, as the person moves it, the way a face in the
//! room would; the look reaches about three quarters a face's width away and saturates softly further out, and the
//! eyes grow a little as it comes close. A large face turns toward it in perspective as well (`shape`). Thinking, it
//! keeps its eyes on its page instead: a face that turned to the pointer mid-line would read as not working.
//!
//! All of it is Rune loops, which the render thread plays without the app drawing anything again, and springs on
//! values the pointer sets. Each bot gets its own timings from its id, so a list of bots does not move in step;
//! Reduce Motion holds every loop still on its first moment.

mod pose;
mod shape;

use super::{EYES, bot_color, face_body, happy_eyes};
use pose::{Part, part_loop, strength};
use protocol::Bot;
use rune::{Beat, Easing, El, Live, LoopSpec, Sequence, Spring, el, icon};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Mutex, OnceLock};

/// What a bot is doing, for how its face moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Idle,
    /// A turn is running and not writing its answer: it thinks and runs its tools.
    Working,
    /// A turn is running and its answer is coming in.
    Writing,
    /// It has put a question or an approval to the person and waits on them.
    Asking,
    /// Its turn has just ended with an answer: it is glad for a moment.
    Done,
}

/// How often the exclamation mark's loop is sampled.
const FPS: f32 = 60.0;

/// How far the eyes go to follow the pointer at a full look, in the face's 100 by 100 box: on top of their own looks.
const FOLLOW_X: f32 = 4.0;
const FOLLOW_Y: f32 = 3.0;

/// How far the eyes go on their own at a full look, in eye widths: far enough to read as turning, still inside the
/// outline.
const REACH_X: f32 = 1.15;
const REACH_Y: f32 = 0.7;

/// The least distance, in points, over which a face's look reaches about three quarters, so a small face in a list
/// still turns for a pointer right beside it.
const REACH: f32 = 56.0;

/// The least size, in points, of a face that turns toward the pointer in perspective: a turned face draws in a layer of
/// its own, which is worth it for a face that stands alone (the panel's, an empty chat's), not for each in a list or a
/// grid of tiles, where the eyes show the turn.
const TURN_FROM: f32 = 72.0;

/// How far from a turning face the eye is, as a share of its size: near enough for the far side to shrink visibly.
const PERSPECTIVE: f32 = 2.5;

/// How the face's turn and the eyes' size ease to a new one: quick, with a little give, as something soft settles.
const MORPH: Spring = Spring::new(0.4, 0.2);

/// A face on the screen that follows the pointer: where it was last drawn, where in it the eyes are (0 to 1), where
/// they look now, what it is doing, and its turn and the eyes' size.
struct Follower {
    drawn: Live<[f32; 4]>,
    eyes: (f32, f32),
    look: Live<[f32; 2]>,
    doing: Option<Doing>,
    pointer: ([f32; 2], f32),
    shape: Shapes,
}

/// The live parts of a face that the pointer sets: how much bigger the eyes are, and the face's turn as Rune takes it:
/// about the vertical axis, positive to the right, and about the horizontal one, positive tipping the top away,
/// which is looking up.
#[derive(Clone)]
struct Shapes {
    grow: Live<f32>,
    yaw: Live<f32>,
    tip: Live<f32>,
}

impl Shapes {
    fn new() -> Self {
        Self { grow: Live::new(1.0), yaw: Live::new(0.0), tip: Live::new(0.0) }
    }
}

impl Follower {
    /// Sets the turn and the eyes' size for what the face is doing and where the pointer was last.
    fn reshape(&self) {
        let (look, near) = self.pointer;
        let s = shape::shape(self.doing, look, near);
        self.shape.grow.set(s.grow);
        self.shape.yaw.set(s.yaw);
        self.shape.tip.set(-s.pitch);
    }
}

thread_local! {
    /// The faces drawn so far, by place and bot. One that is no longer on the screen keeps where it was and is aimed
    /// to no effect; there are only as many as places a bot's face is shown.
    static FOLLOWERS: RefCell<HashMap<String, Follower>> = RefCell::default();
}

/// Turns every moving face's eyes to the pointer at `at` (window points), or back to the person for `None` (the
/// pointer has left the window, or the window is behind another app). Changes no state the view reads, so the
/// caller can say [`rune::Tx::live_only`].
pub fn follow_pointer(at: Option<[f32; 2]>) {
    FOLLOWERS.with(|all| {
        for f in all.borrow_mut().values_mut() {
            let [x, y, w, h] = f.drawn.get();
            f.pointer = match at {
                Some(at) if w > 0.0 => (pointer_look(at, [x, y, w, h], f.eyes), shape::nearness(at, [x, y, w, h], f.eyes, REACH)),
                _ => ([0.0, 0.0], 0.0),
            };
            let ([lx, ly], _) = f.pointer;
            let k = w / 100.0;
            f.look.set([lx * FOLLOW_X * k, ly * FOLLOW_Y * k]);
            f.reshape();
        }
    });
}

/// Where a face at `drawn` with its eyes at `eyes` looks for a pointer at `at`, -1 to 1 each way (right, down).
fn pointer_look(at: [f32; 2], [x, y, w, h]: [f32; 4], eyes: (f32, f32)) -> [f32; 2] {
    let reach = w.max(h).max(REACH);
    let dx = (at[0] - (x + w * eyes.0)) / reach;
    let dy = (at[1] - (y + h * eyes.1)) / reach;
    let m = dx.hypot(dy);
    if !m.is_finite() || m < 1e-6 {
        return [0.0, 0.0];
    }
    let k = m.tanh() / m;
    [dx * k, dy * k]
}

/// The follower for the face at `place`, made the first time it is drawn, set for `doing`.
fn follower(place: String, eyes: (f32, f32), doing: Option<Doing>) -> (Live<[f32; 4]>, Live<[f32; 2]>, Shapes) {
    FOLLOWERS.with(|all| {
        let mut all = all.borrow_mut();
        let f = all.entry(place).or_insert_with(|| Follower {
            drawn: Live::new([0.0; 4]),
            eyes,
            look: Live::new([0.0; 2]),
            doing,
            pointer: ([0.0; 2], 0.0),
            shape: Shapes::new(),
        });
        f.eyes = eyes;
        f.doing = doing;
        f.reshape();
        (f.drawn.clone(), f.look.clone(), f.shape.clone())
    })
}

/// A bot's face doing `doing`, moving while `moving`: waiting on the person it is an exclamation mark, still or not,
/// as it is what the person has to act on; anything else is its face ([`lively`]).
pub fn acting(bot: &Bot, size: f32, doing: Doing, moving: bool, place: &str) -> El {
    if doing == Doing::Asking && has_face(bot) {
        return bang(bot, size, moving);
    }
    lively(bot, size, moving.then_some(doing), place)
}

/// Whether the bot is drawn as a face with eyes (one of the drawn faces, or the circle for none), not a picture.
fn has_face(bot: &Bot) -> bool {
    match bot.avatar.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        None => true,
        Some(a) => a.strip_prefix("object:").is_some_and(|id| !crate::mascots::is_one(id)),
    }
}

/// The exclamation mark a face gives way to while it waits on the person, in its colour and about the height of its
/// face, popping up and wobbling every [`ALARM`] seconds, its dot coming after the bar.
fn bang(bot: &Bot, size: f32, moving: bool) -> El {
    // A tall rounded bar over a round dot, together about two thirds of the face high.
    let (bar_w, bar_h, dot, gap) = (0.13 * size, 0.4 * size, 0.15 * size, 0.07 * size);
    let u = size;
    let tall = bar_h + gap + dot;
    let color = bot_color(bot);
    let v = seed_of(&bot.id) % VARIANTS;
    let delay = f64::from(noise(v, 13) * ALARM);
    let alarm = |dot: bool| moving.then(|| LoopSpec::sequence(Sequence::new(alarm_beats(u, dot)).repeating().delay(delay).fps(FPS)));
    let mark = moves(
        el().key("bang").pin(Some((size - bar_w.max(dot)) / 2.0), Some((size - tall) / 2.0), None, None).w(bar_w.max(dot)).h(tall).origin(0.5, 1.0),
        alarm(false),
    )
    .child(el().key("bar").pin(Some((bar_w.max(dot) - bar_w) / 2.0), Some(0.0), None, None).w(bar_w).h(bar_h).radius(bar_w / 2.0).fill(color))
    .child(moves(
        el().key("dot").pin(Some((bar_w.max(dot) - dot) / 2.0), Some(bar_h + gap), None, None).w(dot).h(dot).radius(dot / 2.0).fill(color),
        alarm(true),
    ));
    el().key("asking").w(size).h(size).child(mark)
}

/// How often the exclamation mark pops, and how long a pop lasts, in seconds.
const ALARM: f32 = 2.4;
const ALARM_POP: f32 = 0.6;

/// One pop of the exclamation mark: it springs up from its foot, a little bigger, wobbling less and less, then rests
/// until the next. For the dot, what it adds: it rises a moment after the bar and settles back last.
fn alarm_beats(u: f32, dot: bool) -> &'static [Beat] {
    beats(format!("alarm-{u}-{dot}"), || {
        const STEPS: u32 = 24;
        let mut beats: Vec<Beat> = (0..=STEPS)
            .map(|i| {
                let a = i as f32 / STEPS as f32;
                let up = (PI * a).sin();
                let b = beat(ALARM_POP * a);
                let b = if dot {
                    // Late by a fifth of the pop, so it trails the bar up and comes down after it.
                    let late = (PI * (a - 0.2).max(0.0) / 0.8).sin();
                    b.translate(0.0, 0.02 * u * (up - late))
                } else {
                    b.translate(0.0, -0.05 * u * up).scale(1.0 + 0.12 * up).rotate(0.15 * (2.0 * PI * 2.5 * a).sin() * (1.0 - a))
                };
                if i == 0 { b } else { b.easing(Easing::LINEAR) }
            })
            .collect();
        beats.push(beat(ALARM));
        beats
    })
}

/// One eye: the white pill, which its lids slide over from above and below in the colour of the face, so it narrows,
/// slants and shuts without changing its own shape. The lids wait outside the pill until a motion brings them in; they
/// are cut to the pill grown by a point all round, so a shut eye leaves no white rim at its edge.
fn eye(key: &'static str, at: (f32, f32), (w, h): (f32, f32), colors: (rune::Color, rune::Color), lids: [Option<LoopSpec>; 2]) -> El {
    let (body, white) = colors;
    let [over, under] = lids;
    let (mw, mh) = (w + 2.0 * RIM, h + 2.0 * RIM);
    let lids = el()
        .key("lids")
        .pin(Some(-RIM), Some(-RIM), None, None)
        .w(mw)
        .h(mh)
        .clip_rounded(mw / 2.0)
        // Wider than the eye, so a slanted lid still covers it edge to edge; it turns about the middle of its edge.
        .child(moves(el().key("lid").pin(Some(-mw / 2.0), Some(-h + RIM), None, None).w(2.0 * mw).h(h).fill(body).origin(0.5, 1.0), over))
        .child(moves(el().key("under").pin(Some(-mw / 2.0), Some(h + RIM), None, None).w(2.0 * mw).h(h).fill(body), under));
    el().key(key).pin(Some(at.0 - w / 2.0), Some(at.1 - h / 2.0), None, None).w(w).h(h).radius(w / 2.0).fill(white).child(lids)
}

/// How far past the pill the lids reach, in points.
const RIM: f32 = 1.0;

/// A bot's face that moves as `doing` says, or rests in its first moment for `None`, where its loops settle rather
/// than stop; a face that is an emoji is drawn still. `place` names where it is shown (one face of a bot in each),
/// for its eyes to follow the pointer from there.
pub fn lively(bot: &Bot, size: f32, doing: Option<Doing>, place: &str) -> El {
    // No face of its own is the circle, which moves as well.
    let id = match bot.avatar.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        None => "circle",
        Some(a) => match a.strip_prefix("object:") {
            // A picture has no eyes of its own to move.
            Some(id) if crate::mascots::is_one(id) => return super::avatar(bot, size),
            Some(id) => id,
            None => return super::avatar(bot, size),
        },
    };
    let (body, eyes) = face_body(id);
    let (drawn, look, shapes) = follower(format!("{place}/{}", bot.id), (eyes.x / 100.0, eyes.y / 100.0), doing);
    let seed = seed_of(&bot.id);
    let k = size / 100.0;
    let (w, h) = (eyes.w * k, eyes.h * k);
    let reach = (REACH_X * w, REACH_Y * w);
    let scale = (k, strength(size));
    let part = |p: Part| doing.map(|d| LoopSpec::sequence(part_loop(d, seed, p, scale, reach, h)));
    let white = rune::color::hex(EYES).unwrap_or(rune::Color::WHITE);
    let color = bot_color(bot);
    // About the eyes' middle, so when they grow they stay where they are.
    let looks = el().key("looks").pin(Some(0.0), Some(0.0), None, None).w(size).h(size).origin(eyes.x / 100.0, eyes.y / 100.0);
    // Glad, it looks at the person with smiling eyes; otherwise its eyes look about under their lids.
    let looks = if doing == Some(Doing::Done) {
        looks.child(icon(happy_eyes(id), size).color(white))
    } else {
        let one = |key, cx: f32, right| eye(key, (cx * k, eyes.y * k), (w, h), (color, white), [part(Part::Lid { right }), part(Part::Under)]);
        moves(looks, part(Part::Eyes)).child(one("left", eyes.x - eyes.spacing / 2.0, false)).child(one("right", eyes.x + eyes.spacing / 2.0, true))
    };
    // The eyes' own looks ride on where the pointer draws them, which eases there rather than jumping, and grow as it
    // comes close, about their middle; at work they stay on the page. The node stays either way, so its loops carry on.
    let follows = el().key("follows").pin(Some(0.0), Some(0.0), None, None).w(size).h(size).origin(eyes.x / 100.0, eyes.y / 100.0);
    let follows = if doing == Some(Doing::Working) {
        follows
    } else {
        follows.live_offset(look.smooth(Spring::new(0.35, 0.0))).live_scale(shapes.grow.smooth(MORPH))
    };
    let front = el().key("front").w(size).h(size).child(icon(body, size).color(color)).child(follows.child(looks));
    // A large face turns toward the pointer in perspective, outline and eyes together; the node stays at any size,
    // so a face keeps its loops if it is drawn larger.
    let faces = el().key("faces").w(size).h(size);
    let faces = if size >= TURN_FROM {
        faces.perspective(PERSPECTIVE * size).live_rotate_y(shapes.yaw.smooth(MORPH)).live_rotate_x(shapes.tip.smooth(MORPH))
    } else {
        faces
    };
    // It leans, rises and breathes from its base.
    moves(el().key("rocks").w(size).h(size).origin(0.5, 0.9).drawn_rect_into(&drawn), part(Part::Body)).child(faces.child(front))
}

fn moves(e: El, spec: Option<LoopSpec>) -> El {
    match spec {
        Some(spec) => e.looping(spec),
        None => e,
    }
}

/// A number from the bot's id, the same on every run, so its face keeps its own timings.
fn seed_of(id: &str) -> u32 {
    id.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
}

/// Noise in 0..1 from a seed and a counter, the same each time.
fn noise(seed: u32, n: u32) -> f32 {
    let mut h = seed ^ n.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h as f32 / 4_294_967_296.0
}

/// How many timings bots share between them: enough that a list of them moves apart, few enough to keep.
const VARIANTS: u32 = 12;

fn beat(at: f32) -> Beat {
    Beat::new(f64::from(at))
}

fn beats(key: String, make: impl FnOnce() -> Vec<Beat>) -> &'static [Beat] {
    static MADE: OnceLock<Mutex<HashMap<String, &'static [Beat]>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(key).or_insert_with(|| Box::leak(make().into_boxed_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(doing: Doing, id: &str, part: Part) -> u64 {
        (LoopSpec::sequence(part_loop(doing, seed_of(id), part, (1.0, 1.0), (10.0, 7.0), 17.0)).delay * 1e6) as u64
    }

    #[test]
    fn every_part_of_a_face_starts_at_the_same_moment() {
        for id in ["a", "b", "c"] {
            let parts = [Part::Body, Part::Eyes, Part::Lid { right: false }, Part::Lid { right: true }, Part::Under];
            let delays: std::collections::HashSet<u64> = parts.into_iter().map(|p| delay(Doing::Working, id, p)).collect();
            assert_eq!(delays.len(), 1, "its parts stay together");
        }
    }

    #[test]
    fn bots_side_by_side_do_not_move_in_step() {
        let delays: std::collections::HashSet<u64> = ["a", "b", "c", "d"].iter().map(|id| delay(Doing::Idle, id, Part::Body)).collect();
        assert!(delays.len() > 1);
    }

    #[test]
    fn the_eyes_turn_toward_the_pointer_and_never_past_a_full_look() {
        let face = [100.0, 100.0, 40.0, 40.0];
        let right = pointer_look([300.0, 116.0], face, (0.5, 0.4));
        assert!(right[0] > 0.9 && right[0] <= 1.0 && right[1].abs() < 0.01);
        let above_left = pointer_look([80.0, 60.0], face, (0.5, 0.4));
        assert!(above_left[0] < 0.0 && above_left[1] < 0.0);
        assert_eq!(pointer_look([120.0, 116.0], face, (0.5, 0.4)), [0.0, 0.0], "a pointer on the eyes is looked at");
    }

    #[test]
    fn the_exclamation_mark_pops_and_lands_where_it_started() {
        let bar = alarm_beats(40.0, false);
        assert!(bar.iter().any(|b| b.translate[1] < -1.0 && b.scale > 1.05), "it pops up");
        let (first, last) = (bar.first().unwrap(), bar.last().unwrap());
        assert_eq!((first.translate, first.scale, first.rotate), (last.translate, last.scale, last.rotate));
        assert_eq!(Sequence::new(bar).repeating().rest().translate, [0.0, 0.0], "Reduce Motion holds it still");
        let dot = alarm_beats(40.0, true);
        assert!(dot.iter().take(6).all(|b| b.translate[1] >= 0.0) && dot.iter().any(|b| b.translate[1] > 0.1), "the dot trails the bar up");
        assert_eq!(dot.last().unwrap().translate, [0.0, 0.0]);
    }

    #[test]
    fn a_face_on_the_screen_turns_to_the_pointer_and_keeps_to_its_page_while_thinking() {
        let (drawn, _, idle) = follower("test/reshape".into(), (0.5, 0.5), Some(Doing::Idle));
        drawn.set([100.0, 100.0, 96.0, 96.0]);
        follow_pointer(Some([1000.0, 148.0]));
        assert!(idle.yaw.get() > 0.0, "it turns to the pointer on its right");
        follow_pointer(Some([150.0, 150.0]));
        assert!(idle.grow.get() > 1.0, "its eyes grow with the pointer on them");
        let (_, _, thinking) = follower("test/reshape".into(), (0.5, 0.5), Some(Doing::Working));
        follow_pointer(Some([1000.0, 148.0]));
        assert_eq!((thinking.yaw.get(), thinking.grow.get()), (0.0, 1.0), "thinking, it keeps to its page");
    }
}
