//! Buttons beside a reply. In narrow reading a reply's card stops short of the column and leaves room on its right;
//! its buttons stand there, at the middle of its height, rather than on a row of their own under it. Where the room is
//! too small (a narrow window), where the footer holds more than buttons (sources, an interruption) or in any other
//! width, they stay under the card as before.

use rune::{El, col};

use crate::timeline::parts::{REPLY_PY, reply_cap, reply_max};
use crate::working::COPY;

/// Between the card and its buttons.
const GAP: f32 = 12.0;
/// The room the buttons need: Copy and the host's few beside it.
const NEED: f32 = 120.0;
/// Between the top of what is in view and buttons whose middle has scrolled off above it.
const HELD: f32 = 12.0;
/// Where the buttons' row stands against the top of the lane under the card before the card is measured: by its last
/// line.
pub(in crate::timeline) const TOP: f32 = -(REPLY_PY + COPY + 2.0);

/// Whether a reply's buttons stand beside its card.
pub(in crate::timeline) fn on(has_reply: bool, sources: bool, interrupted: bool) -> bool {
    has_reply && !sources && !interrupted && room()
}

/// Whether this width leaves the buttons room beside a reply's card at all.
pub(in crate::timeline) fn room() -> bool {
    reply_cap().is_some() && crate::style::content_w() - left() >= NEED
}

/// Where the buttons start: past the card and the gap.
pub(in crate::timeline) fn left() -> f32 {
    let lane = crate::style::content_w();
    lane.min(reply_max(lane)) + GAP
}

/// The key of the card that holds part `part` of reply `message`, by which its height is read.
pub(in crate::timeline) fn card_key(message: &str, part: usize) -> String {
    format!("reply-card-{message}-{part}")
}

/// `buttons` beside the card keyed `card`, from the lane under it. The card is a row of its own above the lane, so its
/// height comes from the last layout and the row is built again when it changes. The buttons stand in a box as tall as
/// the card, which is what keeps them inside it while they hold to the top of the view: of a reply longer than the
/// window, the middle is often out of sight.
pub(in crate::timeline) fn place(buttons: El, card: Option<&str>) -> El {
    let tall = card.and_then(|key| rune::memo::layout_with(key, |r| r[3])).filter(|h| *h > COPY);
    match tall {
        Some(h) => col().key("beside").pin(Some(left()), Some(-h), None, None).h(h).justify_center().child(held(buttons)),
        None => buttons.pin(Some(left()), Some(TOP), None, None),
    }
}

/// Keeps buttons at the middle of a tall message in view once that middle has scrolled off above.
pub(in crate::timeline) fn held(buttons: El) -> El {
    buttons.sticky_top(crate::style::sticky_top() + HELD)
}
