//! The window's loop: keys, the per-frame poll and the view.

use super::*;

/// ⌘K opens and closes the chat finder; Escape closes it.
pub(crate) fn on_key(s: &mut Host, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The bot's computer filling the window takes the keys first: with control they are its keyboard's.
    if computer::on_key(s, ev, tx) {
        return true;
    }
    // The setup takes the whole window: only its own boxes take keys, as the shortcuts would change the screen under it.
    if setup::shown(s) {
        if ev.key == Key::Enter && !ev.mods.cmd && !ev.mods.shift && matches!(s.asking, Some(ui::Ask::Yes { .. })) {
            s.yes_given();
        } else if !(ev.key == Key::Escape && s.close_front()) {
            return false;
        }
        tx.instant();
        return true;
    }
    let digit = match ev.key {
        Key::Command(c) if ev.mods.cmd && !ev.mods.shift => c.to_digit(10).filter(|d| *d >= 1),
        _ => None,
    };
    let beside = match ev.key {
        Key::Command(']' | '}') if ev.mods.cmd && ev.mods.shift => Some(1),
        Key::Command('[' | '{') if ev.mods.cmd && ev.mods.shift => Some(-1),
        _ => None,
    };
    // ⌘F, ⌘G and ⇧⌘G find in the open chat; Escape closes Find first.
    if s.screen == panels::Screen::Chat
        && (opencode_feature_find::shortcut(s, ev, tx) || opencode_feature_find::dismiss_key(s, ev, tx))
    {
        return true;
    }
    // Return answers yes in a box that asks, as its yes button does.
    if ev.key == Key::Enter && !ev.mods.cmd && !ev.mods.shift && matches!(s.asking, Some(ui::Ask::Yes { .. })) {
        s.yes_given();
        tx.instant();
        return true;
    }
    // Escape closes the box or list in front before it leaves the page behind it.
    if ev.key == Key::Escape && s.close_front() {
        tx.instant();
        return true;
    }
    if ev.is_command('k') {
        s.toggle_finder();
    } else if ev.is_command('.') && s.screen == panels::Screen::Chat {
        // Stops the turn the open chat runs, as the stop button does; a chat that runs none is left as it is.
        s.command("stop");
    } else if matches!(ev.key, Key::Command('n' | 'N')) && ev.mods.cmd && ev.mods.shift {
        s.open_new_bot_box(tx);
    } else if ev.is_command('/') {
        s.shortcuts_open = !s.shortcuts_open;
    } else if let Some(d) = digit {
        if !s.open_nth(d as usize - 1) {
            return false;
        }
    } else if let Some(by) = beside {
        if !s.open_beside(by) {
            return false;
        }
    } else if ev.is_command(',') {
        if s.screen == panels::Screen::Settings {
            s.screen = panels::Screen::Chat;
        } else {
            s.open_settings();
        }
    } else if s.finder_open && ev.key == Key::Escape {
        s.finder_open = false;
    } else if s.screen == panels::Screen::Routine && ev.key == Key::Escape {
        s.leave_routine();
    } else if matches!(s.screen, panels::Screen::Bot(_) | panels::Screen::NewBot) && ev.key == Key::Escape {
        s.leave_page();
    } else if matches!(s.screen, panels::Screen::Group(_)) && ev.key == Key::Escape {
        s.leave_group_form();
    } else if s.screen == panels::Screen::Settings && s.settings.accounts.managing.is_some() && ev.key == Key::Escape {
        // A subscription's page sits inside Providers, so Escape goes back to the list before it leaves the settings.
        s.leave_accounts();
    } else if s.screen != panels::Screen::Chat && ev.key == Key::Escape {
        s.screen = panels::Screen::Chat;
    } else {
        return false;
    }
    tx.instant();
    true
}

/// The window came to the front or left it.
pub(crate) fn on_focus(s: &mut Host, focused: bool) {
    s.window_focused = focused;
    s.at_computer_sync();
    if focused {
        s.openrustbot_look_again();
        s.back_in_window();
        s.mark_seen();
    }
    if !focused {
        s.left_window();
        shell::follow_pointer(None);
        COMPOSER_HAD_FOCUS.store(s.edit.focused, std::sync::atomic::Ordering::Relaxed);
    } else if COMPOSER_HAD_FOCUS.swap(false, std::sync::atomic::Ordering::Relaxed)
        && s.screen == panels::Screen::Chat
        && !s.edit.focused
        && !s.front_open()
    {
        // Back in the window, the person writes on where they left off; a field they moved to keeps its focus.
        s.edit.focused = true;
        s.rebuild();
    }
}

/// The ⌘K finder over the window: typing narrows the chats, the arrows move, Return opens.
pub(crate) fn poll(s: &mut Host, now: f64, tx: &mut Tx) -> bool {
    // After AppKit has finished launching: an icon set before that is replaced by the default one.
    #[cfg(target_os = "macos")]
    {
        static DOCK_ICON: std::sync::Once = std::sync::Once::new();
        DOCK_ICON.call_once(|| {
            if !rune::is_headless() {
                crate::app_icon::set_dock_icon(s.prefs.app_icon);
            }
        });
    }
    {
        static WHATS_NEW: std::sync::Once = std::sync::Once::new();
        if !rune::is_headless() {
            WHATS_NEW.call_once(|| s.whats_new_once());
        }
    }
    s.clock = now;
    let opening = arriving::shown(s);
    s.now_ms = now_ms();
    if let Some(key) = s.focus_soon.take() {
        tx.focus(key, false);
    }
    let drained = s.drain();
    // Asked after the news is in, as an answer brings the end nearer.
    let opened = arriving::lifted(s, opening, now, tx);
    if opened {
        s.mark_seen();
    }
    if let Some(words) = crate::office_pages::to_copy(s) {
        tx.copy(words);
    }
    let mut changed = opened || drained != Drained::Nothing;
    // A commit no input caused lands at once unless asked to animate, so a running turn's news would jump into
    // place instead of growing; a change that resets what is shown should land at once. Asked first, so any
    // step below that snaps its own change still wins (in one handler the last call does).
    let mut snap = opened || drained == Drained::Other;
    // A reply read aloud to its end turns its button back at once; while one reads, look again shortly.
    if s.actions.poll() {
        changed = true;
        snap = true;
    }
    if s.actions.reading() {
        tx.wake_at(now + 0.5);
    }
    if snap {
        tx.instant();
    } else if drained == Drained::Stream && s.smooth_timeline() {
        tx.animated();
    }
    if let Some(until) = s.toast.as_ref().map(|n| n.until) {
        if s.now_ms >= until {
            s.toast = None;
            changed = true;
        } else {
            tx.wake_at(now + (until - s.now_ms) as f64 / 1000.0);
        }
    }
    if s.press_finder && s.me.is_some() {
        s.press_finder = false;
        tx.send_key(KeyEvent { key: Key::Command('k'), mods: Mods { cmd: true, ..Mods::default() } });
    } else if s.finder_open && let Some(words) = s.finder_text_once.take() {
        s.finder = TextEdit::new(&words);
        s.finder.focused = true;
        s.ask_message_hits();
        changed = true;
    }
    if s.track_entry() {
        changed = true;
        snap = true;
        tx.instant();
    }
    if s.land_on_new(tx) {
        changed = true;
        snap = true;
        tx.instant();
    }
    // Scrolled up from the end, the jump button counts from then; back at the end, it counts nothing.
    let far = s.chat.clone().filter(|c| s.screen == panels::Screen::Chat && s.ends().far(c));
    if far.as_ref() != s.away.as_ref().map(|(c, _)| c) {
        s.away = far.map(|c| (c, s.now_ms));
        s.version += 1;
        changed = true;
    }
    changed |= doing::poll(s, now, tx);
    changed |= typing_line::poll(s, now, tx);
    changed |= s.this_mac_poll(now, tx);
    #[cfg(target_os = "macos")]
    {
        changed |= s.engine_poll();
    }
    changed |= s.bot_pointer_tick(now, tx);
    // The strip at the top of the screen learns what waits from the same news, the window open or not.
    if changed {
        island::feed(s);
        screen_ask::feed(s);
        bot_dock::feed(s);
    }
    changed |= s.voice_poll(now, tx);
    s.keep_words(now, tx);
    changed |= s.whatsapp_poll(now, tx);
    let found = s.screen == panels::Screen::Chat && opencode_feature_find::poll(s, tx);
    // `session_view::poll` step by step, to ask for motion right after the timeline paces the text in by a
    // step, which would jump otherwise, and before the steps that may snap their own change (a diagram
    // closing, an image landing).
    let mut polled = session_view::turn_errors::poll(s, tx);
    polled |= session_view::working::sync(s, tx);
    polled |= session_view::disclosure::poll(s, now, tx);
    polled |= session_view::timeline::projection_poll(s, tx);
    let revealed = session_view::line_reveal::poll(s, now, tx);
    if revealed && !snap && s.smooth_timeline() {
        tx.animated();
    }
    polled |= revealed;
    polled |= session_view::copied::poll(s, now, tx);
    polled |= session_view::diagram::poll(s, now, tx);
    polled |= session_view::images::poll(s, now, tx);
    polled |= media_viewer::poll(s, now, tx);
    polled |= session_view::poll_math(s);
    changed | found | polled
}

/// What covers the window when opened from a page: a reply's picture, a diagram, a tool's details, or a picture or a
/// video looked at large.
fn overlays(s: &Host, p: &Pal, cx: &mut Cx<Host>) -> Vec<El> {
    let mut out = session_view::overlays(s, p, cx);
    out.extend(media_viewer::view(s, cx));
    out
}

/// The window, laid out the way its language is read.
pub(crate) fn view(s: &Host, cx: &mut Cx<Host>) -> El {
    laid_out(s, cx).dir(crate::text::direction())
}

fn laid_out(s: &Host, cx: &mut Cx<Host>) -> El {
    // A window too narrow for the chosen text size at the list's narrowest beside a chat draws a smaller one.
    let (window_w, window_h) = cx.window_size();
    let zoom = shell::fit_zoom(s.prefs.zoom, window_w);
    let (view_w, view_h) = (window_w / zoom, window_h / zoom);
    s.window.set(shell::Room { w: view_w, h: view_h, zoom });
    cx.zoom(zoom);
    cx.titlebar_height(shell::TOP_ROW * zoom);
    // The open app's page is a view of its own laid over the window: it shows only while its place is drawn and
    // nothing is drawn over it. The bot's computer over the whole window hides its place on every screen.
    web_pane::set_shown(s.desk.full.is_none() && (apps::page_in_sight(s) || file_preview::in_sight(s)));
    session_view::scroller::set_device_scale(cx.env().scale);
    s.desk.device_scale.set(cx.env().scale);
    shell::register_theme(s.prefs.accent, s.prefs.surface);
    session_view::themes::set_active(shell::THEME);
    let p: &Pal = &pal(if s.follow_system { cx.system_dark() } else { s.dark });
    if arriving::shown(s) {
        // Nothing of a server is shown until the one the window stays on has answered.
        return el().key("root").w_full().h_full().child(arriving::view(p, view_w)).children(ui::top(s, p));
    }
    // The room the window's own buttons take where a line starts; read from right to left, that is the right.
    let insets = cx.chrome_insets();
    let leading = if crate::text::rtl() { insets.trailing } else { insets.leading };
    if setup::shown(s) {
        // A server's setup covers the window until it is finished or skipped.
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(setup::view(s, p))
            .children(models::menu(s, p))
            .children(overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    // The panel needs room beside the list and a readable chat, and beside a chat open next to it; a narrower window
    // shows it again once widened.
    let file_beside = file_preview::beside(s);
    let wide = s.panel_fits();
    // A panel too narrow to show keeps no screen open for its hidden card.
    s.desk.unseen();
    // Always dark, like a screen: the computer's own colours read best on black, and its buttons with them.
    if let Some(full) = computer::full_screen(s, &pal(true), (view_w, view_h)) {
        // The bot's computer over the whole window, until Collapse or Escape puts it back in its card.
        return el().key("root").w_full().h_full().on_paste(computer::paste).child(full).children(overlays(s, p, cx)).children(ui::top(s, p));
    }
    if s.screen == panels::Screen::Settings {
        // The settings take the whole window, as a place of their own that Escape or the arrow leaves.
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(settings::window(s, p, leading))
            .children(palette::view(s, p, view_h))
            .children(overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    if s.screen == panels::Screen::Routine && s.routine_page.full && s.routine_page.view == routine::View::Flow {
        // The flow canvas over the whole window, until its button or Escape puts it back on the page.
        let (w, h) = (view_w, view_h);
        s.flow_room.set((w, h));
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(routine::view(s, p, w, leading))
            .children(palette::view(s, p, view_h))
            .children(overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    let stage = match &s.screen {
        panels::Screen::Bot(_) | panels::Screen::NewBot => botpage::view(s, p),
        panels::Screen::Group(_) => group::view(s, p),
        panels::Screen::Settings => el(),
        panels::Screen::Routine => {
            let (w, h) = (view_w - s.sidebar_w() - 2.0, view_h);
            s.flow_room.set((w, h));
            routine::view(s, p, w, 0.0)
        }
        panels::Screen::Tool(tool) => today::view(s, p, *tool),
        panels::Screen::Chat => {
            // The chat beside lays out first, at its own width; the chat's own timeline then sets the one the
            // rest of the window is built at.
            let side = match (file_beside, &s.preview) {
                (Some(width), Some(preview)) => Some(file_preview::pane(p, preview, width)),
                _ => side_chat::pane(s, p),
            };
            let chat = s.chat.clone().unwrap_or_default();
            // A chat with nothing said yet shows whom it is with instead of an empty timeline.
            let body = shell::empty_chat(s, p, &chat).unwrap_or_else(|| {
                s.with_transcript(&chat, |t| session_view::timeline_area(s, p, &chat, Some(t), Vec::new(), None))
                    .unwrap_or_else(|| session_view::timeline_area(s, p, &chat, None, Vec::new(), None))
            })
            .on_selection_change(selection_bar::follow);
            let column = col()
                .key("chat")
                .w_full()
                .max_w(s.prefs.column().unwrap_or(f32::INFINITY))
                .h_full()
                .children(actions::pinned_bar(s, p))
                .child(body)
                .children(chat_bars::under(s, p))
                // A chat between two bots is read, not written in.
                .child(chat_marks::pair_bar(s, p).unwrap_or_else(|| composer_dock(s, p)));
            let stage = col()
                .key("stage")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .fill(wallpaper::stage_fill(s, p))
                .child(shell::header(s, p))
                .children(together::line(s, p))
                .child(match file_preview::on_screen(s).filter(|_| file_beside.is_none()) {
                    Some(preview) => file_preview::view(p, preview, false, s.window.get().w - s.sidebar_w()),
                    None => col().key("chat-place").w_full().grow(1.0).min_h(0.0).items_center().child(column),
                })
                .children(s.drop_over.then(|| shell::drop_overlay(p)))
                .on_drop_files(|s: &mut Host, paths: &[PathBuf], tx: &mut Tx| {
                    s.drop_over = false;
                    s.attach(paths);
                    tx.instant();
                })
                .on_drop_hover(|s: &mut Host, over: bool, _: &mut Tx| s.drop_over = over);
            match side {
                Some(side) => row().key("stage-pair").grow(1.0).min_w(0.0).h_full().child(stage).child(side),
                None => stage,
            }
        }
    };
    let window = row()
        .key("window")
        .w_full()
        .h_full()
        .child(shell::sidebar(s, p, leading))
        .child(stage)
        .children(wide.then(|| shell::right_panel(s, p)).flatten());
    // A picture, diagram or tool's details opened from the chat cover the window, so the native view, drawn above
    // everything, steps back while one is open.
    let overlays = overlays(s, p, cx);
    if !overlays.is_empty() {
        web_pane::set_shown(false);
    }
    el().key("root")
        .w_full()
        .h_full()
        .fill(p.bg_base)
        .children(wallpaper::backdrop(s, p))
        // Bots' faces look at the pointer; aiming them changes nothing the view reads.
        .on_pointer_move_local(|s: &mut Host, at, tx| {
            shell::follow_pointer(s.window_focused.then_some([at.window_x, at.window_y]));
            tx.live_only();
        })
        .on_hover_change(|_: &mut Host, inside, tx| {
            if !inside {
                shell::follow_pointer(None);
                tx.live_only();
            }
        })
        .child(window)
        .children(shell::peek_card(s, p))
        .children(slash::menu(s, p))
        .children(chat_menu::chats_menu(s, p))
        .children(models::menu(s, p))
        .children(plan_meter::menu(s, p))
        .children(shell::account_menu(s, p))
        .children(palette::view(s, p, view_h))
        .children(overlays)
        .children(ui::top(s, p))
}
