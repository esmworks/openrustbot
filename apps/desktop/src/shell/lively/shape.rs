//! What the pointer does to a face beyond where its eyes look: a large face turns toward it in perspective, outline
//! and eyes together, so a flat face reads as a head with a front, and the eyes grow a little as it comes close, as a
//! face that has noticed something. Thinking, it keeps to its page, so the pointer changes nothing.
//!
//! Every value is a target the face springs to, so a move of the pointer eases the face there rather than jumping.

use super::Doing;

/// How big the eyes are and the turn of the face, in radians: `yaw` to the right, `pitch` down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    pub grow: f32,
    pub yaw: f32,
    pub pitch: f32,
}

/// How far a large face turns at a full look, in radians: clearly turning, not so far that its outline goes thin.
const YAW: f32 = 0.42;
const PITCH: f32 = 0.24;

/// How much bigger the eyes are with the pointer right by them.
const NOTICE: f32 = 0.15;

/// The eyes' size and the turn of a face doing `doing`, looking at `look` (right and down, -1 to 1) with the pointer
/// `near` it (0 far, 1 at the eyes).
pub(super) fn shape(doing: Option<Doing>, look: [f32; 2], near: f32) -> Shape {
    if doing == Some(Doing::Working) {
        return Shape { grow: 1.0, yaw: 0.0, pitch: 0.0 };
    }
    let [x, y] = look.map(|v| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
    let near = if near.is_finite() { near.clamp(0.0, 1.0) } else { 0.0 };
    Shape { grow: 1.0 + NOTICE * near, yaw: YAW * x, pitch: PITCH * y }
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

    #[test]
    fn with_no_pointer_the_face_looks_ahead_at_its_size() {
        let s = shape(Some(Doing::Idle), [0.0, 0.0], 0.0);
        assert_eq!(s, Shape { grow: 1.0, yaw: 0.0, pitch: 0.0 });
        assert_eq!(shape(None, [0.0, 0.0], 0.0), s, "a still face rests the same way");
    }

    #[test]
    fn the_face_turns_toward_the_pointer_and_the_eyes_grow_as_it_comes_near() {
        let right_up = shape(Some(Doing::Idle), [1.0, -1.0], 1.0);
        assert!(right_up.yaw > 0.0 && right_up.pitch < 0.0 && right_up.grow > 1.0);
        assert!(shape(Some(Doing::Writing), [-0.5, 0.0], 0.0).yaw < 0.0, "writing, it still turns");
    }

    #[test]
    fn thinking_it_keeps_to_its_page() {
        assert_eq!(shape(Some(Doing::Working), [1.0, 1.0], 1.0), Shape { grow: 1.0, yaw: 0.0, pitch: 0.0 });
    }

    #[test]
    fn however_far_the_pointer_the_turn_and_size_stay_in_bounds() {
        for look in [[-3.0, -3.0], [3.0, 3.0], [f32::MAX, f32::NAN]] {
            let s = shape(Some(Doing::Idle), look, 2.0);
            assert!(s.yaw.abs() <= YAW && s.pitch.abs() <= PITCH && s.grow <= 1.0 + NOTICE, "{look:?} {s:?}");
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
