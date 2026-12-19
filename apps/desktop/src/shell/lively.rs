//! A bot's face that moves, so a bot on the screen reads as someone there rather than a picture: at rest it
//! breathes, rocks a little, blinks and looks about. Thinking or running its tools, it keeps breathing as at rest
//! while its head sways slowly, its eyes skimming a page line by line, briskly, and now and then going up to one side
//! and then the other, as someone thinking does. Writing its answer, it is bent over the work, busy: a quick steady
//! bob, its eyes narrowed and darting from one thing to the next, mostly down at the work, and every so often it
//! throws itself into it, its eyes sweeping across. Waiting on the person (a question, an approval), its face gives way
//! to an exclamation mark in its colour, which jumps and shakes every couple of seconds. Where the face only names
//! the bot (a list, a picker, a card) it stays still (`shell::avatar`).
//!
//! The rhythms (a breath every 3.4 s, a rock every 5.3 s, a blink in each 4.2 s, sometimes two, eyes held about 1.9
//! s between quick moves, the bob, lean and darting eyes of writing, the exclamation mark) follow open-bot-avatar's
//! pose model, MIT License, Copyright (c)
//! 2026 Dominik Scholz: see `THIRD_PARTY_NOTICES.md`. Its faces are turned in 3D; these are flat, so a turn shows
//! as the eyes moving across the face.
//!
//! Just done with its work, it is glad for a few seconds: its eyes smile as arcs and it hops, swaying side to side,
//! as the same model's happy mood does at rest.
//!
//! The eyes also turn to the pointer wherever it is in the window, as the person moves it, the way a face in the
//! room would; the look reaches about three quarters a face's width away and saturates softly further out. Thinking,
//! it keeps its eyes on its page instead: a face that turned to the pointer mid-line would read as not working.
//!
//! The eyes change shape too, and a large face turns toward the pointer in perspective (`shape`): what it is doing
//! sets how open they are, and where the pointer is narrows the eye turned away, opens or lowers the lids, and makes
//! them bigger as it comes close. Those spring to each new shape rather than loop, so they move only on a change.
//!
//! All of it is Rune loops, which the render thread plays without the app drawing anything again. Each bot gets
//! its own timings from its id, so a list of bots does not move in step; Reduce Motion holds every loop still on
//! its first pose, which is the face at rest.

mod shape;

use super::{EYES, bot_color, face_body, happy_eyes};
use protocol::Bot;
use rune::{Beat, Cycle, Easing, El, Live, LoopSpec, Sequence, Spring, el, icon};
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

/// How often the loops are sampled: the moves are slow and small, so this is smooth and keeps the window's frame
/// rate down while bots are on the screen.
const FPS: f32 = 30.0;

/// How far the eyes go from the middle of the face when they look about on their own, in the face's 100 by 100 box.
const LOOK_X: f32 = 4.0;
const LOOK_Y: f32 = 3.0;

/// How far the eyes go to follow the pointer at a full look, in the same box: on top of their own looks, and still
/// inside every face's outline.
const FOLLOW_X: f32 = 6.0;
const FOLLOW_Y: f32 = 4.5;

/// The least distance, in points, over which a face's look reaches about three quarters, so a small face in a list
/// still turns for a pointer right beside it.
const REACH: f32 = 56.0;

/// The least size, in points, of a face that turns toward the pointer in perspective: a turned face draws in a layer of
/// its own, which is worth it for a face that stands alone (the panel's, an empty chat's), not for each in a list or a
/// grid of tiles, where the eyes' shapes show the turn.
const TURN_FROM: f32 = 72.0;

/// How far from a turning face the eye is, as a share of its size: near enough for the far side to shrink visibly.
const PERSPECTIVE: f32 = 2.5;

/// How the eyes' shape and the face's turn ease to a new one: quick, with a little give, as something soft settles.
const MORPH: Spring = Spring::new(0.4, 0.2);

/// A face on the screen that follows the pointer: where it was last drawn, where in it the eyes are (0 to 1), and
/// where they look now; what it is doing and where the pointer was last, for the eyes' shape; and that shape.
struct Follower {
    drawn: Live<[f32; 4]>,
    eyes: (f32, f32),
    look: Live<[f32; 2]>,
    doing: Option<Doing>,
    pointer: ([f32; 2], f32),
    shape: Shapes,
}

/// The live parts of a face's shape: each eye's width and height (left, then right) as shares of its pill, and the
/// face's turn as Rune takes it: about the vertical axis, positive to the right, and about the horizontal one, positive
/// tipping the top away, which is looking up.
#[derive(Clone)]
struct Shapes {
    eyes: [Live<f32>; 4],
    yaw: Live<f32>,
    tip: Live<f32>,
}

impl Shapes {
    fn new() -> Self {
        Self { eyes: std::array::from_fn(|_| Live::new(1.0)), yaw: Live::new(0.0), tip: Live::new(0.0) }
    }

    fn set(&self, s: shape::Shape) {
        let [lw, lh, rw, rh] = &self.eyes;
        lw.set(s.left.w);
        lh.set(s.left.h);
        rw.set(s.right.w);
        rh.set(s.right.h);
        self.yaw.set(s.yaw);
        self.tip.set(-s.pitch);
    }
}

impl Follower {
    /// Sets the eyes' shape and the turn for what the face is doing and where the pointer was last.
    fn reshape(&self) {
        let (look, near) = self.pointer;
        self.shape.set(shape::shape(self.doing, look, near));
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

/// The follower for the face at `place`, made the first time it is drawn, its eyes shaped for `doing`.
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
/// face, jumping with a shake every [`ALARM`] seconds, the dot lagging the bar so the mark stretches as it jumps.
fn bang(bot: &Bot, size: f32, moving: bool) -> El {
    // The mark is sized from the face's smaller side, about 70 of its 100.
    let u = 0.7 * size;
    let (bar_w, bar_h, dot, gap) = (0.21 * u, 0.5 * u, 0.23 * u, 0.1 * u);
    let tall = bar_h + gap + dot;
    let color = bot_color(bot);
    let v = seed_of(&bot.id) % VARIANTS;
    let delay = f64::from(noise(v, 13) * ALARM);
    let alarm = |lag: f32| moving.then(|| LoopSpec::sequence(Sequence::new(alarm_beats(u, lag)).repeating().delay(delay).fps(FPS)));
    let mark = moves(
        el().key("bang").pin(Some((size - bar_w.max(dot)) / 2.0), Some((size - tall) / 2.0), None, None).w(bar_w.max(dot)).h(tall).origin(0.5, 0.5),
        alarm(0.0),
    )
    .child(el().key("bar").pin(Some((bar_w.max(dot) - bar_w) / 2.0), Some(0.0), None, None).w(bar_w).h(bar_h).radius(bar_w / 2.0).fill(color))
    .child(moves(
        el().key("dot").pin(Some((bar_w.max(dot) - dot) / 2.0), Some(bar_h + gap), None, None).w(dot).h(dot).radius(dot / 2.0).fill(color),
        alarm(1.0),
    ));
    el().key("asking").w(size).h(size).child(mark)
}

/// How often the exclamation mark jumps, and for how much of that it is in the air, in seconds.
const ALARM: f32 = 2.6;
const ALARM_JUMP: f32 = 0.3 * ALARM;

/// One jump of the exclamation mark: up and back with a shake that dies away as it lands, then still until the next.
/// `lag` 0 is the whole mark; 1 is what its dot adds, coming down 0.55 of the lift so it trails the bar.
fn alarm_beats(u: f32, lag: f32) -> &'static [Beat] {
    beats(format!("alarm-{u}-{lag}"), || {
        const STEPS: u32 = 16;
        let mut beats: Vec<Beat> = (0..=STEPS)
            .map(|i| {
                let a = i as f32 / STEPS as f32;
                let jump = (PI * a).sin().max(0.0);
                let lift = -0.09 * u * jump;
                let b = beat(ALARM_JUMP * a);
                let b = if lag == 0.0 { b.translate(0.0, lift).rotate(0.2 * (2.0 * PI * 3.0 * a).sin() * (1.0 - a)) } else { b.translate(0.0, -0.55 * lift) };
                if i == 0 { b } else { b.easing(Easing::LINEAR) }
            })
            .collect();
        beats.push(beat(ALARM));
        beats
    })
}

/// A bot's face that moves as `doing` says, or rests in its first pose for `None`, where its loops settle rather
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
    let eye_color = rune::color::hex(EYES).unwrap_or(rune::Color::WHITE);
    // Each eye's width and height spring to the shape `shape` gives it; the shut bar keeps to the width.
    let eye = |key: &'static str, cx: f32, [ew, eh]: [&Live<f32>; 2]| {
        let (w, h) = (eyes.w * k, eyes.h * k);
        let lid = w * 0.75;
        el().key(key)
            .pin(Some(cx * k - w / 2.0), Some(eyes.y * k - h / 2.0), None, None)
            .w(w)
            .h(h)
            // Shut: a short bar across the middle, under the open eye, which fades for a moment to show it.
            .child(
                el().key("shut")
                    .pin(Some(0.0), Some((h - lid) / 2.0), None, None)
                    .w(w)
                    .h(lid)
                    .radius(lid / 2.0)
                    .fill(eye_color)
                    .live_w_frac(ew.smooth(MORPH)),
            )
            .child(moves(
                el().key("open")
                    .w(w)
                    .h(h)
                    .radius(w / 2.0)
                    .fill(eye_color)
                    .live_w_frac(ew.smooth(MORPH))
                    .live_h_frac(eh.smooth(MORPH)),
                doing.map(|d| LoopSpec::cycle(blink(seed, d))),
            ))
    };
    // About the eyes' middle, so when they grow or shrink they stay where they are.
    let looks = el().key("looks").pin(Some(0.0), Some(0.0), None, None).w(size).h(size).origin(eyes.x / 100.0, eyes.y / 100.0);
    // Glad, it looks at the person with smiling eyes and does not blink; otherwise its eyes look about and blink.
    let looks = if doing == Some(Doing::Done) {
        looks.child(icon(happy_eyes(id), size).color(eye_color))
    } else {
        moves(looks, doing.map(|d| LoopSpec::sequence(gaze(seed, d, k))))
            .child(eye("left", eyes.x - eyes.spacing / 2.0, [&shapes.eyes[0], &shapes.eyes[1]]))
            .child(eye("right", eyes.x + eyes.spacing / 2.0, [&shapes.eyes[2], &shapes.eyes[3]]))
    };
    // Thinking, the head sways as it turns; writing, it throws itself into the work now and then. The eyes, on the
    // front of the head, go further than the outline does.
    let sways = |eyes: bool| match doing {
        Some(Doing::Working) => Some(LoopSpec::sequence(sway(k, if eyes { SWAY_EYES } else { SWAY_BODY }))),
        Some(Doing::Writing) => Some(LoopSpec::sequence(throw(seed, k, eyes))),
        _ => None,
    };
    let follows = el().key("follows").pin(Some(0.0), Some(0.0), None, None).w(size).h(size);
    // The eyes' own looks ride on where the pointer draws them, which eases there rather than jumping; at work they
    // stay on the page. The node stays either way, so its loops carry on.
    let follows = if doing == Some(Doing::Working) { follows } else { follows.live_offset(look.smooth(Spring::new(0.35, 0.0))) };
    let breathes = moves(
        el().key("breathes").w(size).h(size).origin(0.5, 1.0),
        doing.map(|d| LoopSpec::sequence(breath(seed, d, k))),
    )
    .child(
        moves(el().key("sways").w(size).h(size).origin(0.5, 0.9), sways(false))
            .child(icon(body, size).color(bot_color(bot)))
            .child(follows.child(moves(el().key("turns").w(size).h(size), sways(true)).child(looks))),
    );
    // A large face turns toward the pointer in perspective, outline and eyes together; the node stays at any size,
    // so a face keeps its loops if it is drawn larger.
    let faces = el().key("faces").w(size).h(size);
    let faces = if size >= TURN_FROM {
        faces.perspective(PERSPECTIVE * size).live_rotate_y(shapes.yaw.smooth(MORPH)).live_rotate_x(shapes.tip.smooth(MORPH))
    } else {
        faces
    };
    let breathes = faces.child(breathes);
    moves(
        el().key("rocks").w(size).h(size).origin(0.5, 0.9).drawn_rect_into(&drawn),
        doing.map(|d| LoopSpec::sequence(rock(seed, d))),
    )
    .child(breathes)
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

/// Rocks from side to side on its base; writing, it leans over to one side and rocks quickly there. Thinking, it rocks as at rest:
/// its sway (`sway`) shows the work.
fn rock(seed: u32, doing: Doing) -> Sequence {
    let v = seed % VARIANTS;
    let (period, lean, swing) = match doing {
        Doing::Idle | Doing::Working | Doing::Asking => (5.3 * (1.0 + 0.15 * noise(v, 2)), 0.0, 1.6),
        // Bent over the work, a quick steady rock with each bob.
        Doing::Writing => (0.7, 3.0, 0.6),
        // Glad: sways side to side once every two hops.
        Doing::Done => (2.0 * HOP, 0.0, 4.5),
    };
    let beats = beats(format!("rock-{doing:?}-{v}"), || {
        let deg = |d: f32| d * PI / 180.0;
        vec![
            beat(0.0).rotate(deg(lean)),
            beat(period * 0.25).rotate(deg(lean + swing)),
            beat(period * 0.75).rotate(deg(lean - swing)),
            beat(period).rotate(deg(lean)),
        ]
    });
    Sequence::new(beats).repeating().delay(f64::from(noise(v, 3) * period)).fps(FPS)
}

/// How long one hop of a glad bot takes, up and down, in seconds.
const HOP: f32 = 0.92;

/// Rises a little and fills out as it breathes in, from its base; writing, a quick small bob that squashes it a little.
/// Glad, it hops.
fn breath(seed: u32, doing: Doing, k: f32) -> Sequence {
    let v = seed % VARIANTS;
    if doing == Doing::Done {
        let beats = beats(format!("hop-{k}"), || {
            vec![
                beat(0.0),
                beat(HOP * 0.5).translate(0.0, -3.2 * k).easing(Easing::EASE_OUT),
                beat(HOP).easing(Easing::EASE_IN),
            ]
        });
        return Sequence::new(beats).repeating().fps(FPS);
    }
    let writing = doing == Doing::Writing;
    let (period, lift, swell) = if writing { (0.7, 0.3, -0.008) } else { (3.4 * (1.0 + 0.12 * noise(v, 4)), 1.2, 0.014) };
    let beats = beats(format!("breath-{writing}-{v}-{k}"), || {
        vec![beat(0.0), beat(period * 0.5).translate(0.0, -lift * k).scale(1.0 + swell), beat(period)]
    });
    Sequence::new(beats).repeating().delay(f64::from(noise(v, 5) * period)).fps(FPS)
}

/// Where the eyes look, as (right, down) from -1 to 1, each held for a while.
fn gaze(seed: u32, doing: Doing, k: f32) -> Sequence {
    let v = seed % VARIANTS;
    let beats = beats(format!("gaze-{doing:?}-{v}-{k}"), || {
        let at = |(x, y): (f32, f32)| (x * LOOK_X * k, y * LOOK_Y * k);
        // Thinking, the eyes open a little looking up to think and narrow a little reading down the page.
        let size = |(_, y): (f32, f32)| if doing == Doing::Working { 1.0 - if y < 0.0 { THINK_UP } else { THINK_DOWN } * y } else { 1.0 };
        let spots = match doing {
            Doing::Idle => resting_looks(v),
            Doing::Working | Doing::Done => working_looks(v),
            Doing::Writing => darting_looks(v),
            // Its face has given way to the exclamation mark (`bang`); this is the face it comes back to.
            Doing::Asking => resting_looks(v),
        };
        // Each loop starts where its last look ends, so it closes without a jump.
        let (mut from, mut t) = (spots.last().map_or((0.0, 0.0), |s| s.at), 0.0);
        let start = at(from);
        let mut beats = vec![beat(0.0).translate(start.0, start.1).scale(size(from))];
        for spot in spots {
            let (x, y) = at(spot.at);
            t += match doing {
                Doing::Idle | Doing::Asking => 0.16,
                Doing::Writing => 0.12,
                Doing::Working | Doing::Done => saccade(from, spot.at),
            };
            beats.push(beat(t).translate(x, y).scale(size(spot.at)).easing(Easing::EASE_OUT));
            if spot.held > 0.0 {
                t += spot.held;
                beats.push(beat(t).translate(x, y).scale(size(spot.at)));
            }
            from = spot.at;
        }
        beats
    });
    Sequence::new(beats).repeating().fps(FPS)
}

/// How much bigger the eyes are looking right up while thinking, and how much smaller reading right down.
const THINK_UP: f32 = 0.08;
const THINK_DOWN: f32 = 0.05;

/// A look: where the eyes go, as (right, down) from -1 to 1, and for how long they stay once there, in seconds.
#[derive(Clone, Copy, Debug)]
struct Look {
    at: (f32, f32),
    held: f32,
}

/// At rest: mostly at the person, now and then away for a moment, ending at the person.
fn resting_looks(v: u32) -> Vec<Look> {
    (0..7u32)
        .map(|i| {
            // About 1.9 s from one move to the next, the move's 0.16 s included.
            let held = 1.9 * (0.7 + 0.6 * noise(v, 100 + i)) - 0.16;
            if i == 6 || noise(v, 1000 + i * 3) < 0.4 {
                return Look { at: (0.0, 0.0), held };
            }
            let x = (noise(v, 1001 + i * 3) * 2.0 - 1.0) * 0.7;
            let y = (noise(v, 1002 + i * 3) * 2.0 - 1.0) * 0.45;
            Look { at: (x, y), held }
        })
        .collect()
}

/// One line of a page, from left to right and back, a little lower on the way back.
const LINE: [(f32, f32); 7] = [(-0.8, 0.5), (-0.3, 0.5), (0.3, 0.5), (0.8, 0.5), (0.4, 0.65), (-0.2, 0.65), (-0.7, 0.65)];

/// At work: up to one side to think, over the page twice, up to the other side, over the page once more. The page
/// is skimmed, a word held for a fifth of a second or so: held longer, the eyes read as stuck rather than reading.
/// The loop passes the middle on its way round without stopping there, so Reduce Motion holds the face looking
/// ahead.
fn working_looks(v: u32) -> Vec<Look> {
    let mut n = 200;
    let mut line = |looks: &mut Vec<Look>| {
        for at in LINE {
            looks.push(Look { at, held: 0.12 + 0.12 * noise(v, n) });
            n += 1;
        }
    };
    let mut looks = vec![Look { at: (0.75, -0.8), held: 0.8 + 0.7 * noise(v, 7) }];
    line(&mut looks);
    line(&mut looks);
    looks.push(Look { at: (-0.75, -0.8), held: 0.7 + 0.6 * noise(v, 11) });
    line(&mut looks);
    looks.push(Look { at: (0.0, 0.0), held: 0.0 });
    looks
}

/// Writing: from one thing to the next every 0.62 s, the move's 0.12 s included, mostly down at the work. The loop ends
/// a little down and to the right, which Reduce Motion holds: on its work rather than at the person.
fn darting_looks(v: u32) -> Vec<Look> {
    let mut looks: Vec<Look> = (0..11u32)
        .map(|i| Look { at: ((noise(v, 2001 + i * 3) * 2.0 - 1.0) * 0.8, 0.1 + noise(v, 2002 + i * 3) * 0.5), held: 0.5 })
        .collect();
    looks.push(Look { at: (0.15, 0.3), held: 0.5 });
    looks
}

/// How long a quick move of the eyes takes, in seconds: a longer jump takes a little longer, as an eye's does.
fn saccade(from: (f32, f32), to: (f32, f32)) -> f32 {
    0.06 + 0.04 * (to.0 - from.0).hypot(to.1 - from.1)
}

/// How far a working face sways each way (right, down), in its 100 by 100 box: its outline, and its eyes on top of
/// that, as a head turning shows its front more than its sides.
const SWAY_BODY: (f32, f32) = (0.8, 0.4);
const SWAY_EYES: (f32, f32) = (3.0, 1.5);

/// How often a writing face throws itself into the work, how long that takes, and when the first comes.
const THROW_GAP: f32 = 7.5;
const THROW_TURN: f32 = 1.5;
const THROW_FIRST: f32 = 1.2;

/// A writing face throwing itself into the work, once in each [`THROW_GAP`]: a turn that eases in like a spring
/// settling, the head leaning into it and rising, the eyes (`eyes`) sweeping across with it; still between turns.
fn throw(seed: u32, k: f32, eyes: bool) -> Sequence {
    let v = seed % VARIANTS;
    let beats = beats(format!("throw-{k}-{eyes}"), || {
        const STEPS: u32 = 15;
        let mut beats = vec![beat(0.0)];
        for i in 1..=STEPS {
            let into = THROW_TURN * i as f32 / STEPS as f32;
            let e = 6.2 * into;
            let turn = 2.0 * PI * (1.0 - (1.0 + e) * (-e).exp());
            let swell = (turn / 2.0).sin();
            let b = beat(into).easing(Easing::LINEAR);
            beats.push(if eyes {
                b.translate(-0.85 * turn.sin() * LOOK_X * k, -0.3 * swell * LOOK_Y * k)
            } else {
                b.translate(0.0, -1.2 * swell * k).rotate(3.0 * swell * PI / 180.0)
            });
        }
        // Back where it was before the next.
        beats.push(beat(THROW_TURN + 0.1).easing(Easing::EASE_OUT));
        beats.push(beat(THROW_GAP));
        beats
    });
    Sequence::new(beats).repeating().delay(f64::from(THROW_FIRST * (1.0 + noise(v, 41)))).fps(FPS)
}

/// One slow sway of a working head, a turn from side to side with two nods in it, starting and ending in the
/// middle. Every working face sways in step.
fn sway(k: f32, (x, y): (f32, f32)) -> Sequence {
    const PERIOD: f32 = 5.6;
    const STEPS: u32 = 24;
    let beats = beats(format!("sway-{k}-{x}-{y}"), || {
        (0..=STEPS)
            .map(|i| {
                let a = 2.0 * PI * i as f32 / STEPS as f32;
                let b = beat(PERIOD * i as f32 / STEPS as f32).translate(x * k * a.sin(), y * k * (2.0 * a).sin());
                if i == 0 { b } else { b.easing(Easing::LINEAR) }
            })
            .collect()
    });
    Sequence::new(beats).repeating().fps(FPS)
}

/// The open eye's opacity: a blink in each few seconds, at a point of its own, sometimes two close together.
fn blink(seed: u32, doing: Doing) -> Cycle {
    let v = seed % VARIANTS;
    let period = match doing {
        Doing::Idle => 4.2,
        Doing::Working | Doing::Done => 4.0,
        Doing::Writing => 4.2 / 1.3,
        Doing::Asking => 3.0,
    } * (1.0 + 0.25 * noise(v, 8));
    let twice = noise(v, 9) > 0.7;
    let stops = kept_stops(format!("blink-{doing:?}-{v}"), || {
        // A blink shuts in about a tenth of a second and opens in another.
        let shut = 0.09 / period;
        let one = |at: f32| [(at, 1.0), (at + shut, 0.0), (at + 2.0 * shut, 1.0)];
        let mut stops = vec![(0.0, 1.0)];
        stops.extend(one(0.5));
        if twice {
            stops.extend(one(0.5 + 0.34 / period));
        }
        stops.push((1.0, 1.0));
        stops
    });
    Cycle { period, phase: noise(v, 10), stops, still: 1.0, fps: FPS }
}

fn beat(at: f32) -> Beat {
    Beat::new(f64::from(at))
}

fn beats(key: String, make: impl FnOnce() -> Vec<Beat>) -> &'static [Beat] {
    static MADE: OnceLock<Mutex<HashMap<String, &'static [Beat]>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(key).or_insert_with(|| Box::leak(make().into_boxed_slice()))
}

/// A blink's (loop fraction, opacity) stops.
type Stops = &'static [(f32, f32)];

fn kept_stops(key: String, make: impl FnOnce() -> Vec<(f32, f32)>) -> Stops {
    static MADE: OnceLock<Mutex<HashMap<String, Stops>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(key).or_insert_with(|| Box::leak(make().into_boxed_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resting_face_looks_at_the_person_and_its_loops_start_at_rest() {
        for seed in 0..VARIANTS {
            let gaze = gaze(seed, Doing::Idle, 1.0);
            assert_eq!(gaze.rest().translate, [0.0, 0.0], "Reduce Motion holds the first pose, so it must face ahead");
            let rock = rock(seed, Doing::Idle);
            assert_eq!(rock.rest().rotate, 0.0);
        }
    }

    #[test]
    fn the_eyes_go_somewhere_and_come_back_where_the_loop_starts() {
        let _ = gaze(3, Doing::Working, 1.0);
        let all = super::beats(format!("gaze-{:?}-{}-{}", Doing::Working, 3, 1.0f32), Vec::new);
        assert!(all.iter().any(|b| b.translate != all[0].translate), "the eyes move");
        assert_eq!(all.first().unwrap().translate, all.last().unwrap().translate, "the loop closes");
        assert!(all.windows(2).all(|w| w[0].at <= w[1].at), "beats are in time order");
    }

    #[test]
    fn a_blink_shuts_the_eye_and_opens_it_again() {
        for doing in [Doing::Idle, Doing::Working, Doing::Writing, Doing::Asking] {
            let b = blink(5, doing);
            assert!(b.stops.iter().any(|&(_, o)| o == 0.0));
            assert_eq!(b.stops.last().unwrap().1, 1.0);
            assert!(b.stops.windows(2).all(|w| w[0].0 <= w[1].0) && b.stops.last().unwrap().0 <= 1.0);
        }
    }

    #[test]
    fn bots_side_by_side_do_not_move_in_step() {
        let periods: std::collections::HashSet<u32> =
            ["a", "b", "c", "d"].iter().map(|id| (blink(seed_of(id), Doing::Idle).period * 1000.0) as u32).collect();
        assert!(periods.len() > 1);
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
    fn a_glad_face_hops_up_and_lands_where_it_started() {
        let hop = breath(1, Doing::Done, 1.0);
        let all = super::beats(format!("hop-{}", 1.0f32), Vec::new);
        assert!(all.iter().any(|b| b.translate[1] < -3.0), "it leaves the ground");
        assert_eq!(all.first().unwrap().translate, all.last().unwrap().translate);
        assert_eq!(hop.rest().translate, [0.0, 0.0], "Reduce Motion holds it on the ground");
    }

    #[test]
    fn at_work_the_face_stands_upright_and_rests_looking_ahead() {
        for seed in 0..VARIANTS {
            assert_eq!(rock(seed, Doing::Working).rest().rotate, 0.0, "a sway shows the work, not a lean");
            assert_eq!(gaze(seed, Doing::Working, 1.0).rest().translate, [0.0, 0.0], "Reduce Motion holds it facing ahead");
        }
        assert_eq!(sway(1.0, SWAY_EYES).rest().translate, [0.0, 0.0]);
    }

    #[test]
    fn writing_bends_over_the_work_and_rests_with_its_eyes_on_it() {
        for seed in 0..VARIANTS {
            assert!(rock(seed, Doing::Writing).rest().rotate > 0.0, "writing, it leans over");
            assert!(gaze(seed, Doing::Writing, 1.0).rest().translate[1] > 0.0, "Reduce Motion holds its eyes down on the work");
            let looks = darting_looks(seed);
            assert!(looks.iter().all(|l| l.at.0.abs() <= 0.8 && (0.1..=0.6).contains(&l.at.1)), "mostly down at the work");
            assert_eq!(throw(seed, 1.0, false).rest().translate, [0.0, 0.0], "still between turns");
        }
        let _ = throw(0, 1.0, true);
        let all = super::beats(format!("throw-{}-{}", 1.0f32, true), Vec::new);
        assert!(all.windows(2).all(|w| w[0].at < w[1].at));
        assert!(all.iter().any(|b| b.translate[0].abs() > 2.0), "the eyes sweep across");
    }

    #[test]
    fn the_exclamation_mark_jumps_and_lands_where_it_started() {
        let all = alarm_beats(20.0, 0.0);
        assert!(all.iter().any(|b| b.translate[1] < -1.5), "it jumps");
        assert_eq!(all.first().unwrap().translate, all.last().unwrap().translate);
        assert_eq!(Sequence::new(all).repeating().rest().translate, [0.0, 0.0], "Reduce Motion holds it still");
        assert!(alarm_beats(20.0, 1.0).iter().all(|b| b.translate[1] >= 0.0), "the dot trails the bar");
    }

    #[test]
    fn at_work_the_eyes_go_up_to_both_sides_and_skim_the_page() {
        for v in 0..VARIANTS {
            let looks = working_looks(v);
            assert!(looks.iter().any(|l| l.at.0 > 0.5 && l.at.1 < -0.5 && l.held >= 0.8), "up to the right, held a while");
            assert!(looks.iter().any(|l| l.at.0 < -0.5 && l.at.1 < -0.5 && l.held >= 0.7), "up to the left, held a while");
            let reading: Vec<_> = looks.iter().filter(|l| l.at.1 > 0.0).collect();
            assert_eq!(reading.len(), 3 * LINE.len(), "three passes over the page");
            assert!(reading.iter().all(|l| (0.12..=0.24).contains(&l.held)), "each word held only briefly");
            let _ = gaze(v, Doing::Working, 0.28);
            let all = super::beats(format!("gaze-{:?}-{v}-{}", Doing::Working, 0.28f32), Vec::new);
            assert!(all.windows(2).all(|w| w[0].at < w[1].at), "beats are in time order");
            assert_eq!(all.first().unwrap().translate, all.last().unwrap().translate, "the loop closes");
        }
    }

    #[test]
    fn thinking_the_eyes_grow_looking_up_and_shrink_reading_and_rest_at_their_size() {
        for v in 0..VARIANTS {
            let rest = gaze(v, Doing::Working, 1.0).rest();
            assert_eq!(rest.scale, 1.0, "Reduce Motion holds them at their own size");
            let all = super::beats(format!("gaze-{:?}-{v}-{}", Doing::Working, 1.0f32), Vec::new);
            assert!(all.iter().any(|b| b.translate[1] < 0.0 && b.scale > 1.0), "bigger looking up");
            assert!(all.iter().any(|b| b.translate[1] > 0.0 && b.scale < 1.0), "smaller reading");
            assert_eq!(all.first().unwrap().scale, all.last().unwrap().scale, "the loop closes");
        }
        let _ = gaze(0, Doing::Idle, 1.0);
        let idle = super::beats(format!("gaze-{:?}-{}-{}", Doing::Idle, 0, 1.0f32), Vec::new);
        assert!(idle.iter().all(|b| b.scale == 1.0), "at rest the eyes keep their size");
    }

    #[test]
    fn a_face_on_the_screen_turns_to_the_pointer_and_reshapes_when_its_state_changes() {
        let (drawn, _, idle) = follower("test/reshape".into(), (0.5, 0.5), Some(Doing::Idle));
        drawn.set([100.0, 100.0, 96.0, 96.0]);
        assert_eq!(idle.eyes[3].get(), 1.0);
        follow_pointer(Some([1000.0, 148.0]));
        assert!(idle.yaw.get() > 0.0, "it turns to the pointer on its right");
        assert!(idle.eyes[2].get() < idle.eyes[0].get(), "its right eye, turned away, narrows");
        let (_, _, thinking) = follower("test/reshape".into(), (0.5, 0.5), Some(Doing::Working));
        assert!(thinking.eyes[3].get() < 1.0, "the same face's lids come down");
        follow_pointer(Some([1000.0, 148.0]));
        assert_eq!((thinking.yaw.get(), thinking.eyes[2].get()), (0.0, 1.0), "thinking, it keeps to its page");
    }
}
