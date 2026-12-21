//! The dock's strip of faces, hung from the edge of the screen, and the two menus it opens beside it: the bots to add,
//! and what can be done with one that is there. Out of sight, only a thin line of it takes the pointer.

use super::choices::Side;
use super::{Beside, Dock, Face, Out, chat, state, wall};
use crate::glass::{dark, glass};
use crate::shell::{self, MAXIMIZE, PLUS, SLIDERS, X};
use crate::text::t;
use rune::{Color, El, PointerPress, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text};

/// A face's cell and the face in it, at a size of 100 percent. A drawn face fills about three quarters of its square.
const CELL: f32 = 44.0;
const FACE: f32 = 40.0;
const DOT: f32 = 10.0;
/// Around the cells.
const PAD: f32 = 5.0;
/// The strip's corners away from the edge.
const RADIUS: f32 = 18.0;
/// Between the strip and what is open beside it.
const GAP: f32 = 8.0;
const MENU_WIDTH: f32 = 240.0;
const MENU_FACE: f32 = 28.0;
/// How wide the strip is while out of sight: enough for the pointer to find at the edge of the screen, and no more, as
/// the presses there belong to the app under it.
const LINE: f32 = 3.0;

pub(super) fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub(super) fn white(a: f32) -> Color {
    Color::WHITE.alpha(a)
}

pub(super) fn amber() -> Color {
    shell::hex("#f59e0b")
}

/// The dock at its edge, and what is open beside it. Each is in the middle of the edge by itself, so the strip stays
/// where it is whatever opens.
pub(super) fn view(st: &Dock) -> El {
    let root = row().key("dock").w_full().h_full().gap(GAP);
    if !st.feed.choices.on {
        return root;
    }
    let beside = match &st.beside {
        Beside::Nothing => None,
        Beside::Add => Some(add_menu(st)),
        Beside::About(bot) => st.feed.faces.iter().find(|f| &f.bot.id == bot).map(about_menu),
        Beside::Chat(_) => chat::view(st),
    };
    let middle = |key: &str, x: El| row().key(key.to_owned()).h_full().center_y().child(x);
    let strip = middle("dock-strip-place", strip(st));
    let beside = beside.map(|x| middle("dock-beside", x));
    match st.feed.choices.side {
        Side::Left => root.child(strip).children(beside).child(spacer()),
        Side::Right => root.child(spacer()).children(beside).child(strip),
    }
}

fn scale(st: &Dock) -> f32 {
    f32::from(st.feed.choices.size) / 100.0
}

/// How tall the strip is with `faces` on it, the plus below them, in the room the dock has.
fn height(faces: usize, scale: f32) -> f32 {
    ((faces + 1) as f32 * CELL * scale + 2.0 * PAD).min(super::ROOM.1 - 2.0 * (wall::FLARE + 2.0))
}

fn strip(st: &Dock) -> El {
    let k = scale(st);
    let (cell, faces) = (CELL * k, &st.feed.faces);
    let tall = height(faces.len(), k);
    // One element in and out of sight, so that the pointer on it is followed through the change.
    let base = col().key("dock-strip").hit().h(tall).on_hover_change(|st: &mut Dock, inside, tx: &mut Tx| {
        st.point(inside);
        tx.request_poll();
    });
    if st.tucked {
        let asks = faces.iter().any(|f| f.asks);
        let ink = match (st.feed.choices.line, asks) {
            (false, _) => Color::TRANSPARENT,
            (true, true) => amber(),
            (true, false) => white(0.35),
        };
        return base.w(LINE).radius(LINE / 2.0).fill(ink);
    }
    let mut list = col().key("dock-faces").w(cell).grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
    for f in faces {
        list = list.child(one(st, f, cell, FACE * k));
    }
    let add = el()
        .key("dock-add")
        .role("button")
        .label(t!("dock_add"))
        .w(cell)
        .h(cell)
        .radius(12.0)
        .center()
        .fill(if st.beside == Beside::Add { white(0.14) } else { Color::TRANSPARENT })
        .hover(white(0.1))
        .child(icon(&PLUS, 16.0 * k).color(white(0.75)))
        .on_press(|st: &mut Dock, tx: &mut Tx| {
            st.toggle(Beside::Add);
            tx.request_poll();
            tx.instant();
        });
    // The corners at the edge are past it, so only the inner ones show round.
    let wide = cell + 2.0 * PAD + RADIUS;
    let base = match st.feed.choices.side {
        Side::Left => base.ml(-RADIUS).pl(PAD + RADIUS).pr(PAD),
        Side::Right => base.mr(-RADIUS).pr(PAD + RADIUS).pl(PAD),
    };
    let side = st.feed.choices.side;
    let edge = if side == Side::Left { RADIUS } else { wide - RADIUS };
    let outline = wall::outline(side, edge, wide - RADIUS, tall, RADIUS);
    // The outline draws the border too, as it leaves the box at the edge.
    glass(base.w(wide).py(PAD).radius(RADIUS)).border(0.0, Color::TRANSPARENT).child(outline).child(list).child(add)
}

fn one(st: &Dock, f: &Face, cell: f32, size: f32) -> El {
    let (id, about) = (f.bot.id.clone(), f.bot.id.clone());
    let on = matches!(&st.beside, Beside::Chat(b) | Beside::About(b) if *b == f.bot.id);
    let label = match state(f) {
        Some(state) => format!("{}, {state}", f.bot.name),
        None => f.bot.name.clone(),
    };
    // What waits on the person comes before what is only new, and that before work that goes on by itself.
    let dot = if f.asks {
        Some(amber())
    } else if f.unread {
        Some(shell::hex("#3b82f6"))
    } else {
        f.works.then(|| shell::hex("#10b981"))
    };
    // Its middle on the round of the face, up and out at one angle, so it stays there at every size.
    let off = size * 0.29;
    let (x, y) = (cell / 2.0 + off - DOT / 2.0, cell / 2.0 - off - DOT / 2.0);
    let dot = dot.map(|c| el().key("dot").absolute(x, y).w(DOT).h(DOT).radius(DOT / 2.0).fill(c).border(1.5, Color::BLACK.alpha(0.6)));
    el().key(format!("dock-face-{}", f.bot.id))
        .role("button")
        .label(label)
        .w(cell)
        .h(cell)
        .radius(12.0)
        .center()
        .fill(if on { white(0.14) } else { Color::TRANSPARENT })
        .hover(white(0.1))
        .child(shell::avatar(&f.bot, size))
        .children(dot)
        .on_press(move |st: &mut Dock, tx: &mut Tx| {
            st.toggle(Beside::Chat(id.clone()));
            tx.request_poll();
            tx.instant();
        })
        .on_secondary_press(move |st: &mut Dock, _: PointerPress, tx: &mut Tx| {
            st.toggle(Beside::About(about.clone()));
            tx.request_poll();
            tx.instant();
        })
}

fn menu(key: &str) -> El {
    dark(col().key(key.to_owned()).hit().w(MENU_WIDTH).padding(6.0).gap(2.0).radius(16.0))
}

fn item(key: String, lead: El, words: String) -> El {
    row()
        .key(key)
        .role("button")
        .w_full()
        .px(10.0)
        .py(5.0)
        .gap(8.0)
        .radius(10.0)
        .center_y()
        .hover(white(0.1))
        .child(lead)
        .child(text(words).font(style(13.0, 500.0)).color(Color::WHITE).truncate().min_w(0.0))
}

fn rule() -> El {
    el().key("dock-rule").w_full().h(1.0).my(2.0).fill(white(0.1))
}

fn glyph(what: &'static rune::Icon) -> El {
    // As wide as a face in the same menu, so the words of both start at one line.
    el().w(MENU_FACE).h(MENU_FACE).center().child(icon(what, 16.0).color(white(0.75)))
}

fn add_menu(st: &Dock) -> El {
    let mut list = col().key("dock-others").w_full().gap(2.0).max_h(320.0).scroll(ScrollSpec::default());
    if st.feed.others.is_empty() {
        let words = text(t!("dock_all_added")).font(style(13.0, 400.0)).color(white(0.65)).wrap();
        list = list.child(el().key("dock-all-added").w_full().px(10.0).py(8.0).child(words));
    }
    for bot in &st.feed.others {
        let id = bot.id.clone();
        list = list.child(item(format!("dock-other-{id}"), shell::avatar(bot, MENU_FACE), bot.name.clone()).on_press(move |st: &mut Dock, tx: &mut Tx| {
            st.ask(Out::Add { bot: id.clone() });
            tx.instant();
        }));
    }
    let settings = item("dock-settings".into(), glyph(&SLIDERS), t!("dock_settings").into()).on_press(|st: &mut Dock, tx: &mut Tx| {
        st.ask(Out::Settings);
        st.show_beside(Beside::Nothing);
        tx.request_poll();
        tx.instant();
    });
    menu("dock-add-menu").child(list).child(rule()).child(settings)
}

fn about_menu(f: &Face) -> El {
    let (open, change) = (f.bot.id.clone(), f.bot.id.clone());
    let guest = f.guest;
    let (what, words) = if guest { (&PLUS, t!("dock_keep")) } else { (&X, t!("dock_remove")) };
    let name = text(f.bot.name.clone()).font(style(12.0, 600.0)).color(white(0.65)).truncate();
    menu("dock-about-menu")
        .child(el().key("dock-about-name").w_full().px(10.0).pt(6.0).pb(2.0).child(name))
        .child(item("dock-about-open".into(), glyph(&MAXIMIZE), t!("dock_open").into()).on_press(move |st: &mut Dock, tx: &mut Tx| {
            st.ask(Out::Open { bot: open.clone(), chat: None });
            st.show_beside(Beside::Nothing);
            tx.request_poll();
            tx.instant();
        }))
        .child(item("dock-about-change".into(), glyph(what), words.into()).on_press(move |st: &mut Dock, tx: &mut Tx| {
            let bot = change.clone();
            st.ask(if guest { Out::Add { bot } } else { Out::Remove { bot } });
            st.show_beside(Beside::Nothing);
            tx.request_poll();
            tx.instant();
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_grows_with_its_bots_and_stays_within_its_room() {
        assert_eq!(height(1, 1.0), 2.0 * CELL + 2.0 * PAD);
        assert_eq!(height(2, 0.5) - height(1, 0.5), CELL * 0.5);
        assert_eq!(height(60, 1.6), super::super::ROOM.1 - 2.0 * (wall::FLARE + 2.0));
        // The largest strip and an open chat fit beside each other.
        assert!(CELL * 1.6 + 2.0 * PAD + GAP + chat::WIDTH <= super::super::ROOM.0);
    }
}
