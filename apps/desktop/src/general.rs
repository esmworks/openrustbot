//! Settings › Genel. The page people who know little about computers open first, so it holds what anyone may want to
//! change, in plain words: the language, light or dark, how big the words are, how a message is sent, whether Leaf
//! Bot starts with the computer and, for whoever runs the server, the time its routines keep. The rest of how the app
//! looks is folded under Gelişmiş, out of the way until asked for.

use crate::prefs::{ChatWidth, Density, SendKey, ZOOMS};
use crate::settings::{card, choose, item, label_at};
use crate::text::t;
use crate::{Host, shell};
use protocol::EditServerSettings;
use rune::tok::type_;
use crate::wallpaper::{DIM_DEFAULT, DIMS};
use rune::{El, TextStyle, Tx, col, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;

/// Time zones offered besides the computer's own and the one the server keeps: one or more for each part of the
/// world, by the name of a city in it, as the zone database writes them.
const ZONES: [&str; 40] = [
    "UTC",
    "Europe/London",
    "Europe/Lisbon",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Madrid",
    "Europe/Rome",
    "Europe/Amsterdam",
    "Europe/Warsaw",
    "Europe/Athens",
    "Europe/Kyiv",
    "Europe/Istanbul",
    "Europe/Moscow",
    "Africa/Cairo",
    "Africa/Lagos",
    "Africa/Johannesburg",
    "Asia/Riyadh",
    "Asia/Dubai",
    "Asia/Tehran",
    "Asia/Karachi",
    "Asia/Kolkata",
    "Asia/Dhaka",
    "Asia/Bangkok",
    "Asia/Jakarta",
    "Asia/Ho_Chi_Minh",
    "Asia/Shanghai",
    "Asia/Singapore",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Australia/Sydney",
    "Pacific/Auckland",
    "Pacific/Honolulu",
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/Mexico_City",
    "America/New_York",
    "America/Toronto",
    "America/Sao_Paulo",
    "America/Argentina/Buenos_Aires",
];

/// The zones in the list: the computer's own first, named as such, then the server's if it is another, then the rest.
fn zone_choices(here: &str, kept: &str) -> Vec<String> {
    let mut out = vec![t!("general_zone_here", zone = here).to_string()];
    for zone in std::iter::once(kept).chain(ZONES) {
        if !zone.is_empty() && zone != here && !out.iter().any(|z| z == zone) {
            out.push(zone.to_owned());
        }
    }
    out
}

/// The zone a picked line stands for.
fn zone_of(chosen: &str, here: &str) -> String {
    if chosen == t!("general_zone_here", zone = here) { here.to_owned() } else { chosen.to_owned() }
}

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let mut out = vec![look(s, p), background(s, p), typing(s, p), start(s, p)];
    out.extend(clock(s, p));
    out.extend(crate::mail_settings::card_of(s, p));
    out.extend(crate::person_rules::card(s, p));
    out.extend(crate::bot_mail::relay_card(s, p));
    out.extend(crate::doctor::card(s, p));
    out.push(advanced(s, p));
    out
}

fn look(s: &Host, p: &Pal) -> El {
    let themes = [t!("settings_theme_system"), t!("settings_theme_light"), t!("settings_theme_dark")];
    let theme = if s.follow_system {
        0
    } else if s.dark {
        2
    } else {
        1
    };
    let theme = choose(s, p, "theme", t!("settings_theme"), &themes, label_at(&themes, theme), |s, chosen| {
        if chosen == t!("settings_theme_system") {
            s.follow_system_theme()
        } else if chosen == t!("settings_theme_light") {
            s.set_theme(false)
        } else {
            s.set_theme(true)
        }
    });
    let zooms: Vec<String> = ZOOMS.iter().map(|z| t!("settings_zoom_percent", value = (z * 100.0).round())).collect();
    let at = ZOOMS.iter().position(|z| (z - s.prefs.zoom).abs() < 0.001).unwrap_or(3);
    let zoom = choose(s, p, "zoom", t!("general_size"), &zooms, zooms.get(at).map_or("", String::as_str), |s, chosen| {
        let percent = chosen.trim_matches(|c: char| !c.is_ascii_digit()).parse::<f32>().unwrap_or(100.0);
        s.prefs.zoom = ZOOMS.iter().copied().find(|z| (z * 100.0).round() == percent).unwrap_or(1.0);
        s.save_prefs();
    });
    // The first choice follows the computer; the others are each language in its own name, so a person who cannot read
    // the language now shown still finds theirs.
    let mut languages: Vec<&str> = vec![t!("settings_language_system")];
    languages.extend(crate::text::languages().iter().map(|l| l.label()));
    let shown = match s.prefs.language {
        None => label_at(&languages, 0),
        Some(_) => crate::text::current().label(),
    };
    let language = choose(s, p, "language", t!("settings_language"), &languages, shown, |s, chosen| {
        let picked = crate::text::languages().iter().find(|l| l.label() == chosen).map(|l| l.id());
        s.set_language(picked);
    });
    card(
        p,
        "general-look",
        Some(t!("settings_look")),
        None,
        vec![
            item(p, "language", None, t!("settings_language"), Some(t!("settings_language_hint").into()), vec![language]),
            item(p, "theme", None, t!("settings_theme"), None, vec![theme]),
            item(p, "accent", None, t!("accent_label"), Some(t!("accent_hint").into()), vec![crate::accent::swatches(s, p)]),
            item(p, "zoom", None, t!("general_size"), Some(t!("general_size_hint").into()), vec![zoom]),
        ],
    )
}

/// The person's own picture behind the window, and, once there is one, how much it is dimmed and whether the side
/// panes frost it.
fn background(s: &Host, p: &Pal) -> El {
    let w = &s.wallpaper;
    let pick = button(p, "wallpaper-choose", if w.on { t!("general_wallpaper_change") } else { t!("general_wallpaper_choose") }, Variant::Neutral, None, !w.busy)
        .on_press(|s: &mut Host, tx: &mut Tx| s.choose_wallpaper(tx));
    let mut controls = vec![pick];
    if w.on {
        controls.push(
            crate::botpage::round(p, "wallpaper-remove", &shell::TRASH, t!("general_wallpaper_remove")).on_press(|s: &mut Host| s.remove_wallpaper()),
        );
    }
    let mut rows = vec![item(p, "wallpaper", None, t!("general_wallpaper"), Some(t!("general_wallpaper_hint").into()), vec![row().key("wallpaper-controls").gap(8.0).center_y().children(controls)])];
    if w.on {
        let dims: Vec<String> = DIMS.iter().map(|d| t!("settings_zoom_percent", value = d)).collect();
        let at = DIMS.iter().position(|d| *d == s.prefs.wallpaper_dim).unwrap_or(0);
        let dim = choose(s, p, "wallpaper-dim", t!("general_wallpaper_dim"), &dims, dims.get(at).map_or("", String::as_str), |s, chosen| {
            let percent = chosen.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u8>().unwrap_or(DIM_DEFAULT);
            s.prefs.wallpaper_dim = DIMS.iter().copied().find(|d| *d == percent).unwrap_or(DIM_DEFAULT);
            s.save_prefs();
        });
        let blur = s.prefs.wallpaper_blur;
        rows.push(item(p, "wallpaper-dim", None, t!("general_wallpaper_dim"), Some(t!("general_wallpaper_dim_hint").into()), vec![dim]));
        rows.push(item(p, "wallpaper-blur", None, t!("general_wallpaper_blur"), Some(t!("general_wallpaper_blur_hint").into()), vec![
            shell::switch(p, "wallpaper-blur-switch", blur).on_press(move |s: &mut Host| {
                s.prefs.wallpaper_blur = !blur;
                s.save_prefs();
            }),
        ]));
    }
    card(p, "general-background", Some(t!("general_wallpaper")), None, rows)
}

fn typing(s: &Host, p: &Pal) -> El {
    let send_keys = [t!("settings_send_enter"), t!("settings_send_mod")];
    let send = choose(s, p, "send-key", t!("settings_send"), &send_keys, label_at(&send_keys, s.prefs.send as usize), |s, chosen| {
        s.prefs.send = if chosen == t!("settings_send_mod") { SendKey::Mod } else { SendKey::Enter };
        s.save_prefs();
    });
    let paces = [t!("general_speech_slow"), t!("general_speech_normal"), t!("general_speech_fast"), t!("general_speech_faster")];
    let at = crate::prefs::Speech::ALL.iter().position(|x| *x == s.prefs.speech).unwrap_or(1);
    let speech = choose(s, p, "speech", t!("general_speech"), &paces, label_at(&paces, at), move |s, chosen| {
        let at = paces.iter().position(|x| *x == chosen).unwrap_or(1);
        s.prefs.speech = crate::prefs::Speech::ALL.get(at).copied().unwrap_or_default();
        s.save_prefs();
    });
    let next = s.prefs.suggest_next;
    card(
        p,
        "general-typing",
        Some(t!("settings_typing")),
        None,
        vec![
            item(p, "send-key", None, t!("settings_send"), Some(t!("settings_send_hint").into()), vec![send]),
            item(p, "speech", None, t!("general_speech"), Some(t!("general_speech_hint").into()), vec![speech]),
            item(p, "next-message", None, t!("general_next_message"), Some(t!("general_next_message_hint").into()), vec![
                shell::switch(p, "next-message-switch", next).on_press(move |s: &mut Host| {
                    s.prefs.suggest_next = !next;
                    s.save_prefs();
                }),
            ]),
        ],
    )
}

/// Whether OpenRustBot starts with the computer, what the system's list says, changed there or here; and whether the
/// strip at the top of the screen shows what the bots wait for.
fn start(s: &Host, p: &Pal) -> El {
    let on = crate::login_item::is_on();
    let island = s.prefs.island;
    card(
        p,
        "general-start",
        Some(t!("general_start")),
        None,
        vec![
            item(p, "login", None, t!("general_login"), Some(t!("general_login_hint").into()), vec![
                shell::switch(p, "login-switch", on).on_press(move |s: &mut Host| s.set_login_item(!on)),
            ]),
            item(p, "island", None, t!("general_island"), Some(t!("general_island_hint").into()), vec![
                shell::switch(p, "island-switch", island).on_press(move |s: &mut Host| {
                    s.prefs.island = !island;
                    s.save_prefs();
                    crate::island::feed(s);
                }),
            ]),
        ],
    )
}

/// The server's time zone, for whoever runs it, once the server's settings are read: the same for every person, so
/// the others do not see it.
fn clock(s: &Host, p: &Pal) -> Option<El> {
    let kept = s.settings.server.as_ref().filter(|_| s.manages())?.timezone.clone();
    let here = crate::panels::local_zone();
    let choices = zone_choices(&here, &kept);
    let current = if kept == here { choices.first().cloned().unwrap_or_default() } else { kept };
    let zone = choose(s, p, "zone", t!("general_zone"), &choices, &current, move |s, chosen| s.set_server_zone(zone_of(chosen, &here)));
    Some(card(
        p,
        "general-clock",
        Some(t!("general_clock")),
        None,
        vec![item(p, "zone", None, t!("general_zone"), Some(t!("general_zone_hint").into()), vec![zone])],
    ))
}

/// How the chats and the list are laid out and how much of a bot's work shows: folded until asked for.
fn advanced(s: &Host, p: &Pal) -> El {
    let open = s.settings.general_advanced;
    let toggle = row()
        .key("general-advanced-toggle")
        .role("button")
        .label(t!("general_advanced"))
        .w_full()
        .px(4.0)
        .py(4.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .key("general-advanced-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(t!("general_advanced")).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("general_advanced_hint")).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 }))
        .on_press(|s: &mut Host| s.settings.general_advanced = !s.settings.general_advanced);
    let mut out = col().key("general-advanced").w_full().gap(6.0).child(toggle);
    if open {
        out = out.child(card(p, "general-advanced-rows", None, None, advanced_rows(s, p)));
    }
    out
}

fn advanced_rows(s: &Host, p: &Pal) -> Vec<El> {
    let prefs = &s.prefs;
    // In the order of `ChatWidth`, which picks the one shown.
    let widths = [t!("settings_width_narrow"), t!("settings_width_reading"), t!("settings_width_wide"), t!("settings_width_full")];
    let width = choose(s, p, "chat-width", t!("settings_chat_width"), &widths, label_at(&widths, prefs.width as usize), |s, chosen| {
        s.prefs.width = if chosen == t!("settings_width_narrow") {
            ChatWidth::Narrow
        } else if chosen == t!("settings_width_wide") {
            ChatWidth::Wide
        } else if chosen == t!("settings_width_full") {
            ChatWidth::Full
        } else {
            ChatWidth::Normal
        };
        s.save_prefs();
    });
    let densities = [t!("settings_density_last"), t!("settings_density_compact")];
    let density = choose(s, p, "density", t!("settings_sidebar"), &densities, label_at(&densities, prefs.density as usize), |s, chosen| {
        s.prefs.density = if chosen == t!("settings_density_compact") { Density::Compact } else { Density::Comfortable };
        s.save_prefs();
    });
    let turn_views = [t!("settings_turns_answer"), t!("settings_turns_all")];
    let turns = choose(s, p, "turns", t!("settings_turns_while"), &turn_views, label_at(&turn_views, prefs.all as usize), |s, chosen| {
        s.prefs.all = chosen == t!("settings_turns_all");
        s.save_prefs();
        s.rebuild();
    });
    vec![
        item(p, "chat-width", None, t!("settings_chat_width"), Some(t!("settings_chat_width_hint").into()), vec![width]),
        item(p, "density", None, t!("settings_sidebar"), Some(t!("settings_sidebar_hint").into()), vec![density]),
        item(p, "turns", None, t!("settings_turns"), Some(t!("settings_turns_hint").into()), vec![turns]),
    ]
}

impl Host {
    fn set_login_item(&mut self, on: bool) {
        if let Err(e) = crate::login_item::set(on) {
            self.said = Some(t!("general_login_failed", error = e));
        }
    }

    /// Saves the server's time zone.
    fn set_server_zone(&mut self, zone: String) {
        let edit = EditServerSettings { timezone: Some(zone), ..Default::default() };
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::ServerSettings(api.edit_server_settings(&edit).await?)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_computers_zone_comes_first_then_the_servers_and_none_twice() {
        let list = zone_choices("Europe/Istanbul", "Asia/Tokyo");
        assert_eq!(list.first().map(String::as_str), Some(t!("general_zone_here", zone = "Europe/Istanbul").as_ref()));
        assert_eq!(list.get(1).map(String::as_str), Some("Asia/Tokyo"));
        assert!(!list.iter().any(|z| z == "Europe/Istanbul"), "the computer's zone is offered once, as its own: {list:?}");
        assert_eq!(list.iter().filter(|z| *z == "Asia/Tokyo").count(), 1);
        let unusual = zone_choices("UTC", "America/Halifax");
        assert!(unusual.iter().any(|z| z == "America/Halifax"), "a zone the server keeps is always offered: {unusual:?}");
    }

    #[test]
    fn the_computers_line_stands_for_its_zone_and_any_other_for_itself() {
        let here = t!("general_zone_here", zone = "Europe/Istanbul").to_string();
        assert_eq!(zone_of(&here, "Europe/Istanbul"), "Europe/Istanbul");
        assert_eq!(zone_of("Asia/Tokyo", "Europe/Istanbul"), "Asia/Tokyo");
    }
}
