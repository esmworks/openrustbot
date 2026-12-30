//! The bars between an open chat and its composer, top to bottom: each shows only when it has something to say.

use crate::Host;
use rune::El;
use session_view::palette::Pal;

pub(crate) fn under(s: &Host, p: &Pal) -> Vec<El> {
    // First, so it stands under the last message, where the next one will come.
    let mut out: Vec<El> = [crate::typing_line::line(s, p), crate::updates::too_old_bar(s, p), crate::shell::paused_bar(s, p)].into_iter().flatten().collect();
    out.extend(crate::together::ask_bar(s, p));
    out.extend(crate::sub_agents::bar(s, p));
    out.extend(crate::goal_bar::bar(s, p));
    out.extend(crate::background_bar::bar(s, p));
    out.extend(crate::writing_bar::bar(s, p));
    out.extend([
        crate::outbox::bar(s, p),
        crate::mac_denied::bar(s, p),
        crate::queued_bar::bar(s, p),
        crate::replies_bar::bar(s, p),
        crate::selection_bar::bar(s, p),
        s.chat.as_deref().and_then(|c| crate::actions::reply_bar(s, p, c)),
    ]
    .into_iter()
    .flatten());
    out
}
