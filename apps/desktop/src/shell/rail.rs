//! The list folded to a column of faces, for a chat that wants the room: each bot's face alone, its name and last
//! words on the card beside it (`peek`), in the list's order with a short rule between its parts; the group chats
//! under them; the tools and the person at the foot, so folding the list hides nothing it holds. Its edge widens it
//! again.

use super::*;
use crate::prefs::SIDEBAR_RAIL;

/// A face's square in the column, and the face in it.
const CELL: f32 = 56.0;
const FACE: f32 = 42.0;

pub(super) fn rail(s: &Host, p: &Pal, leading: f32) -> El {
    let dragging = s.dragging.is_some();
    let groups = s.store.groups();
    let mut parts: Vec<El> = Vec::new();
    let mut sections = sections(s).into_iter();
    // Those waiting for an answer head the column, as they head the list; the pinned ones come next.
    if let Some((key, _, bots)) = sections.next().filter(|(_, _, bots)| !bots.is_empty()) {
        parts.push(stack(s, p, &key, bots, None));
    }
    let pinned = pinned_bots(s);
    if !pinned.is_empty() || (dragging && s.drag_on()) {
        parts.push(stack(s, p, "pinned", pinned, Some(Spot::Pinned)));
    }
    for (key, _, bots) in sections {
        let folder = groups.iter().any(|g| g.id == key);
        let spot = (folder || key == PRIVATE).then(|| Spot::Section(key.clone()));
        // An empty part shows only while a bot is dragged, as a place to drop it.
        if bots.is_empty() && !(dragging && spot.is_some()) {
            continue;
        }
        parts.push(stack(s, p, &key, bots, spot));
    }
    parts.extend(group::rail(s, p, CELL, FACE));
    let mut list = col().key("rail-list").w_full().pt(4.0).pb(12.0).items_center();
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            list = list.child(el().key(format!("rail-rule-{i}")).my(8.0).w(40.0).h(1.0).fill(p.border_muted));
        }
        list = list.child(part);
    }
    crate::wallpaper::pane(s, col().key("sidebar").w(SIDEBAR_RAIL).h_full(), p.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.border_muted)
        .child(top(s, p, leading))
        .child(
            col().key("sidebar-scroll")
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list)
                .on_secondary_press(|s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
                    s.menu = Some(ui::OpenMenu::at(ui::MenuFor::List, at));
                })
                .accepts_payload(|_: &Host, d: &DragPayload| d.is::<Dragged>())
                .on_payload_hover(|s: &mut Host, _: &rune::PayloadHover, _: &mut Tx| s.drop_at = None)
                .on_payload_drop(|s: &mut Host, _: &DragPayload, _: PointerEvent, _: &mut Tx| s.drop_at = None),
        )
        .child(foot(s, p))
        // Folded for a file, the list's width is not the person's to drag until the file is closed.
        .children((!s.folded_for_file()).then(sidebar_edge))
}

/// Room for the window's buttons, then the plus that makes a bot, a group chat or a folder, and the switch between
/// the person's own bots and the team's, one over the other.
fn top(s: &Host, p: &Pal, leading: f32) -> El {
    let mut top = col().key("sidebar-top").w_full().pb(4.0).gap(2.0).items_center();
    top = top.child(el().key("rail-drag").w_full().h(if leading > 0.0 { TOP_ROW } else { 12.0 }).window_drag());
    // The menu opens beside the column, level with the plus, since the column is narrower than the menu.
    let plus_y = if leading > 0.0 { TOP_ROW } else { 12.0 };
    // What the plus makes, a guest is refused.
    top = top.children((!s.is_guest()).then(|| icon_button(p, "new-bot", &PLUS, t!("shell_new"), s.screen == panels::Screen::NewBot).help(t!("shell_new")).on_press(
        move |s: &mut Host| {
            s.menu = Some(ui::OpenMenu { on: ui::MenuFor::New, x: s.from_start(SIDEBAR_RAIL + 4.0), y: plus_y, sub: false });
        },
    )));
    if let Some(shown) = s.shown_side() {
        for (side, key, words, what) in [(Side::Me, "side-me", t!("spaces_side_me"), &USER_ROUND), (Side::Team, "side-team", t!("spaces_side_team"), &USERS)] {
            let on = side == shown;
            let dot = (!on && s.side_unread(side)).then(|| el().key("side-dot").pin(Some(6.0), Some(6.0), None, None).w(6.0).h(6.0).radius(3.0).fill(p.accent));
            top = top.child(
                icon_button(p, key, what, words, on)
                    .role("radio")
                    .help(words)
                    .children(dot)
                    .on_press(move |s: &mut Host| s.show_side(side)),
            );
        }
    }
    top
}

/// The tools two to a row, then the person.
fn foot(s: &Host, p: &Pal) -> El {
    use crate::today::Tool;
    let mut foot = col().key("toolbar").w_full().pt(8.0).pb(8.0).gap(2.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted);
    for (n, pair) in Tool::of(s).chunks(2).enumerate() {
        let mut line = row().key(format!("tools-{n}")).gap(2.0);
        for &tool in pair {
            let on = s.screen == panels::Screen::Tool(tool);
            line = line.child(
                el().key(format!("tool-{}", tool.key()))
                    .role("button")
                    .label(tool.name())
                    .help(tool.name())
                    .w(40.0)
                    .h(40.0)
                    .radius(12.0)
                    .center()
                    .fill(if on { chosen(p) } else { Color::TRANSPARENT })
                    .hover(soft(p))
                    .child(icon(tool.icon(), 20.0).color(if on { p.text } else { p.muted }))
                    .on_press(move |s: &mut Host| s.open_tool(tool)),
            );
        }
        foot = foot.child(line);
    }
    foot.child(el().key("person-gap").h(4.0)).child(rail_person(s, p))
}

/// The bots of one part of the list, one face under the other; where the person arranges them (`spot`) a dragged bot
/// drops among them.
fn stack(s: &Host, p: &Pal, key: &str, bots: Vec<&Bot>, spot: Option<Spot>) -> El {
    let ids: Vec<String> = bots.iter().map(|b| b.id.clone()).collect();
    let mut faces = col().key(format!("rail-{key}")).gap(4.0).padding(2.0).items_center();
    for (i, bot) in bots.into_iter().enumerate() {
        faces = faces.child(face_cell(s, p, bot, spot.clone(), ids.get(i + 1).cloned()));
    }
    let Some(spot) = spot else {
        return faces;
    };
    if ids.is_empty() {
        faces = faces.child(el().key(format!("hint-{key}")).w(CELL).h(CELL).radius(16.0).border(1.0, p.border).border_dash(4.0, 4.0));
    }
    let whole = s.drop_at.as_ref() == Some(&DropAt { spot: spot.clone(), before: None, whole: true });
    drop_on_section(faces.radius(16.0).fill(if whole { p.layer2 } else { Color::TRANSPARENT }), spot)
}

/// A bot in the column: its face with the row's marks (an answer waiting or unread at the top left, a running turn at
/// the bottom right, paused or a failing routine at the bottom left, muted at the top right), its name on the card
/// beside it and read out.
fn face_cell(s: &Host, p: &Pal, bot: &Bot, spot: Option<Spot>, next: Option<String>) -> El {
    let selected = match &s.screen {
        panels::Screen::Chat => s.open_bot_id() == Some(bot.id.as_str()),
        panels::Screen::Bot(id) => *id == bot.id,
        _ => false,
    };
    let working = s.chats_of(&bot.id).iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some());
    let mut face = el().key("face").w(FACE).h(FACE).child(moving_face(s, bot, FACE, doing(s, &bot.id, working), "rail"));
    let dot = |key: &str, color: Color| el().key(key.to_owned()).pin(Some(-2.0), Some(-2.0), None, None).w(10.0).h(10.0).radius(5.0).fill(color).border(2.0, p.bg_deep);
    if s.waiting(&bot.id).is_some() {
        face = face.child(dot("waiting", hex("#f59e0b")).label(t!("shell_section_waiting")));
    } else if s.bot_unread(&bot.id) {
        face = face.child(dot("unread", hex("#0ea5e9")).label(t!("shell_unread_reply")));
    }
    if working {
        face = face.child(el().key("working").pin(None, None, Some(-2.0), Some(-2.0)).w(12.0).h(12.0).radius(6.0).fill(hex("#10b981")).border(2.0, p.bg_deep));
    }
    if bot.paused == Some(true) {
        face = face.child(paused_badge(p, 16.0).pin(Some(-3.0), None, None, Some(-3.0)));
    } else if s.bot_routine_failing(&bot.id) {
        face = face.child(
            el().key("routine-failing")
                .label(t!("shell_routine_failing"))
                .pin(Some(-2.0), None, None, Some(-2.0))
                .w(12.0)
                .h(12.0)
                .radius(6.0)
                .fill(p.danger)
                .border(2.0, p.bg_deep),
        );
    }
    if s.is_muted(&bot.id) {
        face = face.child(muted_badge(p, 16.0).pin(None, Some(-3.0), Some(-3.0), None));
    }
    let line = spot.as_ref().and_then(|spot| {
        let at = |before: Option<String>| s.drop_at.as_ref() == Some(&DropAt { spot: spot.clone(), before, whole: false });
        if at(Some(bot.id.clone())) {
            Some(Edge::Before)
        } else if next.is_none() && at(None) {
            Some(Edge::After)
        } else {
            None
        }
    });
    let (id, menu_id) = (bot.id.clone(), bot.id.clone());
    let cell = el()
        .key(Peek::Bot(bot.id.clone()).key())
        .role("button")
        .label(bot.name.clone())
        .w(CELL)
        .h(CELL)
        .radius(16.0)
        .center()
        .fill(if selected { chosen(p) } else { Color::TRANSPARENT })
        .hover(if selected { chosen(p) } else { pointed(p) })
        .child(face)
        .on_press(move |s: &mut Host| match s.waiting(&id).map(|c| c.chat.clone()) {
            Some(chat) => s.open_waiting(&chat),
            None => s.open_bot_chat(&id),
        })
        .on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
            s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Bot(menu_id.clone()), at));
        })
        .opacity(if s.dragging.as_deref() == Some(bot.id.as_str()) { 0.4 } else { 1.0 })
        .children(line.map(|edge| drop_line(p, edge, false)));
    let cell = peeks(s, drag_source(cell, &bot.id), Peek::Bot(bot.id.clone()), &bot.name);
    match spot {
        Some(spot) => drop_on_item(cell, spot, &bot.id, next, false),
        None => cell,
    }
}
