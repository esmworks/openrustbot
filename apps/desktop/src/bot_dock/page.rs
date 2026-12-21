//! Settings › Bot dock: whether the bots stand at the edge of the screen, where, how large, and which of them. With the
//! dock off there is nothing to set, so only its switch shows.

use super::Choices;
use super::choices::{SIZES, Screen, Side};
use crate::settings::{card, choose, empty, item, label_at};
use crate::text::t;
use crate::{Host, shell};
use protocol::Bot;
use rune::El;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let on = s.prefs.dock.on;
    let switch = shell::switch(p, "dock-on-switch", on).on_press(move |s: &mut Host| s.switch_dock(!on));
    let mut out = vec![card(p, "dock-shown", None, None, vec![item(p, "dock-on", None, t!("dock_show"), Some(t!("dock_show_hint").into()), vec![switch])])];
    if on {
        out.extend([place(s, p), habits(s, p), bots(s, p)]);
    }
    out
}

fn place(s: &Host, p: &Pal) -> El {
    let c = &s.prefs.dock;
    let sides = [t!("dock_left"), t!("dock_right")];
    let side = choose(s, p, "dock-side", t!("dock_side"), &sides, label_at(&sides, usize::from(c.side == Side::Right)), |s, chosen| {
        let side = if chosen == t!("dock_left") { Side::Left } else { Side::Right };
        s.set_dock(|c| c.side = side);
    });
    let mut screens = vec![t!("dock_screen_main").to_owned(), t!("dock_screen_pointer").to_owned()];
    screens.extend(rune::displays().into_iter().filter_map(|d| d.name));
    let screen = match &c.screen {
        Screen::Main => t!("dock_screen_main"),
        Screen::Pointer => t!("dock_screen_pointer"),
        Screen::Named(name) => name.as_str(),
    };
    // One that is away stays in the list, as the choice still stands.
    if !screens.iter().any(|x| x == screen) {
        screens.push(screen.to_owned());
    }
    let screen = choose(s, p, "dock-screen", t!("dock_screen"), &screens, screen, |s, chosen| {
        let screen = match chosen {
            x if x == t!("dock_screen_main") => Screen::Main,
            x if x == t!("dock_screen_pointer") => Screen::Pointer,
            name => Screen::Named(name.to_owned()),
        };
        s.set_dock(|c| c.screen = screen);
    });
    let sizes = SIZES.map(|v| t!("settings_zoom_percent", value = v));
    let size = choose(s, p, "dock-size", t!("dock_size"), &sizes, &t!("settings_zoom_percent", value = c.size), |s, chosen| {
        if let Some(size) = SIZES.into_iter().find(|v| t!("settings_zoom_percent", value = v) == chosen) {
            s.set_dock(|c| c.size = size);
        }
    });
    let mut rows = vec![
        item(p, "dock-side-row", None, t!("dock_side"), None, vec![side]),
        item(p, "dock-screen-row", None, t!("dock_screen"), Some(t!("dock_screen_hint").into()), vec![screen]),
        item(p, "dock-size-row", None, t!("dock_size"), None, vec![size]),
    ];
    // Only a Mac's windows have a level under the others.
    if cfg!(target_os = "macos") {
        let levels = [t!("dock_above"), t!("dock_under")];
        let level = choose(s, p, "dock-level", t!("dock_level"), &levels, label_at(&levels, usize::from(c.under)), |s, chosen| {
            let under = chosen == t!("dock_under");
            s.set_dock(|c| c.under = under);
        });
        rows.insert(0, item(p, "dock-level-row", None, t!("dock_level"), None, vec![level]));
    }
    card(p, "dock-place", Some(t!("dock_place")), None, rows)
}

fn habit(p: &Pal, key: &str, label: &str, hint: &str, on: bool, set: fn(&mut Choices, bool)) -> El {
    let switch = shell::switch(p, &format!("{key}-switch"), on).on_press(move |s: &mut Host| s.set_dock(|c| set(c, !on)));
    item(p, key, None, label, Some(hint.into()), vec![switch])
}

fn habits(s: &Host, p: &Pal) -> El {
    let c = &s.prefs.dock;
    let mut rows = vec![habit(p, "dock-hide", t!("dock_hide"), t!("dock_hide_hint"), c.hide, |c, on| c.hide = on)];
    if c.hide {
        rows.push(habit(p, "dock-line", t!("dock_line"), t!("dock_line_hint"), c.line, |c, on| c.line = on));
    }
    rows.push(habit(p, "dock-dots", t!("dock_dots"), t!("dock_dots_hint"), c.dots, |c, on| c.dots = on));
    rows.push(habit(p, "dock-guests", t!("dock_guests"), t!("dock_guests_hint"), c.guests, |c, on| c.guests = on));
    card(p, "dock-habits", Some(t!("dock_habits")), None, rows)
}

/// The bots on the dock in its order, each moved up or taken off here, and a list to add another.
fn bots(s: &Host, p: &Pal) -> El {
    let c = &s.prefs.dock;
    let live: Vec<&Bot> = s.store.bots().iter().filter(|b| b.archived != Some(true)).collect();
    let on_it: Vec<&Bot> = c.bots.iter().filter_map(|id| live.iter().copied().find(|b| &b.id == id)).collect();
    let mut rows: Vec<El> = Vec::new();
    for (at, bot) in on_it.iter().enumerate() {
        let (up, off) = (bot.id.clone(), bot.id.clone());
        let raise = (at > 0).then(|| button(p, "dock-raise", t!("dock_raise"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.set_dock(|c| c.raise(&up))));
        let remove = button(p, "dock-take-off", t!("dock_remove"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.set_dock(|c| c.remove(&off)));
        rows.push(item(p, &format!("dock-bot-{}", bot.id), Some(shell::avatar(bot, 28.0)), bot.name.clone(), None, raise.into_iter().chain([remove]).collect()));
    }
    if rows.is_empty() {
        rows.push(empty(p, "dock-no-bots", t!("dock_no_bots")));
    }
    let mut others: Vec<(String, String)> = live.iter().filter(|b| !c.bots.contains(&b.id)).map(|b| (b.id.clone(), b.name.clone())).collect();
    others.sort_by_key(|(_, name)| name.to_lowercase());
    if !others.is_empty() {
        let names: Vec<String> = others.iter().map(|(_, name)| name.clone()).collect();
        let add = choose(s, p, "dock-add-bot", t!("dock_add"), &names, t!("dock_choose"), move |s, chosen| {
            // Of two bots with one name the first is added, and then the other is the one left to choose.
            if let Some((id, _)) = others.iter().find(|(_, name)| name == chosen) {
                s.set_dock(|c| c.add(id));
            }
        });
        rows.push(item(p, "dock-add-row", None, t!("dock_add"), None, vec![add]));
    }
    card(p, "dock-bots", Some(t!("dock_bots")), None, rows)
}
