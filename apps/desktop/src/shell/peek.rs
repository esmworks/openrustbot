//! The card beside a face of the folded list while the pointer rests on it: whose face it is and the last words said,
//! since the column has room for neither.

use super::*;
use std::time::Duration;

const WIDTH: f32 = 300.0;

/// Whose face the pointer rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Peek {
    Bot(String),
    Group(String),
}

impl Peek {
    /// The key of the face's square in the column, which the card is placed beside.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Bot(id) => format!("rail-bot-{id}"),
            Self::Group(id) => format!("rail-group-{id}"),
        }
    }
}

/// Whether a web view is laid over the room beside the column. It draws above the window's own elements, the card
/// among them.
fn covered(s: &Host) -> bool {
    crate::apps::page_in_sight(s) || (crate::file_preview::in_sight(s) && crate::file_preview::beside(s).is_none())
}

/// Shows the card of `whose` while the pointer rests on `cell`, its square in the column. Where a web view would cover
/// the card, the system's own tooltip says the name.
pub(crate) fn peeks(s: &Host, cell: El, whose: Peek, name: &str) -> El {
    if covered(s) {
        return cell.help(name.to_owned());
    }
    // Once one card shows, the next face's comes at once, and before the last one's leaves, so the card moves down the
    // column with the pointer instead of blinking between two faces.
    let enter = if s.rail_peek.is_some() { 30 } else { 250 };
    cell.hover_delays(Duration::from_millis(enter), Duration::from_millis(90))
        .on_hover_change(move |s: &mut Host, inside, tx: &mut Tx| {
            tx.instant();
            if inside {
                s.rail_peek = Some(whose.clone());
            } else if s.rail_peek.as_ref() == Some(&whose) {
                s.rail_peek = None;
            }
        })
        .on_pressing_change(|s: &mut Host, pressing, _: &mut Tx| {
            if pressing {
                s.rail_peek = None;
            }
        })
}

/// The card, while nothing else is open over the window or being dragged.
pub(crate) fn peek_card(s: &Host, p: &Pal) -> Option<El> {
    let whose = s.rail_peek.as_ref()?;
    let busy = s.dragging.is_some()
        || s.menu.is_some()
        || s.asking.is_some()
        || s.finder_open
        || s.account_menu
        || s.chats_menu
        || s.plan_menu
        || s.model_menu.is_some();
    if busy || !s.rail() || covered(s) {
        return None;
    }
    let (face, name, words, unread, asks) = match whose {
        Peek::Bot(id) => {
            let bot = s.store.bots().iter().find(|b| b.id == *id)?;
            let face = moving_face(s, bot, 20.0, doing(s, id, bot_working(s, id)), "peek");
            let asked = s.waiting(id).map(card_line).filter(|w| !w.is_empty());
            let asks = s.waiting(id).is_some();
            (face, bot.name.clone(), asked.unwrap_or_else(|| s.bot_words(bot)), s.bot_unread(id), asks)
        }
        Peek::Group(id) => {
            let chat = s.store.chats().iter().find(|c| c.id == *id)?;
            (group::cluster(s, p, chat, 20.0), chat.title.clone(), group::last_words(s, chat), s.unread(id), false)
        }
    };
    let head = row()
        .key("peek-head")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(el().key("peek-face").w(20.0).h(20.0).child(face))
        .child(text(name).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0));
    let said = row()
        .key("peek-words")
        .w_full()
        .gap(4.0)
        .children(asks.then(|| text(t!("shell_reply")).font(style(14.0, 600.0)).color(hex("#f59e0b"))))
        .child(text(words).font(style(14.0, 400.0)).color(if unread { p.text } else { p.muted }).wrap().max_lines(2).grow(1.0).min_w(0.0));
    let card = col()
        .key("rail-peek")
        .w(WIDTH)
        .px(14.0)
        .py(12.0)
        .gap(6.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .shadow(8.0, 24.0, p.shadow)
        .child(head)
        .child(said);
    Some(card.anchored(whose.key(), rune::Side::Right, rune::Align::Start, 8.0))
}
