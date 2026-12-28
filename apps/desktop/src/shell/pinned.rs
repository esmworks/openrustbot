//! The pinned bots over the list, as tiles a line holds several of.

use super::*;

/// Faces per line of the pinned area: 96 points each, 4 apart, in the list's width less its margins.
pub(super) const TILE_W: f32 = 96.0;

pub(super) fn tiles_per_line(s: &Host) -> usize {
    (((s.sidebar_w() - 32.0 + 4.0) / (TILE_W + 4.0)) as usize).max(1)
}

/// The pinned bots as large faces above the sections, centred, a few to a line. With none pinned it shows only
/// while a bot is dragged, as the place to drop it.
pub(super) fn pinned_area(s: &Host, p: &Pal) -> El {
    let bots = pinned_bots(s);
    let dragging = s.dragging.is_some();
    if bots.is_empty() && !(dragging && s.drag_on()) {
        return el().key("pinned");
    }
    let mut area = col().key("pinned").w_full().py(4.0).px(8.0).gap(4.0);
    if bots.is_empty() {
        area = area.child(drop_hint(p, "pinned", t!("shell_pin_here")));
    } else {
        area = area.center_y();
    }
    let ids: Vec<String> = bots.iter().map(|b| b.id.clone()).collect();
    // The faces stand in a block as wide as its longest line, centred; a short last line starts at its left.
    let per_line = tiles_per_line(s);
    let across = per_line.min(bots.len().max(1));
    let block = across as f32 * TILE_W + (across as f32 - 1.0) * 4.0;
    let mut lines = col().key("pinned-block").w(block).gap(4.0);
    for (n, line) in bots.chunks(per_line).enumerate() {
        let mut tiles = row().key(format!("pinned-line-{n}")).w_full().gap(4.0);
        for (i, bot) in line.iter().enumerate() {
            let at = n * per_line + i;
            tiles = tiles.child(pinned_tile(s, p, bot, ids.get(at + 1).cloned()));
        }
        lines = lines.child(tiles);
    }
    if !bots.is_empty() {
        area = area.child(lines);
    }
    let whole = s.drop_at.as_ref() == Some(&DropAt { spot: Spot::Pinned, before: None, whole: true });
    let area = area.radius(16.0).fill(if whole { p.layer2 } else { Color::TRANSPARENT });
    drop_on_section(area, Spot::Pinned)
}

/// A pinned bot: its face at 68 points with its name under it, a dot for an unread answer at the top left, one for
/// a running turn at the bottom right, and a bell struck out at the top right while it is muted.
pub(super) fn pinned_tile(s: &Host, p: &Pal, bot: &Bot, next: Option<String>) -> El {
    let selected = match &s.screen {
        panels::Screen::Chat => s.open_bot_id() == Some(bot.id.as_str()),
        panels::Screen::Bot(id) => *id == bot.id,
        _ => false,
    };
    let chats = s.chats_of(&bot.id);
    let unread = s.bot_unread(&bot.id);
    let working = chats.iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some());
    let mut face = el().key("face").w(68.0).h(68.0).child(moving_face(s, bot, 68.0, doing(s, &bot.id, working), "tile"));
    if unread {
        face = face.child(
            el().key("unread")
                .label(t!("shell_unread_reply"))
                .pin(Some(-2.0), Some(-2.0), None, None)
                .w(10.0)
                .h(10.0)
                .radius(5.0)
                .fill(hex("#0ea5e9"))
                .border(2.0, p.bg_deep),
        );
    }
    if working {
        face = face.child(
            el().key("working")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(12.0)
                .h(12.0)
                .radius(6.0)
                .fill(hex("#10b981"))
                .border(2.0, p.bg_deep),
        );
    }
    if bot.paused == Some(true) {
        face = face.child(paused_badge(p, 20.0).pin(Some(-4.0), None, None, Some(-4.0)));
    }
    if s.is_muted(&bot.id) {
        face = face.child(muted_badge(p, 20.0).pin(None, Some(-4.0), Some(-4.0), None));
    }
    let at = |before: Option<String>| s.drop_at.as_ref() == Some(&DropAt { spot: Spot::Pinned, before, whole: false });
    let line = if at(Some(bot.id.clone())) {
        Some(Edge::Before)
    } else if next.is_none() && at(None) {
        Some(Edge::After)
    } else {
        None
    };
    let (id, menu_id) = (bot.id.clone(), bot.id.clone());
    let tile = col()
        .key(format!("tile-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .w(TILE_W)
        .px(6.0)
        .pt(8.0)
        .pb(6.0)
        .gap(2.0)
        .radius(16.0)
        .center_y()
        .fill(if selected { chosen(p) } else { Color::TRANSPARENT })
        .hover(if selected { chosen(p) } else { pointed(p) })
        .child(face)
        .child(text(bot.name.clone()).font(style(14.0, 500.0)).color(p.text).align(Align::Center).truncate().w_full())
        .on_press(move |s: &mut Host| match s.waiting(&id).map(|c| c.chat.clone()) {
            Some(chat) => s.open_waiting(&chat),
            None => s.open_bot_chat(&id),
        })
        .on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
            s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Bot(menu_id.clone()), at));
        })
        .opacity(if s.dragging.as_deref() == Some(bot.id.as_str()) { 0.4 } else { 1.0 })
        .children(line.map(|edge| drop_line(p, edge, true)));
    drop_on_item(drag_source(tile, &bot.id), Spot::Pinned, &bot.id, next, true)
}

pub(super) fn card_line(card: &protocol::Card) -> String {
    match &card.spec {
        protocol::CardSpec::Question { questions } => questions.first().map(|q| q.question.clone()).unwrap_or_default(),
        protocol::CardSpec::Form { title, .. } => title.clone(),
        _ => String::new(),
    }
}
