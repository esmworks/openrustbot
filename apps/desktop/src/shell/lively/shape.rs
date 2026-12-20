//! What the pointer does to a face beyond where its eyes look. A face is round like a ball, not flat like a card, so
//! turning toward the pointer does not squash its outline: its eyes slide round toward that side, and as on a ball
//! the eye nearer the edge narrows more than the other. The eyes also grow a little as the pointer comes close, as a
//! face that has noticed something. Thinking, it keeps to its page, so the pointer changes nothing.
//!
//! Every value is a target the face springs to, so a move of the pointer eases the face there rather than jumping.

use super::Doing;

/// How big the eyes are, and how wide each is as a share of its pill (left, right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    pub grow: f32,
    pub wide: (f32, f32),
}

/// How much the eye nearer the edge narrows at a full turn, and the other.
const EDGE: f32 = 0.4;
const INNER: f32 = 0.15;

/// How much bigger the eyes are with the pointer right by them.
const NOTICE: f32 = 0.15;

const AT_REST: Shape = Shape { grow: 1.0, wide: (1.0, 1.0) };

/// The eyes of a face doing `doing`, turned to `look` (right and down, -1 to 1) with the pointer `near` it (0 far,
/// 1 at the eyes).
pub(super) fn shape(doing: Option<Doing>, look: [f32; 2], near: f32) -> Shape {
    if doing == Some(Doing::Working) {
        return AT_REST;
    }
    let x = if look[0].is_finite() { look[0].clamp(-1.0, 1.0) } else { 0.0 };
    let near = if near.is_finite() { near.clamp(0.0, 1.0) } else { 0.0 };
    let (edge, inner) = (1.0 - EDGE * x.abs(), 1.0 - INNER * x.abs());
    // Turned to the right, the right eye is the one going round toward the edge.
    let wide = if x > 0.0 { (inner, edge) } else { (edge, inner) };
    Shape { grow: 1.0 + NOTICE * near, wide }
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
    fn with_no_pointer_the_eyes_are_plain_pills_at_their_size() {
        assert_eq!(shape(Some(Doing::Idle), [0.0, 0.0], 0.0), AT_REST);
        assert_eq!(shape(None, [0.0, 0.0], 0.0), AT_REST, "a still face rests the same way");
    }

    #[test]
    fn turning_round_like_a_ball_the_eye_nearer_the_edge_narrows_more() {
        let right = shape(Some(Doing::Idle), [1.0, 0.0], 0.0);
        assert!(right.wide.1 < right.wide.0 && right.wide.0 < 1.0);
        let left = shape(Some(Doing::Writing), [-1.0, 0.0], 0.0);
        assert_eq!(left.wide, (right.wide.1, right.wide.0), "the same, mirrored");
        assert!(shape(Some(Doing::Idle), [0.0, 0.0], 1.0).grow > 1.0, "the eyes grow with the pointer on them");
    }

    #[test]
    fn thinking_it_keeps_to_its_page() {
        assert_eq!(shape(Some(Doing::Working), [1.0, 1.0], 1.0), AT_REST);
    }

    #[test]
    fn however_far_the_pointer_the_eyes_stay_drawable() {
        for look in [[-3.0, -3.0], [3.0, 3.0], [f32::MAX, f32::NAN], [f32::NAN, 0.0]] {
            let s = shape(Some(Doing::Idle), look, 2.0);
            assert!(s.wide.0 >= 1.0 - EDGE && s.wide.1 >= 1.0 - EDGE && s.grow <= 1.0 + NOTICE, "{look:?} {s:?}");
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
