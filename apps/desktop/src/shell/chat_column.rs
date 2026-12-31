//! The middle column: the chat's header with its menu of the bot's chats, an empty chat's welcome, the drop
//! overlay, and the lines the chat draws between messages.

use super::*;

pub fn header(s: &Host, p: &Pal) -> El {
    let bot = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id));
    let chat = s.chat.as_deref().and_then(|c| s.store.chats().iter().find(|x| x.id == c));
    // Three columns: the two sides share what is left equally, so the bot's chip stays in the middle.
    let mut left = row().key("head-left").grow(1.0).w(0.0).min_w(0.0).gap(8.0).center_y();
    if !s.connected {
        left = left.child(text(t!("shell_connecting")).font(style(13.0, 400.0)).color(p.muted));
    }
    // A narrow chat keeps the bot and the header's buttons whole, leaving out the plan's use and then the model rather
    // than squeezing them to empty pills.
    let stage = s.stage_w();
    let full = stage >= super::fit::HEADER_FULL;
    // How much of the Claude plan is used, in the side that is otherwise empty, so the model's name keeps its room.
    if let Some(bot) = bot.filter(|_| s.connected && full) {
        left = left.children(crate::plan_meter::chip(s, p, bot));
    }
    let mut middle = row().key("head-middle").min_w(0.0).shrink().center_y();
    let group = group::open(s);
    if let Some(chat) = group {
        middle = middle.child(group::chip(s, p, chat));
    }
    let pair = crate::chat_marks::pair_chip(s, p);
    let between = pair.is_some();
    middle = middle.children(pair);
    if let Some(bot) = bot.filter(|_| !between) {
        // Only the bot's name: the chat's title is in the menu the chip opens, and beside the name it crowded the
        // centre and read as part of it.
        let mark = chat.and_then(|c| c.icon.clone());
        middle = middle.child(
            row()
                .key("bot-chip")
                .role("button")
                .label(t!("shell_bot_chats", bot = bot.name))
                .h(40.0)
                .min_w(0.0)
                .shrink()
                .pl(6.0)
                .pr(12.0)
                .gap(8.0)
                .radius(20.0)
                .center_y()
                .fill(if s.chats_menu { p.layer3 } else { p.layer1 })
                .border(1.0, p.border)
                .hover(p.layer2)
                .child(moving_face(s, bot, 28.0, doing(s, &bot.id, bot_working(s, &bot.id)), "header"))
                .child(text(bot.name.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
                .children(mark.map(|m| text(m).font(style(15.0, 400.0))))
                .child(icon(&CHEVRON_DOWN, 16.0).color(p.muted))
                .on_press(|s: &mut Host| {
                    let open = !s.chats_menu;
                    s.close_chats_menu();
                    s.chats_menu = open;
                }),
        );
    }
    // The right side keeps its buttons' width (a basis of 0, not a width of 0, which would let it shrink past them);
    // only the left gives way, so the bot's chip moves off the centre before a button is cut off at the window's edge.
    let mut right = row().key("head-right").grow(1.0).flex_basis(0.0).gap(8.0).center_y().child(spacer());
    // Find in the chat takes the model's place while it is open.
    let finding = s.find.is_open();
    // The find bar leaves the bot's chip and the panel's button their room in a narrow chat.
    let find_w = (stage - 200.0).clamp(120.0, 300.0);
    right = right.children(opencode_feature_find::bar(s, p).map(|b| b.key("find-bar").w(find_w).shrink().min_w(0.0)));
    if let Some(bot) = bot.filter(|_| !finding && group.is_none() && stage >= super::fit::HEADER_MODEL) {
        // The model's own name, without its provider, so it fits beside the centred chip; pressed, it opens the
        // model menu.
        let model = crate::models::label(s, bot);
        let picked = bot.clone();
        let open = s.model_menu.is_some();
        right = right.child(
            row()
                .key("model")
                .role("button")
                .label(t!("shell_change_model"))
                .help(model.clone())
                .h(36.0)
                .min_w(72.0)
                .shrink()
                .pl(12.0)
                .pr(8.0)
                .gap(4.0)
                .radius(18.0)
                .center_y()
                .fill(if open { p.layer3 } else { p.layer1 })
                .border(1.0, p.border)
                .hover(p.layer2)
                .child(text(crate::model_names::own(&model).to_owned()).font(style(14.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
                .child(icon(&CHEVRON_DOWN, 16.0).color(p.muted))
                .on_press(move |s: &mut Host, tx: &mut Tx| {
                    if s.model_menu.take().is_none() {
                        s.open_model_menu(&picked);
                        tx.focus("model-search", false);
                    }
                }),
        );
    }
    if !finding {
        right = right.child(
            icon_button(p, "find-toggle", &SEARCH, t!("shell_find_in_chat"), false)
                .on_press(|s: &mut Host, tx: &mut Tx| opencode_feature_find::open(s, tx)),
        );
    }
    // With a file open the button puts the file aside and brings it back; else it is the bot's panel's.
    let (label, on) = match &s.preview {
        Some(preview) => (t!("shell_file_panel"), !preview.hidden),
        None => (t!("shell_bot_panel"), s.panel_open),
    };
    right = right.child(icon_button(p, "panel-toggle", &PANEL_RIGHT, label, on).on_press(|s: &mut Host| s.toggle_side()));
    row()
        .key("chat-header")
        .w_full()
        .h(TOP_ROW)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .window_drag()
        .child(left)
        .child(middle)
        .child(right)
}


/// A chat with nothing said in it yet: the bot's face, its name, and what it does or how to begin. `None` once the
/// chat has a message, or while its transcript is still loading, so a full chat never flashes empty.
pub fn empty_chat(s: &Host, p: &Pal, chat: &str) -> Option<El> {
    let empty = session_view::TimelineHost::with_transcript(s, chat, |t| t.messages.is_empty())?;
    if !empty {
        return None;
    }
    let bot = s.store.bots().iter().find(|b| Some(b.id.as_str()) == s.open_bot_id())?;
    let hint = bot
        .description
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| t!("shell_empty_start").into());
    // A low window (a large text size leaves few points of height) draws the welcome small, and what still does not
    // fit scrolls in the chat's own place instead of running on behind the composer.
    let (top, face) = if s.short() { (16.0, 48.0) } else { (96.0, 72.0) };
    Some(
        col().key("empty-chat").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(
            col()
                .key("empty-welcome")
                .w_full()
                .items_center()
                .gap(12.0)
                .pt(top)
                .pb(16.0)
                .px(24.0)
                .child(moving_face(s, bot, face, Doing::Idle, "empty"))
                .child(
                    col()
                        .key("empty-words")
                        .max_w(448.0)
                        .items_center()
                        .gap(4.0)
                        .child(text(bot.name.clone()).font(style(20.0, 600.0)).color(p.text))
                        .child(text(hint).font(style(14.0, 400.0)).color(p.muted).wrap().align(rune::Align::Center)),
                ),
        ),
    )
}

/// Laid over the chat while files from another app are dragged over it, to say they may be let go there.
pub fn drop_overlay(p: &Pal) -> El {
    el().key("drop-over")
        .pin(Some(12.0), Some(12.0), Some(12.0), Some(12.0))
        .radius(24.0)
        .border(2.0, p.accent.alpha(0.5))
        .fill(p.bg_base.alpha(0.85))
        .center()
        .child(text(t!("shell_drop_files")).font(style(16.0, 500.0)).color(p.text))
}

/// A line the chat draws between messages (`transcript`'s marks): the day over a message, or where the new ones
/// start. Anything else is not one of these.
pub fn divider(p: &Pal, body: &str) -> Option<El> {
    let mark = body.strip_prefix(session_view::HOST_PART)?;
    if let Some(day) = mark.strip_prefix("day:") {
        return Some(
            row()
                .key("day-chip")
                .w_full()
                .py(8.0)
                .center()
                .role("separator")
                .label(day.to_owned())
                .child(text(day.to_owned()).font(style(12.0, 400.0)).color(p.muted)),
        );
    }
    if mark != "new" {
        return None;
    }
    let sky = hex("#0ea5e9");
    let rule = |key: &'static str| el().key(key).h(1.0).grow(1.0).fill(sky.alpha(0.4));
    Some(
        row()
            .key("first-new")
            .w_full()
            .gap(12.0)
            .center_y()
            .role("separator")
            .label(t!("shell_new_messages"))
            .child(rule("rule-before"))
            .child(text(t!("shell_new_messages")).font(style(12.0, 500.0)).color(sky))
            .child(rule("rule-after")),
    )
}
