//! A bot's face that moves, so a bot on the screen reads as someone there rather than a picture: at rest it
//! breathes, rocks a little, blinks and looks about; at work it leans in, its eyes going over a page line by line
//! and now and then up to one side. Where the face only names the bot (a list, a picker, a card) it stays still
//! (`shell::avatar`).
//!
//! The rhythms (a breath every 3.4 s, a rock every 5.3 s, a blink in each 4.2 s, sometimes two, eyes held about 1.9
//! s between quick moves, a lean while working) follow open-bot-avatar's pose model, MIT License, Copyright (c)
//! 2026 Dominik Scholz: see `THIRD_PARTY_NOTICES.md`. Its faces are turned in 3D; these are flat, so a turn shows
//! as the eyes moving across the face.
//!
//! Just done with its work, it is glad for a few seconds: its eyes smile as arcs and it hops, swaying side to side,
//! as the same model's happy mood does at rest.
//!
//! The eyes also turn to the pointer wherever it is in the window, as the person moves it, the way a face in the
//! room would; the look reaches about three quarters a face's width away and saturates softly further out.
//!
//! All of it is Rune loops, which the render thread plays without the app drawing anything again. Each bot gets
//! its own timings from its id, so a list of bots does not move in step; Reduce Motion holds every loop still on
//! its first pose, which is the face at rest.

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
    /// A turn is running: it thinks, runs its tools and writes.
    Working,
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

/// A face on the screen that follows the pointer: where it was last drawn, where in it the eyes are (0 to 1), and
/// where they look now.
struct Follower {
    drawn: Live<[f32; 4]>,
    eyes: (f32, f32),
    look: Live<[f32; 2]>,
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
        for f in all.borrow().values() {
            let [x, y, w, h] = f.drawn.get();
            f.look.set(match at {
                Some(at) if w > 0.0 => {
                    let [lx, ly] = pointer_look(at, [x, y, w, h], f.eyes);
                    let k = w / 100.0;
                    [lx * FOLLOW_X * k, ly * FOLLOW_Y * k]
                }
                _ => [0.0, 0.0],
            });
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

/// The follower for the face at `place`, made the first time it is drawn.
fn follower(place: String, eyes: (f32, f32)) -> (Live<[f32; 4]>, Live<[f32; 2]>) {
    FOLLOWERS.with(|all| {
        let mut all = all.borrow_mut();
        let f = all.entry(place).or_insert_with(|| Follower {
            drawn: Live::new([0.0; 4]),
            eyes,
            look: Live::new([0.0; 2]),
        });
        f.eyes = eyes;
        (f.drawn.clone(), f.look.clone())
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
    let (drawn, look) = follower(format!("{place}/{}", bot.id), (eyes.x / 100.0, eyes.y / 100.0));
    let seed = seed_of(&bot.id);
    let k = size / 100.0;
    let eye_color = rune::color::hex(EYES).unwrap_or(rune::Color::WHITE);
    let eye = |key: &'static str, cx: f32| {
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
                    .fill(eye_color),
            )
            .child(moves(
                el().key("open").w(w).h(h).radius(w / 2.0).fill(eye_color),
                doing.map(|d| LoopSpec::cycle(blink(seed, d))),
            ))
    };
    let looks = el().key("looks").pin(Some(0.0), Some(0.0), None, None).w(size).h(size);
    // Glad, it looks at the person with smiling eyes and does not blink; otherwise its eyes look about and blink.
    let looks = if doing == Some(Doing::Done) {
        looks.child(icon(happy_eyes(id), size).color(eye_color))
    } else {
        moves(looks, doing.map(|d| LoopSpec::sequence(gaze(seed, d, k))))
            .child(eye("left", eyes.x - eyes.spacing / 2.0))
            .child(eye("right", eyes.x + eyes.spacing / 2.0))
    };
    let breathes = moves(
        el().key("breathes").w(size).h(size).origin(0.5, 1.0),
        doing.map(|d| LoopSpec::sequence(breath(seed, d, k))),
    )
    .child(icon(body, size).color(bot_color(bot)))
    // The eyes' own looks ride on where the pointer draws them, which eases there rather than jumping.
    .child(
        el().key("follows")
            .pin(Some(0.0), Some(0.0), None, None)
            .w(size)
            .h(size)
            .live_offset(look.smooth(Spring::new(0.35, 0.0)))
            .child(looks),
    );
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

/// Rocks from side to side on its base; while working it leans in to one side and rocks there.
fn rock(seed: u32, doing: Doing) -> Sequence {
    let v = seed % VARIANTS;
    let (period, lean, swing) = match doing {
        Doing::Idle => (5.3 * (1.0 + 0.15 * noise(v, 2)), 0.0, 1.6),
        Doing::Working => (4.1 * (1.0 + 0.15 * noise(v, 2)), -4.0, 1.4),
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

/// Rises a little and fills out as it breathes in, from its base; at work, a quicker, smaller bob. Glad, it hops.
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
    let (period, lift, swell) = match doing {
        Doing::Idle => (3.4 * (1.0 + 0.12 * noise(v, 4)), 1.2, 0.014),
        Doing::Working | Doing::Done => (1.4, 0.8, 0.008),
    };
    let beats = beats(format!("breath-{doing:?}-{v}-{k}"), || {
        vec![beat(0.0), beat(period * 0.5).translate(0.0, -lift * k).scale(1.0 + swell), beat(period)]
    });
    Sequence::new(beats).repeating().delay(f64::from(noise(v, 5) * period)).fps(FPS)
}

/// Where the eyes look, as (right, down) from -1 to 1, each held for a while.
fn gaze(seed: u32, doing: Doing, k: f32) -> Sequence {
    let v = seed % VARIANTS;
    let beats = beats(format!("gaze-{doing:?}-{v}-{k}"), || {
        // (where, held for seconds), the last one where the loop starts again.
        let spots: Vec<((f32, f32), f32)> = match doing {
            // Mostly at the person, now and then away for a moment.
            Doing::Idle => (0..7u32)
                .map(|i| {
                    let held = 1.9 * (0.7 + 0.6 * noise(v, 100 + i));
                    if i == 6 || noise(v, 1000 + i * 3) < 0.4 {
                        return ((0.0, 0.0), held);
                    }
                    let x = (noise(v, 1001 + i * 3) * 2.0 - 1.0) * 0.7;
                    let y = (noise(v, 1002 + i * 3) * 2.0 - 1.0) * 0.45;
                    ((x, y), held)
                })
                .collect(),
            // Up to one side to think, then over the page a line at a time, a little lower each line.
            Doing::Working | Doing::Done => {
                const LINE: [(f32, f32); 7] =
                    [(-0.8, 0.5), (-0.3, 0.5), (0.3, 0.5), (0.8, 0.5), (0.4, 0.65), (-0.2, 0.65), (-0.7, 0.65)];
                let mut spots = vec![((0.75, -0.8), 1.2 + 0.4 * noise(v, 7))];
                for (i, spot) in LINE.iter().chain(LINE.iter()).enumerate() {
                    spots.push((*spot, 0.42 + 0.2 * noise(v, 200 + i as u32)));
                }
                spots.push(((0.0, 0.1), 0.6));
                spots
            }
        };
        let quick = match doing {
            Doing::Idle => 0.16,
            Doing::Working | Doing::Done => 0.12,
        };
        let at = |(x, y): (f32, f32)| (x * LOOK_X * k, y * LOOK_Y * k);
        // The list always holds the first spot; with none the look stays centred.
        let last = spots.last().map_or((0.0, 0.0), |spot| at(spot.0));
        let mut beats = vec![beat(0.0).translate(last.0, last.1)];
        let mut t = 0.0;
        for (spot, held) in spots {
            let (x, y) = at(spot);
            beats.push(beat(t + quick).translate(x, y).easing(Easing::EASE_OUT));
            t += held;
            beats.push(beat(t).translate(x, y));
        }
        beats
    });
    Sequence::new(beats).repeating().fps(FPS)
}

/// The open eye's opacity: a blink in each few seconds, at a point of its own, sometimes two close together. Fewer
/// while it thinks.
fn blink(seed: u32, doing: Doing) -> Cycle {
    let v = seed % VARIANTS;
    let period = match doing {
        Doing::Idle => 4.2,
        Doing::Working | Doing::Done => 6.0,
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
        for doing in [Doing::Idle, Doing::Working] {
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
    fn at_work_the_face_leans_in() {
        assert!(rock(1, Doing::Working).rest().rotate < 0.0);
    }
}
