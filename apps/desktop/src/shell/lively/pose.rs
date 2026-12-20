//! What a face does over time while it is doing something, as one continuous motion: where its eyes look, how far
//! its lids are down, how its body leans and rises. Everything glides: the eyes ease from one place to the next, the
//! body follows them a moment later, the lids slide over the eyes, and something always moves a little, so the face
//! reads as soft and alive rather than stepping from pose to pose.
//!
//! At rest it breathes and sways, looks off to one side and the other, now and then up with its eyes wide, curious,
//! and blinks. Thinking or running its tools it looks up and away, one lid lower than the other, working a thing out,
//! then reads down a page with its lids half down, and up the other way. Writing it is bent over the work, lids low and
//! brows knit, bobbing as its eyes dart along, and once in a while it looks up across, eyes wide, and gets back to it.
//! Glad at the end of a turn it hops from one foot to the other.
//!
//! A motion is a function of time over a loop that ends where it began; it is sampled a few times a second into Rune
//! beats the render thread eases between, so it plays without the app drawing anything again. Its first moment is the
//! face at rest, which Reduce Motion holds.

use super::{Doing, VARIANTS, beat, beats, noise};
use rune::{Beat, Easing, Sequence};
use std::f32::consts::TAU;

/// How many samples a second a motion is drawn from: enough that easing between them follows its curves.
const SAMPLES: f32 = 20.0;

/// How often the render thread plays a motion: quick glances stay smooth.
const PLAY_FPS: f32 = 60.0;

/// How long a blink takes, closed and open again, in seconds.
const BLINK: f32 = 0.2;

/// How far lids come over a shut eye, as a share of its height each: past the middle, so they meet.
const SHUT: f32 = 0.56;

/// The longest a face waits before it starts to move, in seconds: bots side by side start a little apart, and their
/// loops, of different lengths, drift further apart from there; a face never sits still long after it appears.
const START: f32 = 1.0;

/// How much later than the eyes the body turns, in seconds: the eyes lead and the body follows.
const LAG: f32 = 0.16;

/// One moment of a face: the body's lean (degrees, clockwise), rise (in the face's 100 by 100 box) and size; where the
/// eyes look (right and down, -1 to 1 of their reach) and how big they are; how far each upper lid is down and the
/// lower lids up (shares of the eye's height); and the slant of the upper lids (degrees, inner corners down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub lean: f32,
    pub rise: f32,
    pub swell: f32,
    pub look: (f32, f32),
    pub open: f32,
    pub lid: (f32, f32),
    pub under: f32,
    pub slant: f32,
}

/// One place the eyes go: when (a share of the loop), where, how wide they open there (0 as usual, 1 wide) and how
/// long they take to get there, in seconds.
#[derive(Clone, Copy)]
struct Glance {
    at: f32,
    look: (f32, f32),
    wide: f32,
    take: f32,
}

fn glance(at: f32, x: f32, y: f32, take: f32) -> Glance {
    Glance { at, look: (x, y), wide: 0.0, take }
}

/// Eases from 0 to 1 with no jolt at either end.
fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (u * (6.0 * u - 15.0) + 10.0)
}

/// Where the eyes are and how wide at `t` seconds into a loop of `period`, gliding from each glance to the next. The
/// first glance is at 0 and the last is back where the first is, so the loop joins.
fn glide(glances: &[Glance], period: f32, t: f32) -> ((f32, f32), f32) {
    let t = t.rem_euclid(period);
    let mut now = glances.first().map_or(((0.0, 0.0), 0.0), |g| (g.look, g.wide));
    for b in glances.iter().skip(1) {
        let start = b.at * period;
        if t < start {
            break;
        }
        // From wherever the last glance had got to, so a quick one after a slow one does not jump.
        let e = ease((t - start) / b.take);
        let mix = |p: f32, q: f32| p + (q - p) * e;
        now = ((mix(now.0.0, b.look.0), mix(now.0.1, b.look.1)), mix(now.1, b.wide));
    }
    now
}

/// How shut the eyes are at `t` for blinks starting at `blinks` (shares of the loop): 0 open, 1 shut.
fn blinking(blinks: &[f32], period: f32, t: f32) -> f32 {
    let t = t.rem_euclid(period);
    blinks
        .iter()
        .map(|b| {
            let u = (t - b * period) / BLINK;
            if (0.0..1.0).contains(&u) { 0.5 - 0.5 * (TAU * u).cos() } else { 0.0 }
        })
        .fold(0.0, f32::max)
}

/// A wave of `cycles` whole turns over the loop, so it joins: 0 at the start.
fn wave(t: f32, period: f32, cycles: f32) -> f32 {
    (TAU * cycles * t / period).sin()
}

/// A swell from 0 up to 1 and back, `cycles` times over the loop: 0 at the start.
fn swell(t: f32, period: f32, cycles: f32) -> f32 {
    0.5 - 0.5 * (TAU * cycles * t / period).cos()
}

/// Which way the bot turns first, so a list of them does not all turn the same way.
fn side(v: u32) -> f32 {
    if noise(v, 50) < 0.5 { 1.0 } else { -1.0 }
}

/// How long one loop of `doing` lasts for the bot's variant `v`, in seconds.
pub(super) fn period(doing: Doing, v: u32) -> f32 {
    match doing {
        Doing::Idle | Doing::Asking => 10.0 + 3.0 * noise(v, 21),
        Doing::Working => 9.0 + 2.0 * noise(v, 22),
        Doing::Writing => 6.0 + 2.0 * noise(v, 23),
        Doing::Done => 1.9,
    }
}

/// Darts along the work from `at` (a share of the loop) to `until`, about twice a second.
fn darts(glances: &mut Vec<Glance>, v: u32, p: f32, mut at: f32, until: f32, mut n: u32) {
    while at < until {
        glances.push(glance(at, (noise(v, n) * 2.0 - 1.0) * 0.6, 0.3 + 0.3 * noise(v, n + 1), 0.16));
        at += (0.45 + 0.2 * noise(v, n + 2)) / p;
        n += 3;
    }
}

/// Where the eyes go over one loop of `doing` for the variant, and when it blinks.
fn plan(doing: Doing, v: u32) -> (Vec<Glance>, Vec<f32>) {
    let side = side(v);
    let p = period(doing, v);
    let j = |n: u32| 0.03 * (noise(v, n) - 0.5);
    match doing {
        Doing::Idle | Doing::Asking => {
            let curious = Glance { wide: 1.0, ..glance(0.36 + j(32), 0.5 * side, -0.6, 0.4) };
            let glances = vec![
                glance(0.0, 0.0, 0.0, 0.3),
                glance(0.16 + j(31), 0.85 * side, -0.1, 0.38),
                curious,
                glance(0.52 + j(33), 0.05, 0.1, 0.42),
                glance(0.66 + j(34), -0.8 * side, 0.2, 0.38),
                glance(0.86, 0.0, 0.0, 0.45),
            ];
            let mut blinks = vec![0.08 + j(36), 0.6 + j(37), 0.93];
            // Some bots blink twice.
            if noise(v, 35) < 0.5 {
                blinks.insert(2, 0.6 + j(37) + 1.6 * BLINK / p);
            }
            (glances, blinks)
        }
        Doing::Working => {
            let mut glances = vec![glance(0.0, 0.0, 0.0, 0.3), glance(0.05, 0.65 * side, -0.8, 0.45)];
            // Three lines, each read across in a second and back to the start of the next in a quarter.
            for (i, y) in [0.25, 0.4, 0.55].into_iter().enumerate() {
                let at = 0.3 + i as f32 * 1.55 / p;
                glances.push(glance(at, -0.7 * side, y, 0.25));
                glances.push(glance(at + 0.4 / p, 0.75 * side, y, 1.1));
            }
            glances.push(glance(0.66, -0.6 * side, -0.75, 0.5));
            glances.push(glance(0.84, 0.15 * side, 0.35, 0.4));
            glances.push(glance(0.94, 0.0, 0.0, 0.35));
            (glances, vec![0.2 + j(41), 0.6])
        }
        Doing::Writing => {
            let work = (0.12 * side, 0.45);
            let mut glances = vec![glance(0.0, work.0, work.1, 0.2)];
            darts(&mut glances, v, p, 0.55 / p, 0.5, 60);
            // Looks up across, eyes wide, and gets back to it.
            glances.push(Glance { wide: 1.0, ..glance(0.55, -0.8 * side, -0.15, 0.3) });
            glances.push(glance(0.55 + 0.9 / p, work.0, work.1, 0.35));
            darts(&mut glances, v, p, 0.55 + 1.7 / p, 0.9, 120);
            glances.push(glance(0.94, work.0, work.1, 0.2));
            (glances, vec![0.55 + 1.2 / p])
        }
        Doing::Done => (vec![glance(0.0, 0.0, 0.0, 0.3)], vec![]),
    }
}

/// A face doing `doing` at `t` seconds into its loop, for the variant `v`.
pub(super) fn frame(doing: Doing, v: u32, t: f32) -> Frame {
    let p = period(doing, v);
    if doing == Doing::Done {
        // Two hops a loop, leaning one way in the first and the other in the second, landing upright.
        let u = t.rem_euclid(p / 2.0) / (p / 2.0);
        let air = 4.0 * u * (1.0 - u);
        return Frame {
            lean: 14.0 * wave(t, p, 1.0),
            rise: 8.0 * air,
            swell: 1.0 + 0.03 * air,
            look: (0.0, 0.0),
            open: 1.0,
            lid: (0.0, 0.0),
            under: 0.0,
            slant: 0.0,
        };
    }
    let (glances, blinks) = plan(doing, v);
    let (look, wide) = glide(&glances, p, t);
    let (body, _) = glide(&glances, p, t - LAG);
    let shut = blinking(&blinks, p, t);
    let side = side(v);
    // The lids, the lower lids, the slant, the lean, the rise and how much it breathes.
    let (lid, under, slant, lean, rise, breath) = match doing {
        Doing::Working => {
            // Looking up it works a thing out, one lid lower than the other; reading, both are half down.
            let up = (-look.1).max(0.0);
            let down = look.1.max(0.0);
            let lid = (0.38 * down + 0.04 * up, 0.38 * down + 0.24 * up);
            (lid, 0.08 * down, 0.0, 13.0 * body.0 - 4.0 * side * up, 2.5 * (-body.1).max(0.0), swell(t, p, 3.0))
        }
        Doing::Writing => {
            let busy = 1.0 - wide;
            let lid = 0.36 * busy;
            let bob = swell(t, p, (p / 0.6).round());
            ((lid, lid), 0.1 * busy, 9.0 * busy, 7.0 * side * busy + 10.0 * body.0 + 1.5 * bob, 1.4 * bob + 4.0 * wide, 0.0)
        }
        _ => {
            // At rest the eyes are open; looking down the lids come down a little.
            let lid = 0.22 * look.1.max(0.0) * (1.0 - wide);
            let lean = 12.0 * body.0 + 2.5 * wave(t, p, 1.0) + 1.2 * wave(t, p, 3.0);
            ((lid, lid), 0.0, 0.0, lean, 3.5 * wide + 1.5 * (-body.1).max(0.0), swell(t, p, 3.0))
        }
    };
    let close = |l: f32| l + shut * (SHUT - l);
    Frame {
        lean,
        rise: rise + breath,
        swell: 1.0 + 0.012 * breath,
        look,
        open: 1.0 + 0.14 * wide,
        lid: (close(lid.0), close(lid.1)),
        under: close(under),
        slant: slant * (1.0 - shut),
    }
}

/// A moving part of a face and what it takes from a frame: the body its lean, rise and size; the eyes where they look
/// and their size; an upper lid (left or right eye) how far down it is and its slant; the lower lids how far up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Body,
    Eyes,
    Lid { right: bool },
    Under,
}

/// How much of its motion a face of `size` points makes: a small one in a list or a row of tiles sways and looks about
/// less, so a list of them stays easy to read, and a face that stands alone moves fully.
pub(super) fn strength(size: f32) -> f32 {
    ((size - 28.0) / (72.0 - 28.0)).clamp(0.0, 1.0) * 0.6 + 0.4
}

/// The beat of one part for frame `f` at `at`, with `k` points to the box's unit, the eyes reaching `reach` points at a
/// full look (right, down), `eye_h` points high, and `m` of its motion made (`strength`).
fn beat_of(part: Part, f: &Frame, at: f32, (k, m): (f32, f32), reach: (f32, f32), eye_h: f32) -> Beat {
    match part {
        Part::Body => beat(at).rotate((m * f.lean).to_radians()).translate(0.0, -m * f.rise * k).scale(1.0 + m * (f.swell - 1.0)),
        Part::Eyes => beat(at).translate(m * f.look.0 * reach.0, m * f.look.1 * reach.1).scale(1.0 + m * (f.open - 1.0)),
        // The inner corner of the left eye is its right; turning clockwise brings that down.
        Part::Lid { right } => {
            let (down, slant) = if right { (f.lid.1, -f.slant) } else { (f.lid.0, f.slant) };
            beat(at).translate(0.0, down * eye_h).rotate(slant.to_radians())
        }
        Part::Under => beat(at).translate(0.0, -f.under * eye_h),
    }
}

/// The beats of one part over a loop of `doing` for the variant, sampled evenly and ending on the first; `scale` is the
/// points to the box's unit and how much of its motion the face makes.
pub(super) fn part_beats(doing: Doing, v: u32, part: Part, scale: (f32, f32), reach: (f32, f32), eye_h: f32) -> Vec<Beat> {
    let p = period(doing, v);
    let n = (p * SAMPLES).ceil().max(2.0) as u32;
    let first = frame(doing, v, 0.0);
    (0..=n)
        .map(|i| {
            let at = p * i as f32 / n as f32;
            let f = if i == n { first } else { frame(doing, v, at) };
            let b = beat_of(part, &f, at, scale, reach, eye_h);
            if i == 0 { b } else { b.easing(Easing::LINEAR) }
        })
        .collect()
}

/// The repeating loop of one part of a face doing `doing`, for the bot's seed: every part of one face starts at the
/// same moment, so they stay together.
pub(super) fn part_loop(doing: Doing, seed: u32, part: Part, scale: (f32, f32), reach: (f32, f32), eye_h: f32) -> Sequence {
    let v = seed % VARIANTS;
    let key = format!("motion-{doing:?}-{v}-{part:?}-{scale:?}-{reach:?}-{eye_h}");
    let made = beats(key, || part_beats(doing, v, part, scale, reach, eye_h));
    Sequence::new(made).repeating().delay(f64::from(noise(v, 3) * START)).fps(PLAY_FPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOINGS: [Doing; 4] = [Doing::Idle, Doing::Working, Doing::Writing, Doing::Done];
    const PARTS: [Part; 5] = [Part::Body, Part::Eyes, Part::Lid { right: false }, Part::Lid { right: true }, Part::Under];

    fn frames(doing: Doing, v: u32) -> Vec<Frame> {
        let p = period(doing, v);
        (0..400).map(|i| frame(doing, v, p * i as f32 / 400.0)).collect()
    }

    #[test]
    fn every_loop_joins_where_it_began_and_its_beats_go_forward() {
        for doing in DOINGS {
            for v in 0..VARIANTS {
                let p = period(doing, v);
                let (a, b) = (frame(doing, v, 0.0), frame(doing, v, p - 1e-3));
                assert!((a.lean - b.lean).abs() < 0.5 && (a.rise - b.rise).abs() < 0.3, "{doing:?} {v}: {a:?} {b:?}");
                assert!((a.look.0 - b.look.0).abs() < 0.02 && (a.lid.0 - b.lid.0).abs() < 0.02, "{doing:?} {v}");
                for part in PARTS {
                    let beats = part_beats(doing, v, part, (1.0, 1.0), (10.0, 7.0), 17.0);
                    assert!(beats.windows(2).all(|w| w[0].at < w[1].at), "{doing:?} {v} {part:?}");
                    let (s, e) = (beats.first().unwrap(), beats.last().unwrap());
                    assert_eq!((s.translate, s.rotate, s.scale), (e.translate, e.rotate, e.scale));
                }
            }
        }
    }

    #[test]
    fn nothing_jumps_from_one_moment_to_the_next() {
        // Sampled 400 times a loop, about every 25 ms: a step is what a quick glance moves in that time.
        for doing in DOINGS {
            for v in 0..VARIANTS {
                for w in frames(doing, v).windows(2) {
                    let [a, b] = w else { continue };
                    assert!((a.lean - b.lean).abs() < 4.0, "{doing:?} {v} lean {} {}", a.lean, b.lean);
                    assert!((a.look.0 - b.look.0).abs() < 0.35 && (a.look.1 - b.look.1).abs() < 0.35, "{doing:?} {v}");
                    assert!((a.rise - b.rise).abs() < 1.5, "{doing:?} {v} rise");
                }
            }
        }
    }

    #[test]
    fn at_rest_a_face_is_upright_looking_ahead_and_writing_it_rests_on_the_work() {
        for v in 0..VARIANTS {
            for doing in [Doing::Idle, Doing::Working, Doing::Done] {
                let f = frame(doing, v, 0.0);
                assert_eq!((f.lean, f.rise, f.look), (0.0, 0.0, (0.0, 0.0)), "{doing:?}");
            }
            let writing = frame(Doing::Writing, v, 0.0);
            assert!(writing.look.1 > 0.0 && writing.lid.0 > 0.2 && writing.lean != 0.0, "Reduce Motion holds it at work");
        }
    }

    #[test]
    fn each_state_looks_its_own_way() {
        let mean = |doing, pick: fn(&Frame) -> f32| {
            let f = frames(doing, 3);
            f.iter().map(pick).sum::<f32>() / f.len() as f32
        };
        assert!(mean(Doing::Writing, |f| f.lid.0) > 0.25, "writing, its lids are low");
        assert!(mean(Doing::Writing, |f| f.look.1) > 0.2, "writing, it looks down at the work");
        assert!(mean(Doing::Idle, |f| f.lid.0) < 0.12, "at rest its eyes are open");
        assert!(frames(Doing::Working, 3).iter().any(|f| f.lid.1 - f.lid.0 > 0.1), "thinking, one lid lower");
        assert!(frames(Doing::Idle, 3).iter().any(|f| f.open > 1.1), "now and then curious");
        assert!(frames(Doing::Idle, 3).iter().any(|f| f.lid.0 > 0.5), "it blinks");
        assert!(frames(Doing::Done, 3).iter().any(|f| f.rise > 7.0), "glad, it hops");
    }

    #[test]
    fn a_small_face_moves_less_than_one_that_stands_alone() {
        assert_eq!((strength(28.0), strength(96.0)), (0.4, 1.0));
        let lean = |size: f32| {
            let b = part_beats(Doing::Idle, 1, Part::Body, (size / 100.0, strength(size)), (1.0, 1.0), 1.0);
            b.iter().map(|b| b.rotate.abs()).fold(0.0, f32::max)
        };
        assert!(lean(28.0) < 0.5 * lean(96.0));
    }

    #[test]
    fn the_body_leans_the_way_it_looks_a_moment_later() {
        let p = period(Doing::Idle, 2);
        let found = (0..200).map(|i| p * i as f32 / 200.0).any(|t| {
            let f = frame(Doing::Idle, 2, t);
            f.look.0.abs() > 0.7 && f.lean.signum() == f.look.0.signum() && f.lean.abs() > 5.0
        });
        assert!(found);
        for doing in DOINGS {
            for f in frames(doing, 5) {
                assert!(f.lean.abs() <= 20.0 && f.look.0.abs() <= 1.0 && f.look.1.abs() <= 1.0, "{doing:?} {f:?}");
                assert!((0.0..=SHUT).contains(&f.lid.0) && (0.0..=SHUT).contains(&f.under), "{doing:?} {f:?}");
            }
        }
    }
}
