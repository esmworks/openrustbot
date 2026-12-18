//! Buttons beside a reply. In narrow reading a reply's card stops short of the column and leaves room on its right;
//! its buttons stand there, by its last line, rather than on a row of their own under it. Where the room is too
//! small (a narrow window), where the footer holds more than buttons (sources, an interruption) or in any other width,
//! they stay under the card as before.

use crate::timeline::parts::{REPLY_PY, reply_cap, reply_max};
use crate::working::COPY;

/// Between the card and its buttons.
const GAP: f32 = 12.0;
/// The room the buttons need: Copy and the host's few beside it.
const NEED: f32 = 120.0;
/// Where the buttons' row stands against the top of the lane under the card: inside the card's bottom padding, so
/// they sit by its last line.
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
