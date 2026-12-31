//! The bot's panel on the right of its chat: its face, name and what it is for over two tabs. Activity holds its
//! routines in one card, its computer, its skills and place, and who else uses it; the library holds the files and
//! pages of this person's chats with it (`crate::library`). The tab last chosen is kept on this computer.

use super::*;
use rune_kit::SegmentedControl;

pub fn right_panel(s: &Host, p: &Pal) -> Option<El> {
    // A file open, shown or put aside, holds the right side; the bot's panel comes back once it is closed.
    if !s.panel_open || s.screen != panels::Screen::Chat || s.preview.is_some() {
        return None;
    }
    if let Some(members) = group::panel(s, p) {
        return Some(members);
    }
    let bot = s.store.bots().iter().find(|b| Some(b.id.as_str()) == s.panel_bot_id())?;
    // What the bot says it does, if it says: one line under its name, cut where the panel ends, so the routines and
    // the computer stay in sight; the bot's settings hold the whole of it.
    let about = bot.description.as_deref().map(|d| d.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|d| !d.is_empty());
    let edit_id = bot.id.clone();
    // The face itself opens the bot's settings; a pencil on it says so while the pointer is over it.
    let face = el()
        .key("panel-face")
        .role("button")
        .label(t!("shell_edit_bot"))
        .hover_group()
        .w(96.0)
        .h(96.0)
        .child(moving_face(s, bot, 96.0, doing(s, &bot.id, bot_working(s, &bot.id)), "panel"))
        .child(
            el().key("edit-mark")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(32.0)
                .h(32.0)
                .radius(16.0)
                .center()
                .fill(p.bg_base)
                .border(1.0, p.border)
                .group_opacity(0.0, 1.0)
                .child(icon(&PENCIL, 16.0).color(p.text)),
        )
        .on_press(move |s: &mut Host| s.open_bot(&edit_id));
    let head = col()
        .key("panel-head")
        .w_full()
        .items_center()
        .gap(6.0)
        .pt(28.0)
        .px(20.0)
        .child(face)
        .child(el().key("name-gap").h(2.0))
        .child(text(bot.name.clone()).font(style(20.0, 600.0)).color(p.text))
        .children(about.map(|a| text(a).font(style(14.0, 400.0)).color(p.muted).truncate().w_full().align(rune::Align::Center)));
    // The bot's computer, routines and skills are its owner's to work; a guest has what their own chats made.
    let guest = s.is_guest();
    let library = s.library_shown();
    let tabs = SegmentedControl::new(&[t!("shell_tab_activity"), t!("shell_tab_library")], Some(usize::from(library)))
        .label(t!("shell_tab_activity"))
        .as_tabs()
        .fit()
        .on_pick(|s: &mut Host, i, _: &mut Tx| s.show_library(i == 1))
        .build(&ui::tabs_kit(p));
    let tabs = row().key("panel-tabs").w_full().pt(20.0).center().child(tabs);
    let sections = if library {
        col().key("panel-sections").w_full().px(16.0).pt(16.0).pb(24.0).child(crate::library::view(s, p, &bot.id))
    } else {
        activity(s, p, bot)
    };
    Some(
        crate::wallpaper::pane(s, col().key("bot-panel").w(PANEL_W).h_full(), beside(s, p))
            .border_sides([0.0, 0.0, 0.0, 1.0], p.border_muted)
            .child(el().key("panel-drag").w_full().h(12.0).window_drag())
            .child(
                col().key("panel-scroll")
                    .w_full()
                    .grow(1.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(col().key("panel-body").w_full().child(head).children((!guest).then_some(tabs)).child(sections)),
            ),
    )
}

/// Adds the bot's routines to `sections`: their head with the button that makes one, and the list in one card.
fn routines_card(s: &Host, p: &Pal, bot: &Bot, routines: Vec<&protocol::Routine>, mut sections: El) -> El {
    let add_id = bot.id.clone();
    sections = sections.child(
        row()
            .key("routines-head")
            .w_full()
            .center_y()
            .child(text(t!("shell_routines")).font(style(14.0, 600.0)).color(p.text))
            .child(spacer())
            .child(
                row()
                    .key("routine-add")
                    .role("button")
                    .label(t!("shell_routine_add"))
                    .h(32.0)
                    .px(10.0)
                    .gap(6.0)
                    .radius(16.0)
                    .center_y()
                    .hover(p.layer2)
                    .child(icon(&PLUS, 16.0).color(p.text))
                    .child(text(t!("shell_routine")).font(style(14.0, 500.0)).color(p.text))
                    .on_press(move |s: &mut Host| s.open_routine(None, &add_id)),
            ),
    );
    let mut card = col().key("routines").w_full().radius(16.0).fill(soft(p));
    if routines.is_empty() {
        card = card.px(16.0).py(12.0).child(text(t!("shell_routines_none")).font(style(14.0, 400.0)).color(p.muted).wrap());
    }
    for (i, r) in routines.into_iter().enumerate() {
        let (run, toggle, open, bot_id) = (r.id.clone(), r.id.clone(), r.id.clone(), r.bot.clone());
        if i > 0 {
            card = card.child(el().key(format!("routine-line-{}", r.id)).w_full().px(16.0).child(el().key("line").w_full().h(1.0).fill(p.border_muted)));
        }
        card = card.child(
            row()
                .key(format!("routine-{}", r.id))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .center_y()
                .child(icon(&CLOCK, 16.0).color(p.muted))
                .child(
                    col()
                        .key("routine-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(r.name.clone()).font(style(14.0, 500.0)).color(p.text).truncate())
                        .child(text(routine_line(r, s.now_ms)).font(style(13.0, 400.0)).color(p.muted).truncate())
                        .role("button")
                        .label(t!("shell_routine_open", name = r.name))
                        .on_press(move |s: &mut Host| s.open_routine(Some(&open), &bot_id)),
                )
                .child(
                    el().key("routine-run")
                        .role("button")
                        .label(t!("shell_routine_run"))
                        .w(28.0)
                        .h(28.0)
                        .radius(14.0)
                        .center()
                        .hover(p.layer3)
                        .child(icon(&PLAY, 14.0).color(p.text))
                        .on_press(move |s: &mut Host| s.run_routine_in_chat(run.clone())),
                )
                .child(
                    switch(p, &format!("routine-on-{}", r.id), r.enabled)
                        .on_press(move |s: &mut Host| s.routine(toggle.clone(), "toggle")),
                ),
        );
    }
    sections = sections.child(card);
    sections
}

/// The activity tab: the bot's computer, how the assistant follows the person's work, the bot's routines in one card, its skills and place, and who else uses it.
fn activity(s: &Host, p: &Pal, bot: &Bot) -> El {
    let mut sections = col().key("panel-sections").w_full().px(16.0).pt(16.0).pb(24.0).gap(10.0);
    // The routines in one card, the soonest first.
    let mut routines: Vec<&protocol::Routine> = s.store.routines().iter().filter(|r| r.bot == bot.id && !r.follows_work).collect();
    routines.sort_by_key(|r| (!r.enabled, r.next_run_at.unwrap_or(i64::MAX)));
    // The bot's computer first, when it has one: one row with a small live picture of its screen that opens it full,
    // seen at a glance before the list of routines, which can run long.
    if let Some(computer) = crate::computer::card(s, p, bot) {
        sections = sections.child(computer).child(el().key("computer-gap").h(8.0));
    }
    sections = sections.children(crate::work_finder::panel_section(s, p, bot));
    // The assistant works by itself without a routine, so an empty list of them would only read as if it did not.
    if !(bot.assistant && routines.is_empty()) {
        if bot.assistant {
            sections = sections.child(el().key("work-gap").h(8.0));
        }
        sections = routines_card(s, p, bot, routines, sections);
    }
    sections = sections.children(crate::skills::section(s, p, bot)).children(crate::skills::facts(s, p, bot));
    // Who else may talk to it.
    if !bot.shares.is_empty() {
        sections = sections
            .child(el().key("shares-gap").h(8.0))
            .child(text(t!("shell_sharing")).font(style(14.0, 600.0)).color(p.text));
        for share in &bot.shares {
            let who = share.person.as_deref().map_or(t!("shell_share_everyone").to_owned(), |id| {
                s.people.iter().find(|x| x.id == id).map_or(t!("shell_share_someone").into(), |x| x.name.clone())
            });
            let level = if share.level == protocol::ShareLevel::Edit { t!("shell_share_edit") } else { t!("shell_share_talk") };
            sections = sections.child(
                row()
                    .key(format!("share-{who}"))
                    .w_full()
                    .gap(8.0)
                    .child(text(who).font(style(14.0, 500.0)).color(p.text).grow(1.0))
                    .child(text(level).font(style(13.0, 400.0)).color(p.muted)),
            );
        }
    }
    sections
}
