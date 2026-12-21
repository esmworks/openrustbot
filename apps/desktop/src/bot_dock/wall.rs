//! The outline of the strip where it meets the edge of the screen: it widens into the edge on a round of its own above
//! and below, so it reads as growing out of the edge and not as a card pushed against it.
//!
//! The system's glass takes only the shape of a rounded box, and where it is drawn it takes the place of the box's own
//! fill. So what darkens the glass is drawn here, over it, in the whole outline at once.

use super::choices::Side;
use rune::{Color, El, LineCap, Shape, el};

/// How far the strip widens along the edge, above and below.
pub(super) const FLARE: f32 = 18.0;
/// What darkens the glass.
const DARK: Color = Color { r: 0.02, g: 0.02, b: 0.03, a: 0.5 };

/// The outline of a strip `w` wide and `h` tall with corners of `r`, placed in the strip with the edge of the screen at
/// `wall`.
pub(super) fn outline(side: Side, wall: f32, w: f32, h: f32, r: f32) -> El {
    let line = path(side, w, h, r);
    // The rounds at the edge have no glass behind them, so they are darkened twice, to look as deep as the rest.
    let shape = flares(side, w, h).iter().fold(Shape::new().fill_svg(&format!("{line} Z"), DARK), |s, f| s.fill_svg(f, DARK));
    let shape = shape.stroke_svg(&line, 1.0, LineCap::Butt, Color::WHITE.alpha(0.14));
    let x = if side == Side::Left { wall } else { wall - w };
    el().key("dock-outline").absolute(x, -FLARE).w(w).h(h + 2.0 * FLARE).shape(shape)
}

/// `x` counted from the inner side of the strip, and the way round an arc turns, as they are on `side`.
fn on(side: Side, w: f32) -> (impl Fn(f32) -> f32, [u8; 2]) {
    let left = side == Side::Left;
    (move |x| if left { w - x } else { x }, if left { [0, 1] } else { [1, 0] })
}

/// From the edge above the strip, round it, to the edge below.
fn path(side: Side, w: f32, h: f32, r: f32) -> String {
    let (x, [out, round]) = on(side, w);
    let (f, end) = (FLARE, FLARE + h);
    format!(
        "M{} 0 A{f} {f} 0 0 {out} {} {f} L{} {f} A{r} {r} 0 0 {round} {} {} L{} {} A{r} {r} 0 0 {round} {} {end} L{} {end} A{f} {f} 0 0 {out} {} {}",
        x(w), x(w - f), x(r), x(0.0), f + r, x(0.0), end - r, x(r), x(w - f), x(w), end + f
    )
}

/// The two rounds at the edge, by themselves.
fn flares(side: Side, w: f32, h: f32) -> [String; 2] {
    let (x, [out, _]) = on(side, w);
    let (f, end) = (FLARE, FLARE + h);
    [
        format!("M{} 0 A{f} {f} 0 0 {out} {} {f} L{} {f} Z", x(w), x(w - f), x(w)),
        format!("M{} {end} A{f} {f} 0 0 {out} {} {} L{} {end} Z", x(w - f), x(w), end + f, x(w)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_meets_the_edge_of_the_screen_on_its_own_side() {
        assert!(path(Side::Right, 54.0, 100.0, 16.0).starts_with("M54 0 A18 18 0 0 1 36 18"));
        assert!(path(Side::Left, 54.0, 100.0, 16.0).starts_with("M0 0 A18 18 0 0 0 18 18"));
        assert!(path(Side::Right, 54.0, 100.0, 16.0).ends_with("54 136"));
    }
}
