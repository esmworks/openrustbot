//! The strip's small shape and the menu it opens to. The small shape keeps one size whatever goes on, with a face on one
//! side and, on the other, how many things wait, three dots while bots work, or a microphone while there is neither;
//! during a talk it shows the microphone and the talk's length ([`super::talk`]).
//! Pressed, it opens a card hung below it with what waits on the person and the bots at work, or the word that nothing
//! does, and the row that starts talking to a bot; pressed again, it folds.

use super::{Island, Mode, Out, Rest, doing, face, first_line, hex_amber, pressed, shape, small_height, style, white, working_dot};
use crate::text::{plural, t};
use crate::voice::{AUDIO_LINES, MIC};
use protocol::Bot;
use rune::{Color, El, MacVisualEffectMaterial, MaterialParams, SystemMaterial, Tx, col, el, icon, row, spacer, text};

pub(super) const MENU_WIDTH: f32 = 340.0;
/// Between the small shape and the card below it.
const GAP: f32 = 8.0;
/// How far a shoulder reaches along the top edge.
const SHOULDER: f32 = 8.0;

/// What is left of a square once a quarter circle is cut from its lower left corner, and from its lower right one.
static SHOULDER_LEFT: rune::Icon = rune::Icon { name: "lb-shoulder-left", view: 24.0, body: r#"<path fill="currentColor" d="M0 0H24V24A24 24 0 0 0 0 0Z"/>"# };
static SHOULDER_RIGHT: rune::Icon = rune::Icon { name: "lb-shoulder-right", view: 24.0, body: r#"<path fill="currentColor" d="M24 0H0V24A24 24 0 0 1 24 0Z"/>"# };

impl Island {
    /// Opens the menu, and takes the keys so Escape folds it.
    pub(super) fn open_menu(&mut self) {
        self.open_card(None);
        self.mode = Mode::Menu;
        super::with_handle(|h| h.request_keys());
    }

    /// The small shape was pressed: what is open folds, else the menu opens.
    fn press_small(&mut self) {
        if matches!(self.mode, Mode::Open | Mode::Menu) {
            self.fold();
        } else {
            self.open_menu();
        }
    }

    /// Starts talking to `bot`, and folds the menu.
    fn talk(&mut self, bot: String) {
        self.ask(Out::Talk { bot });
        self.fold();
    }
}

/// The curve between the screen's top edge and the small shape's side.
pub(super) fn shoulder(right: bool) -> El {
    icon(if right { &SHOULDER_RIGHT } else { &SHOULDER_LEFT }, SHOULDER).color(super::INK)
}

/// A card hung below the small shape. The desktop shows through it, blurred by the system and darkened enough to read
/// white words on; where the system blurs nothing, the darkening alone is drawn.
pub(super) fn dropped(key: &str, width: f32) -> El {
    card(key).w(width)
}

/// [`dropped`], as wide as what it holds.
pub(super) fn card(key: &str) -> El {
    col()
        .key(key.to_owned())
        .hit()
        .mt(GAP)
        .radius(16.0)
        .fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 0.55 })
        .border(1.0, white(0.14))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.3))
        .system_material_with(SystemMaterial::Popover, MaterialParams::new().macos_material(MacVisualEffectMaterial::HudWindow))
}

/// The small shape.
pub(super) fn small(st: &Island) -> El {
    let f = &st.feed;
    let h = small_height(f);
    let size = (h - 14.0).clamp(14.0, 28.0);
    let busy = f.cards.first().map(|c| &c.bot).or(f.work.first().map(|w| &w.bot));
    let mark = match (busy, f.choices.rest) {
        (None, Rest::App) => crate::app_icon::thumb(f.icon).map(|px| el().w(size + 2.0).h(size + 2.0).pixels(&px)),
        (bot, _) => bot.or(f.talk.as_ref()).map(|b| face(b, size)),
    };
    let (says, sign) = if !f.cards.is_empty() {
        let count = text(f.cards.len().to_string()).font(style(12.0, 600.0)).color(hex_amber());
        (plural!("island_summary", f.cards.len()), row().h(18.0).min_w(18.0).px(5.0).radius(9.0).center().fill(hex_amber().alpha(0.18)).child(count))
    } else if !f.work.is_empty() {
        let dot = |a: f32| el().w(4.5).h(4.5).radius(2.25).fill(white(a));
        (plural!("island_working_summary", f.work.len()), row().gap(4.0).center_y().child(dot(0.9)).child(dot(0.55)).child(dot(0.3)))
    } else {
        (t!("island_nothing_waits").to_owned(), icon(&MIC, 14.0).color(white(0.55)))
    };
    // While the person talks, that the microphone is on and for how long comes first.
    let (says, left, sign) = if f.live.is_some() {
        let glyph = if st.look.speaking { &AUDIO_LINES } else { &MIC };
        let clock = text(st.look.clock.clone()).font(style(13.0, 600.0)).color(Color::WHITE);
        (st.look.doing.to_owned(), Some(icon(glyph, 15.0).color(Color::WHITE)), clock)
    } else {
        (says, mark, sign)
    };
    let content = row().key("island-small").w_full().h(h).px(14.0).center_y().children(left).child(spacer()).child(sign);
    shape(f).role("button").label(says).child(content).on_press(pressed(|st: &mut Island, tx: &mut Tx| {
        st.press_small();
        tx.instant();
    }))
}

fn item(key: String) -> El {
    row().key(key).role("button").w_full().px(10.0).py(8.0).gap(10.0).radius(10.0).center_y().hover(white(0.08))
}

/// A row about a bot: its face, its name, and a line below the name.
fn about(key: String, bot: &Bot, line: String) -> El {
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text(bot.name.clone()).font(style(13.0, 600.0)).color(Color::WHITE).truncate())
        .child(text(line).font(style(12.0, 400.0)).color(white(0.65)).truncate());
    item(key).child(face(bot, 24.0)).child(words)
}

/// The menu's card.
pub(super) fn view(st: &Island) -> El {
    let f = &st.feed;
    let mut list = col().key("island-menu").w_full().px(6.0).py(6.0).gap(2.0);
    if f.cards.is_empty() && f.work.is_empty() {
        let words = text(t!("island_nothing_waits")).font(style(13.0, 400.0)).color(white(0.65));
        list = list.child(row().key("island-menu-none").w_full().px(10.0).py(8.0).child(words));
    }
    for c in &f.cards {
        let card = c.card.clone();
        list = list.child(
            about(format!("island-menu-card-{}", c.card), &c.bot, first_line(&c.question))
                .child(el().w(7.0).h(7.0).radius(3.5).fill(hex_amber()))
                .on_press(pressed(move |st: &mut Island, tx: &mut Tx| {
                    st.press_open(Some(card.clone()));
                    tx.instant();
                })),
        );
    }
    for w in &f.work {
        let chat = w.chat.clone();
        list = list.child(
            about(format!("island-menu-work-{}", w.bot.id), &w.bot, doing(w.screen).to_owned())
                .child(working_dot())
                .on_press(pressed(move |st: &mut Island, _| st.open_in_app(chat.clone()))),
        );
    }
    if let Some(bot) = f.talk.as_ref().filter(|_| f.live.is_none()) {
        let id = bot.id.clone();
        list = list.child(el().key("island-menu-rule").w_full().h(1.0).my(2.0).fill(white(0.1))).child(
            item("island-talk".into())
                .child(icon(&MIC, 15.0).color(white(0.8)))
                .child(text(t!("island_talk", bot = bot.name.clone())).font(style(13.0, 500.0)).color(Color::WHITE).truncate().min_w(0.0))
                .on_press(pressed(move |st: &mut Island, _| st.talk(id.clone()))),
        );
    }
    dropped("island-menu-card", MENU_WIDTH).child(list)
}

#[cfg(test)]
mod tests {
    use super::super::Feed;
    use super::*;

    fn at_rest() -> Island {
        let mut st = Island::new(None, 0);
        st.take(Feed { talk: Some(Bot { id: "b".into(), ..Bot::default() }), ..Feed::default() });
        st
    }

    #[test]
    fn a_strip_with_nothing_waiting_stays_at_rest_and_opens_to_its_menu() {
        let mut st = at_rest();
        assert_eq!(st.mode, Mode::Compact);
        st.press_small();
        assert_eq!(st.mode, Mode::Menu);
        st.press_small();
        assert_eq!(st.mode, Mode::Compact);
    }

    #[test]
    fn talking_from_the_menu_asks_the_app_and_folds_the_strip() {
        let mut st = at_rest();
        st.open_menu();
        st.talk("b".into());
        assert_eq!(st.asked, vec![Out::Talk { bot: "b".into() }]);
        assert_eq!(st.mode, Mode::Compact);
    }
}
