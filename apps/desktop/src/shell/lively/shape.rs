//! The shape of a face's eyes and the turn of the face, on top of where the eyes look, so a flat face reads as a
//! head with a front: each eye's width and height as a share of its plain pill, and how far a large face turns.
//!
//! What it is doing sets how open the eyes are: thinking, the lids drop a little, one more than the other as someone
//! weighing a thing does; writing, both narrow on the work; at rest they are open. Where the pointer is shapes them
//! further. Looking off to a side, the eye on that side is the one turned away, so it narrows and shrinks, while the
//! nearer one fills out a little; looking up opens them, looking down lowers the lids; and a pointer close by makes
//! both a little bigger, as a face that has noticed something. A large face also turns toward the pointer in
//! perspective, carrying its outline and eyes with it.
//!
//! The lids of thinking and writing follow open-bot-avatar's pose model (MIT License, Copyright (c) 2026 Dominik
//! Scholz: see `THIRD_PARTY_NOTICES.md`); the rest is ours. Every value is a target the face springs to, so a change
//! of state or of where the pointer is morphs the eyes rather than swapping them.

use super::Doing;

/// An eye's drawn width and height, as shares of its plain pill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Eye {
    pub w: f32,
    pub h: f32,
}

/// The shape of both eyes and the turn of the face, in radians: `yaw` to the right, `pitch` down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    pub left: Eye,
    pub right: Eye,
    pub yaw: f32,
    pub pitch: f32,
}

/// How far a large face turns at a full look, in radians: enough to read as turning, not so far that its outline
/// goes thin.
const YAW: f32 = 0.22;
const PITCH: f32 = 0.14;

/// How much the eye turned away narrows and shrinks at a full look to the side, and how much the nearer one fills out.
const AWAY_W: f32 = 0.22;
const AWAY_H: f32 = 0.06;
const NEAR_W: f32 = 0.04;
const NEAR_H: f32 = 0.05;

/// How much the eyes open looking right up, and how far the lids come down looking right down.
const UP: f32 = 0.1;
const DOWN: f32 = 0.15;

/// How much bigger both eyes are with the pointer right by them.
const NOTICE: f32 = 0.12;

/// How open each eye is while doing `doing`, left and right.
fn lids(doing: Option<Doing>) -> (f32, f32) {
    match doing {
        // Thinking: lowered, the right a little more.
        Some(Doing::Working) => (0.78, 0.68),
        // Writing: narrowed on the work.
        Some(Doing::Writing) => (0.75, 0.75),
        _ => (1.0, 1.0),
    }
}

/// The eyes and turn of a face doing `doing`, looking at `look` (right and down, -1 to 1) with the pointer `near` it
/// (0 far, 1 at the eyes). Thinking, it keeps to its page, so the pointer changes nothing.
pub(super) fn shape(doing: Option<Doing>, look: [f32; 2], near: f32) -> Shape {
    let (open_l, open_r) = lids(doing);
    let ([x, y], near) = if doing == Some(Doing::Working) { ([0.0, 0.0], 0.0) } else { (look, near.clamp(0.0, 1.0)) };
    let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
    let ax = x.abs();
    let away = Eye { w: 1.0 - AWAY_W * ax, h: 1.0 - AWAY_H * ax };
    let toward = Eye { w: 1.0 + NEAR_W * ax, h: 1.0 + NEAR_H * ax };
    // Looking right, the right eye is the one turned away.
    let (left, right) = if x > 0.0 { (toward, away) } else { (away, toward) };
    let lift = 1.0 - if y < 0.0 { UP } else { DOWN } * y;
    let grow = 1.0 + NOTICE * near;
    let eye = |e: Eye, open: f32| Eye { w: e.w * grow, h: e.h * lift * grow * open };
    Shape { left: eye(left, open_l), right: eye(right, open_r), yaw: YAW * x, pitch: PITCH * y }
}

/// How close a pointer at `at` is to the eyes (at `eyes`, 0 to 1 in the face) of a face drawn at `drawn`, from 0 a
/// face and a half's reach away to 1 on them, easing in so it grows gently as the pointer comes.
pub(super) fn nearness(at: [f32; 2], [x, y, w, h]: [f32; 4], eyes: (f32, f32), reach: f32) -> f32 {
    let reach = w.max(h).max(reach) * 1.5;
    let d = (at[0] - (x + w * eyes.0)).hypot(at[1] - (y + h * eyes.1)) / reach;
    if !d.is_finite() {
        return 0.0;
    }
    let n = (1.0 - d).clamp(0.0, 1.0);
    n * n * (3.0 - 2.0 * n)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Eye = Eye { w: 1.0, h: 1.0 };

    #[test]
    fn at_rest_with_no_pointer_the_eyes_are_plain_pills_and_the_face_looks_ahead() {
        let s = shape(Some(Doing::Idle), [0.0, 0.0], 0.0);
        assert_eq!((s.left, s.right, s.yaw, s.pitch), (PLAIN, PLAIN, 0.0, 0.0));
        assert_eq!(shape(None, [0.0, 0.0], 0.0), s, "a still face rests the same way");
    }

    #[test]
    fn looking_to_a_side_narrows_the_eye_turned_away_and_turns_the_face_that_way() {
        let right = shape(Some(Doing::Idle), [1.0, 0.0], 0.0);
        assert!(right.right.w < right.left.w && right.right.h < right.left.h, "the right eye is turned away");
        assert!(right.left.w > 1.0, "the nearer eye fills out");
        assert!(right.yaw > 0.0 && right.pitch == 0.0);
        let left = shape(Some(Doing::Idle), [-1.0, 0.0], 0.0);
        assert_eq!((left.left, left.right, -left.yaw), (right.right, right.left, right.yaw), "the same, mirrored");
    }

    #[test]
    fn looking_up_opens_the_eyes_and_looking_down_lowers_the_lids() {
        let up = shape(Some(Doing::Idle), [0.0, -1.0], 0.0);
        let down = shape(Some(Doing::Idle), [0.0, 1.0], 0.0);
        assert!(up.left.h > 1.0 && down.left.h < 1.0 && up.left.w == 1.0);
        assert!(up.pitch < 0.0 && down.pitch > 0.0);
    }

    #[test]
    fn a_pointer_close_by_makes_the_eyes_bigger() {
        let near = shape(Some(Doing::Idle), [0.0, 0.0], 1.0);
        assert!(near.left.w > 1.0 && near.left.h > 1.0 && near.left == near.right);
    }

    #[test]
    fn thinking_lowers_the_lids_unevenly_and_keeps_to_its_page() {
        let s = shape(Some(Doing::Working), [1.0, 1.0], 1.0);
        assert!(s.left.h < 1.0 && s.right.h < s.left.h, "one lid lower than the other");
        assert_eq!((s.left.w, s.right.w, s.yaw, s.pitch), (1.0, 1.0, 0.0, 0.0), "the pointer changes nothing");
    }

    #[test]
    fn writing_narrows_both_eyes_and_still_turns_to_the_pointer() {
        let s = shape(Some(Doing::Writing), [0.0, 0.0], 0.0);
        assert!(s.left.h < 1.0 && s.left == s.right);
        assert!(shape(Some(Doing::Writing), [0.5, 0.0], 0.0).yaw > 0.0);
    }

    #[test]
    fn every_shape_stays_drawable_however_far_the_look() {
        for doing in [None, Some(Doing::Idle), Some(Doing::Working), Some(Doing::Writing), Some(Doing::Done)] {
            for look in [[-3.0, -3.0], [3.0, 3.0], [f32::MAX, 0.0]] {
                let s = shape(doing, look, 2.0);
                for e in [s.left, s.right] {
                    assert!((0.5..=1.4).contains(&e.w) && (0.5..=1.4).contains(&e.h), "{doing:?} {look:?} {e:?}");
                }
                assert!(s.yaw.abs() <= YAW && s.pitch.abs() <= PITCH);
            }
        }
    }

    #[test]
    fn the_eyes_notice_a_pointer_as_it_comes_near() {
        let face = [100.0, 100.0, 40.0, 40.0];
        let on = nearness([120.0, 116.0], face, (0.5, 0.4), 56.0);
        let close = nearness([150.0, 116.0], face, (0.5, 0.4), 56.0);
        let far = nearness([400.0, 116.0], face, (0.5, 0.4), 56.0);
        assert_eq!((on, far), (1.0, 0.0));
        assert!(close > 0.0 && close < 1.0);
    }
}
