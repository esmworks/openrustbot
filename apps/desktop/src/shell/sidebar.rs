//! The left column: the bots by section, each row with its face and last words, the toolbar, dragging bots
//! between sections, and a paused bot's bar.

use super::*;

/// The list's sections as shown, in order: waiting bots first, then the team spaces, the folders, the person's own and
/// those shared with them, each narrowed by the search and the unread switch. With the list on one side ("Ben" or
/// "Takım"), the other side's sections and bots are left out.
pub(crate) fn sections(s: &Host) -> Vec<(String, String, Vec<&Bot>)> {
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let side = s.shown_side();
    let live = |b: &&Bot| {
        b.archived != Some(true)
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
            && side.is_none_or(|x| s.side_of(b) == x)
    };
    let on = |x: Side| side.is_none_or(|y| y == x);
    let groups = s.store.groups();
    let mut sections: Vec<(String, String, Vec<&Bot>)> = Vec::new();
    // A bot that waits for an answer leaves its place for the top of the list.
    let waits = |b: &Bot| s.waiting(&b.id).is_some();
    // So does a pinned bot, for the faces above the sections.
    let placed = |b: &&Bot| live(b) && !waits(b) && !s.is_pinned(&b.id);
    let in_section = |key: &str| s.in_order(s.store.bots().iter().filter(placed).filter(|b| s.section_of(b) == key).collect());
    sections.push((
        "waiting".into(),
        t!("shell_section_waiting").into(),
        s.store.bots().iter().filter(live).filter(|b| waits(b)).collect(),
    ));
    let spaces = groups.iter().filter(|g| g.kind.is_some() && on(Side::Team) && s.lists_space(g));
    let folders = groups.iter().filter(|g| g.kind.is_none() && on(Side::Me));
    for g in spaces.chain(folders) {
        sections.push((g.id.clone(), g.name.clone(), in_section(&g.id)));
    }
    let loose = if on(Side::Me) { in_section(PRIVATE) } else { Vec::new() };
    let shared = if on(Side::Team) { in_section("shared") } else { Vec::new() };
    let alone = sections.iter().all(|(_, _, b)| b.is_empty()) && shared.is_empty();
    if on(Side::Me) {
        sections.push((PRIVATE.into(), if alone { String::new() } else { t!("shell_section_private").into() }, loose));
    }
    sections.push(("shared".into(), t!("shell_section_shared").into(), shared));
    sections
}

/// The pinned bots as the faces at the top show them: those the list's search and unread switch leave, in the
/// person's order, without those waiting for an answer, which head the list instead.
pub(crate) fn pinned_bots(s: &Host) -> Vec<&Bot> {
    let side = s.shown_side();
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let shown = s.store.bots().iter().filter(|b| {
        b.archived != Some(true)
            && s.is_pinned(&b.id)
            && s.waiting(&b.id).is_none()
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
            && side.is_none_or(|x| s.side_of(b) == x)
    });
    s.in_order(shown.collect())
}

/// The bots in the list's order, for ⌘1–9 and ⌘⇧[ ]: those waiting, the pinned ones, then the sections.
pub(crate) fn bot_order(s: &Host) -> Vec<String> {
    let mut sections = sections(s).into_iter();
    let waiting = sections.next().into_iter().flat_map(|(_, _, bots)| bots);
    let rest = sections.flat_map(|(_, _, bots)| bots);
    waiting.chain(pinned_bots(s)).chain(rest).map(|b| b.id.clone()).collect()
}

pub fn sidebar(s: &Host, p: &Pal, leading: f32) -> El {
    if s.rail() {
        return rail(s, p, leading);
    }
    let top = strip(s, p, leading);
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let live = |b: &&Bot| {
        b.archived != Some(true)
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
    };
    let groups = s.store.groups();
    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).children(crate::spaces::switch(s, p));
    let sections = sections(s);
    let dragging = s.dragging.is_some();
    let narrowed = !s.drag_on();
    for (key, name, bots) in sections {
        let folder = groups.iter().any(|g| g.id == key);
        // A space takes bots from the other side of the list, which a drag cannot reach, so it offers to add them.
        let adds = groups.iter().any(|g| g.id == key && g.kind.is_some()) && !s.space_candidates(&key).is_empty();
        // A section a bot can be dropped in; the waiting and shared ones are not the person's to arrange.
        let spot = (folder || key == PRIVATE).then(|| Spot::Section(key.clone()));
        // An empty folder stays, to drop bots in; "Özel" shows empty only while a bot is dragged or beside folders.
        let keep = !narrowed && (folder || (key == PRIVATE && (dragging || groups.iter().any(|g| g.kind.is_none()))));
        if bots.is_empty() && !keep {
            if key == "waiting" {
                list = list.child(pinned_area(s, p));
            }
            continue;
        }
        if !name.is_empty() {
            let mut heading = row()
                .key(format!("section-{key}"))
                .px(16.0)
                .pt(12.0)
                .pb(4.0)
                .gap(6.0)
                .center_y()
                .child(text(name).font(style(13.0, 600.0)).color(p.muted).truncate())
                .children(adds.then(spacer))
                .children(adds.then(|| crate::space_pick::add_button(p, &key)))
                .children((key == "waiting").then(|| {
                    el().key("waiting-count")
                        .px(6.0)
                        .h(16.0)
                        .radius(8.0)
                        .fill(hex("#f59e0b"))
                        .center()
                        .child(text(bots.len().to_string()).font(style(10.0, 700.0)).color(hex("#000000")))
                }));
            if folder {
                let group = key.clone();
                heading = heading.on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
                    s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Group(group.clone()), at));
                });
            }
            list = list.child(heading);
        }
        let ids: Vec<String> = bots.iter().map(|b| b.id.clone()).collect();
        let mut rows = col().key(format!("rows-{key}")).w_full();
        for (i, bot) in bots.into_iter().enumerate() {
            rows = rows.child(bot_row(s, p, bot, spot.clone(), ids.get(i + 1).cloned()));
        }
        if let Some(spot) = &spot {
            if ids.is_empty() {
                if adds && !dragging {
                    rows = rows.child(crate::space_pick::add_hint(p, &key));
                } else {
                    let words = if dragging { t!("shell_drop_here") } else { t!("shell_drag_here") };
                    rows = rows.child(drop_hint(p, &key, words));
                }
            }
            let whole = s.drop_at.as_ref() == Some(&DropAt { spot: spot.clone(), before: None, whole: true });
            let boxed = col()
                .key(format!("section-box-{key}"))
                .w_full()
                .radius(16.0)
                .fill(if whole { p.layer2 } else { Color::TRANSPARENT })
                .child(rows);
            list = list.child(drop_on_section(boxed, spot.clone()));
        } else {
            list = list.child(rows);
        }
        if key == "waiting" {
            list = list.child(pinned_area(s, p));
        }
    }
    // The group chats come under the bots, each on its side.
    list = list.children(group::section(s, p));
    let any = s.store.bots().iter().any(|b| b.archived != Some(true));
    if !any {
        list = list.child(
            col()
                .key("no-bots")
                .mx(4.0)
                .mt(24.0)
                .padding(24.0)
                .gap(12.0)
                .radius(16.0)
                .border(1.0, p.border)
                .center()
                .child(text(t!("shell_no_bots")).color(p.muted))
                .children((!s.is_guest()).then(|| {
                    button(p, "first-bot", t!("shell_first_bot"), Variant::Neutral, None, true)
                        .on_press(|s: &mut Host, tx: &mut Tx| s.open_new_bot_box(tx))
                })),
        );
    } else if s.only_unread && !s.store.bots().iter().filter(live).any(|_| true) {
        list = list.child(empty_line(p, t!("shell_no_unread")));
    } else if wanted.is_some() && !s.store.bots().iter().filter(live).any(|_| true) {
        list = list.child(empty_line(p, t!("shell_no_bot_named")));
    }
    crate::wallpaper::pane(s, col().key("sidebar").w(s.sidebar_w()).h_full(), p.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.border_muted)
        .child(top)
        .child(
            col().key("sidebar-scroll")
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list)
                .on_secondary_press(|s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
                    s.menu = Some(ui::OpenMenu::at(ui::MenuFor::List, at));
                })
                // Over no row and no section a drop does nothing, and no line shows where it would land.
                .accepts_payload(|_: &Host, d: &DragPayload| d.is::<Dragged>())
                .on_payload_hover(|s: &mut Host, _: &rune::PayloadHover, _: &mut Tx| s.drop_at = None)
                .on_payload_drop(|s: &mut Host, _: &DragPayload, _: PointerEvent, _: &mut Tx| s.drop_at = None),
        )
        .child(toolbar(s, p))
        .child(person(s, p))
        .child(sidebar_edge())
}

/// The bar under the list: the day, tasks, meetings, apps and discovery, each a page of the main area. A tile shows
/// only its icon; its name is in the tooltip and read out.
pub(super) fn toolbar(s: &Host, p: &Pal) -> El {
    use crate::today::Tool;
    let mut bar = row().key("toolbar").w_full().px(8.0).pt(6.0).pb(4.0).gap(2.0).border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted);
    for &tool in Tool::of(s) {
        let what = tool.icon();
        let on = s.screen == panels::Screen::Tool(tool);
        bar = bar.child(
            el().key(format!("tool-{}", tool.key()))
                .role("button")
                .label(tool.name())
                .help(tool.name())
                .grow(1.0)
                .min_w(0.0)
                .h(40.0)
                .radius(12.0)
                .center()
                .fill(if on { chosen(p) } else { Color::TRANSPARENT })
                .hover(soft(p))
                .child(icon(what, 20.0).color(if on { p.text } else { p.muted }))
                .on_press(move |s: &mut Host| s.open_tool(tool)),
        );
    }
    bar
}

/// The height of the top rows (the list's, the chat's, a page's), and of the window's titlebar band the traffic
/// lights are centred in, so they line up with the rows' buttons.
pub const TOP_ROW: f32 = 56.0;

/// The list's far edge, dragged to widen or narrow the list, or far enough left to fold it to its faces; a double
/// click gives it its first width back.
pub(super) fn sidebar_edge() -> El {
    use crate::prefs::{SIDEBAR, sidebar_width};
    el().key("sidebar-edge")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(6.0)
        .cursor(rune::Cursor::ResizeColumn)
        .help(t!("shell_sidebar_resize"))
        .on_drag(|s: &mut Host, d: &mut rune::Drag, tx: &mut Tx| {
            tx.instant();
            match d.phase {
                rune::Phase::Down => d.data = s.sidebar_w(),
                rune::Phase::Move => {
                    s.prefs.sidebar = sidebar_width(d.data + crate::text::along(d.dx));
                    // The folded list has no search field or unread switch to show them by, so it lists every bot.
                    if s.prefs.rail() {
                        s.bot_search = None;
                        s.only_unread = false;
                    }
                }
                rune::Phase::Up if d.cancelled() => s.prefs.sidebar = d.data,
                rune::Phase::Up => s.save_prefs(),
            }
        })
        .on_double_press(|s: &mut Host, tx: &mut Tx| {
            tx.instant();
            s.prefs.sidebar = SIDEBAR;
            s.save_prefs();
        })
}

pub(super) fn empty_line(p: &Pal, words: &str) -> El {
    el().key("list-empty").px(16.0).pt(16.0).child(text(words.to_owned()).font(style(14.0, 400.0)).color(p.muted))
}

/// The list's top, beside the window's buttons: a field that narrows the list to names, the switch to only unread bots, and a
/// new bot. Settings are in the person's menu and on ⌘,.
pub(super) fn strip(s: &Host, p: &Pal, leading: f32) -> El {
    let mut top = row().key("sidebar-top").h(TOP_ROW).w_full().pl(leading.max(12.0) + 4.0).pr(10.0).gap(2.0).center_y();
    if let Some(edit) = &s.bot_search {
        let field = text_input(edit, type_::BODY)
            .key("bot-search-input")
            .label(t!("shell_bot_search"))
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(p.text)
            .placeholder(t!("shell_bot_search"), p.faint)
            .on_edit(|s: &mut Host| match &mut s.bot_search {
                Some(edit) => edit,
                None => &mut s.stray_edit,
            })
            .on_input_key(|s: &mut Host, ev: &rune::KeyEvent, _: &mut Tx| {
                if ev.key != rune::Key::Escape {
                    return false;
                }
                s.bot_search = None;
                true
            });
        let pill = row()
            .key("bot-search")
            .h(40.0)
            .grow(1.0)
            .min_w(0.0)
            .pl(14.0)
            .pr(4.0)
            .gap(4.0)
            .radius(20.0)
            .fill(soft(p))
            .center_y()
            .child(field)
            .child(
                icon_button(p, "bot-search-close", &X, t!("shell_search_close"), false)
                    .on_press(|s: &mut Host| s.bot_search = None),
            );
        return top.child(pill);
    }
    top = top
        .window_drag()
        .child(spacer());
    let (unread_on, unread_label) =
        if s.only_unread { (true, t!("shell_unread_all")) } else { (false, t!("shell_unread_only")) };
    top.child(icon_button(p, "bot-search-open", &SEARCH, t!("shell_search"), false).on_press(|s: &mut Host, tx: &mut Tx| {
        s.bot_search = Some(TextEdit::new(""));
        tx.focus("bot-search-input", false);
    }))
    .child(
        icon_button(p, "only-unread", &CIRCLE_DOT, unread_label, unread_on)
            .on_press(|s: &mut Host| s.only_unread = !s.only_unread),
    )
    // A group chat is made here too: its section shows only once there is one. A guest is refused all it makes.
    .children((!s.is_guest()).then(|| icon_button(p, "new-bot", &PLUS, t!("shell_new"), s.screen == panels::Screen::NewBot).on_press(|s: &mut Host| {
        let right = s.sidebar_w() - 236.0;
        s.menu = Some(ui::OpenMenu { on: ui::MenuFor::New, x: s.from_start(right.max(8.0)), y: TOP_ROW - 6.0, sub: false });
    })))
}

/// A bot's row. In a section the person arranges (`spot`), a dragged bot dropped on it goes before it or, on its
/// lower half, before `next`.
pub(super) fn bot_row(s: &Host, p: &Pal, bot: &Bot, spot: Option<Spot>, next: Option<String>) -> El {
    let selected = match &s.screen {
        panels::Screen::Chat => s.open_bot_id() == Some(bot.id.as_str()),
        panels::Screen::Bot(id) => *id == bot.id,
        panels::Screen::Settings | panels::Screen::NewBot | panels::Screen::Group(_) | panels::Screen::Routine | panels::Screen::Tool(_) => false,
    };
    let chats = s.chats_of(&bot.id);
    let unread = s.bot_unread(&bot.id);
    let working = chats.iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some());
    let waiting = s.waiting(&bot.id);
    let last = s.bot_last(&bot.id);
    // Tight rows leave out the last message, so more bots fit on a small screen.
    let compact = s.prefs.density == crate::prefs::Density::Compact;
    let side = if compact { 26.0 } else { 38.0 };
    let mut face = el().key("face").w(side).h(side).child(moving_face(s, bot, side, doing(s, &bot.id, working), "row"));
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
    let time = last.map(|m| {
        text(short_time(m.created_at, s.now_ms))
            .font(style(13.0, if unread { 600.0 } else { 400.0 }))
            .color(if unread { p.text } else { p.muted })
    });
    let name = row()
        .key("name-line")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(bot.name.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
        .children(crate::servers::linked::badge(s, p, &bot.id))
        .child(spacer())
        .children(s.is_muted(&bot.id).then(|| el().key("muted").label(t!("shell_muted")).child(icon(&BELL_OFF, 14.0).color(p.muted))))
        .children(time)
        .children((compact && unread).then(|| el().key("unread").w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9"))));
    let second = match waiting {
        _ if compact => None,
        Some(card) => Some(
            row()
                .key("preview")
                .w_full()
                .gap(4.0)
                .child(text(t!("shell_reply")).font(style(14.0, 600.0)).color(hex("#f59e0b")))
                .child(text(card_line(card)).font(style(14.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0)),
        ),
        None => {
            // Someone the bot's chat is shared with writes in it now.
            let typing = chats.iter().find_map(|c| crate::typing_line::words(s, &c.id));
            let color = if typing.is_some() { p.success } else if unread { p.text } else { p.muted };
            let mut line = row().key("preview").w_full().gap(8.0).center_y().child(
                text(typing.unwrap_or_else(|| crate::text::own(s.bot_words(bot))))
                    .font(style(14.0, if unread { 500.0 } else { 400.0 }))
                    .color(color)
                    .truncate()
                    .shrink()
                    .min_w(0.0)
                    .grow(1.0),
            );
            if unread {
                line = line.child(el().key("unread").w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9")));
            }
            Some(line)
        }
    };
    let (id, menu_id) = (bot.id.clone(), bot.id.clone());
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
    let shown = row()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .w_full()
        .px(12.0)
        .py(if compact { 4.0 } else { 6.0 })
        .gap(if compact { 10.0 } else { 12.0 })
        .radius(16.0)
        .center_y()
        .fill(if selected { chosen(p) } else { Color::TRANSPARENT })
        .hover(if selected { chosen(p) } else { pointed(p) })
        .child(face)
        .child(col().key("words").grow(1.0).min_w(0.0).gap(1.0).child(name).children(second))
        .on_press(move |s: &mut Host| match s.waiting(&id).map(|c| c.chat.clone()) {
            Some(chat) => s.open_waiting(&chat),
            None => s.open_bot_chat(&id),
        })
        .on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
            s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Bot(menu_id.clone()), at));
        })
        .opacity(if s.dragging.as_deref() == Some(bot.id.as_str()) { 0.4 } else { 1.0 })
        .children(line.map(|edge| drop_line(p, edge, false)));
    let shown = drag_source(shown, &bot.id);
    match spot {
        Some(spot) => drop_on_item(shown, spot, &bot.id, next, false),
        None => shown,
    }
}

/// Starts a drag of `bot` from `el`, while the list shows everything.
pub(super) fn drag_source(el: El, bot: &str) -> El {
    let (id, start) = (bot.to_owned(), bot.to_owned());
    el.on_drag_payload(move |s: &Host| s.drag_on().then(|| DragPayload::new(Dragged(id.clone()))))
        .on_payload_drag_start(move |s: &mut Host, _: &DragPayload, _: &mut Tx| s.dragging = Some(start.clone()))
        .on_payload_drag_end(|s: &mut Host, _: rune::PayloadDragOutcome, _: &mut Tx| {
            s.dragging = None;
            s.drop_at = None;
        })
}

/// Where a drop on the bot `bot` in `spot` goes: before it on its first half, before `next` on the other. Tiles
/// split `across`, rows down.
pub(super) fn drop_before(ev: &PointerEvent, bot: &str, next: &Option<String>, across: bool) -> Option<String> {
    let first = if across { (ev.x < ev.w / 2.0) != crate::text::rtl() } else { ev.y < ev.h / 2.0 };
    if first { Some(bot.to_owned()) } else { next.clone() }
}

/// Lets `el`, the bot `bot` in `spot`, take a dragged bot before or after it.
pub(super) fn drop_on_item(el: El, spot: Spot, bot: &str, next: Option<String>, across: bool) -> El {
    let (take, hover, drop) = (spot.clone(), spot.clone(), spot);
    let (bot_h, next_h, bot_d) = (bot.to_owned(), next.clone(), bot.to_owned());
    el.accepts_payload(move |s: &Host, d: &DragPayload| d.downcast_ref::<Dragged>().is_some_and(|d| s.may_put(&d.0, &take)))
        .on_payload_hover(move |s: &mut Host, h: &rune::PayloadHover, _: &mut Tx| {
            if let Some(at) = h.point().filter(|_| !h.left()) {
                let before = drop_before(&at, &bot_h, &next_h, across);
                s.drop_at = Some(DropAt { spot: hover.clone(), before, whole: false });
            }
        })
        .on_payload_drop(move |s: &mut Host, d: &DragPayload, at: PointerEvent, _: &mut Tx| {
            if let Some(d) = d.downcast_ref::<Dragged>() {
                let before = drop_before(&at, &bot_d, &next, across);
                s.put_bot(d.0.clone(), drop.clone(), before);
            }
        })
}

/// Lets a section's box take a dragged bot over its empty part, as its last.
pub(super) fn drop_on_section(el: El, spot: Spot) -> El {
    let (take, hover, drop) = (spot.clone(), spot.clone(), spot);
    el.accepts_payload(move |s: &Host, d: &DragPayload| d.downcast_ref::<Dragged>().is_some_and(|d| s.may_put(&d.0, &take)))
        .on_payload_hover(move |s: &mut Host, h: &rune::PayloadHover, _: &mut Tx| {
            if !h.left() {
                s.drop_at = Some(DropAt { spot: hover.clone(), before: None, whole: true });
            }
        })
        .on_payload_drop(move |s: &mut Host, d: &DragPayload, _: PointerEvent, _: &mut Tx| {
            if let Some(d) = d.downcast_ref::<Dragged>() {
                s.put_bot(d.0.clone(), drop.clone(), None);
            }
        })
}

/// Over the composer of a paused bot's chat: what is written waits, and a way to resume it for who may.
pub(crate) fn paused_bar(s: &Host, p: &Pal) -> Option<El> {
    let bot = s.store.bots().iter().find(|b| Some(b.id.as_str()) == s.open_bot_id() && b.paused == Some(true))?;
    let id = bot.id.clone();
    let resume = s.can_change(bot).then(|| {
        row()
            .key("paused-resume")
            .role("button")
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .radius(8.0)
            .center_y()
            .fill(p.layer3)
            .hover(p.layer2)
            .child(icon(&PLAY, 14.0).color(p.text))
            .child(text(t!("shell_resume")).font(style(13.0, 500.0)).color(p.text))
            .on_press(move |s: &mut Host| s.pause_from_list(id.clone(), false))
    });
    Some(
        row()
            .key("paused-bar")
            .mx(16.0)
            .mb(8.0)
            .px(12.0)
            .py(8.0)
            .gap(10.0)
            .radius(12.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(icon(&PAUSE, 16.0).color(p.muted))
            .child(
                text(t!("shell_paused_note", bot = bot.name))
                    .font(style(13.0, 400.0))
                    .color(p.muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .children(resume),
    )
}

/// The mark of a paused bot, on the lower left of its face.
pub(super) fn paused_badge(p: &Pal, side: f32) -> El {
    face_badge(p, "paused", t!("shell_paused"), &PAUSE, side)
}

/// The mark of a muted bot, on the upper right of its face where no line of words beside it has room for one.
pub(super) fn muted_badge(p: &Pal, side: f32) -> El {
    face_badge(p, "muted", t!("shell_muted"), &BELL_OFF, side)
}

fn face_badge(p: &Pal, key: &str, label: &str, what: &'static Icon, side: f32) -> El {
    el().key(key.to_owned())
        .label(label.to_owned())
        .w(side)
        .h(side)
        .radius(side / 2.0)
        .fill(p.bg_base)
        .border(1.0, p.border)
        .center()
        .child(icon(what, side * 0.6).color(p.muted))
}

/// Which side of a bot a dropped bot would land on.
#[derive(Clone, Copy)]
pub(super) enum Edge {
    Before,
    /// After the last one.
    After,
}

/// The 2 point line where a dropped bot would go: across a row, or down the side of a face.
pub(super) fn drop_line(p: &Pal, edge: Edge, down: bool) -> El {
    let line = el().key("drop-line").radius(1.0).fill(p.text);
    match (edge, down) {
        (Edge::Before, true) => line.pin(Some(-3.0), Some(8.0), None, Some(8.0)).w(2.0),
        (Edge::After, true) => line.pin(None, Some(8.0), Some(-3.0), Some(8.0)).w(2.0),
        (Edge::Before, false) => line.pin(Some(8.0), Some(-1.0), Some(8.0), None).h(2.0),
        (Edge::After, false) => line.pin(Some(8.0), None, Some(8.0), Some(-1.0)).h(2.0),
    }
}

/// A dashed box in an empty section, or where pinned faces would be while a bot is dragged.
pub(super) fn drop_hint(p: &Pal, key: &str, words: &str) -> El {
    el().key(format!("hint-{key}"))
        .mx(8.0)
        .my(4.0)
        .px(12.0)
        .py(12.0)
        .radius(16.0)
        .border(1.0, p.border)
        .border_dash(4.0, 4.0)
        .center()
        .child(text(words.to_owned()).font(style(12.0, 400.0)).color(p.muted))
}
