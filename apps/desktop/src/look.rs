//! Settings › Görünüm: everything about how the app looks, on a page of its own so a person who wants to change it
//! finds it by its name and sees each choice drawn rather than named in a list. The looks are cards showing their
//! colours, the accent and the Dock's icon are rows of swatches, then the size of the words, the picture behind the
//! window and how the chats and the list are laid out.

use crate::prefs::{ChatWidth, Density, ZOOMS};
use crate::settings::{card, choose, item, label_at};
use crate::surface::{Surface, ink, light};
use crate::text::t;
use crate::wallpaper::{DIM_DEFAULT, DIMS};
use crate::{Host, shell};
use rune::tok::type_;
use rune::{Color, El, Tx, col, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A look's card: its least width, so the six sit in two even rows of three on the page. Six in one row leave no room
/// for their names, and five leave the last on a row alone.
const TILE_MIN: f32 = 180.0;

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    vec![theme(s, p), color(s, p), words(s, p), background(s, p), layout(s, p)]
}

/// What a card's small picture is drawn in: the window, the column on it and its lines of text.
struct Sample {
    window: Color,
    column: Color,
    text: Color,
    faint: Color,
}

impl Sample {
    fn dark(shade: Surface) -> Sample {
        let ground = shade.grounds();
        Sample { window: shade.ground(ground.side), column: shade.ground(ground.base), text: shade.ink(ink::BASE), faint: shade.ink(ink::FAINT) }
    }

    fn light() -> Sample {
        let c = |l: f32| rune::oklch(l, 0.0, 0.0);
        Sample { window: c(light::SIDE), column: c(light::BASE), text: c(light::TEXT), faint: c(0.6) }
    }
}

/// The looks as cards, and whether the look follows the computer's own light or dark.
fn theme(s: &Host, p: &Pal) -> El {
    // What shows now: with the computer followed, whichever of light or dark it is in.
    let dark_now = p.dark;
    let following = s.follow_system;
    let accent = rune::color::hex(s.prefs.accent.colors().0).unwrap_or(p.accent);
    let mut tiles = row().key("look-tiles").w_full().px(16.0).py(16.0).gap(12.0).flex_wrap();
    for shade in Surface::ALL {
        // Followed, the shade kept for the dark is ringed in the light too, so picking one then shows.
        let on = (dark_now || following) && s.prefs.surface == shade;
        tiles = tiles.child(tile(p, &format!("look-{}", shade.key()), shade.label(), shade.hint(), Sample::dark(shade), accent, on).on_press(move |s: &mut Host| {
            s.prefs.surface = shade;
            s.save_prefs();
            // Following the computer, only the shade changes: it shows whenever the computer is dark. Otherwise the
            // card is a plain choice of this look.
            if !following {
                s.set_theme(true);
            }
        }));
    }
    tiles = tiles.child(
        tile(p, "look-light", t!("look_light"), t!("look_light_hint"), Sample::light(), accent, !dark_now).on_press(move |s: &mut Host| {
            // Already light because the computer is, there is nothing to choose and the following stays.
            if dark_now || !following {
                s.set_theme(false);
            }
        }),
    );
    let follow = item(p, "look-follow", None, t!("look_follow"), Some(t!("look_follow_hint").into()), vec![
        shell::switch(p, "look-follow-switch", following).on_press(move |s: &mut Host| {
            if following {
                // The look shown now stays, as a choice of its own.
                s.set_theme(dark_now);
            } else {
                s.follow_system_theme();
            }
        }),
    ]);
    card(p, "look-theme", Some(t!("look_theme")), None, vec![tiles, follow])
}

/// A look's card: a small window in its colours with the accent on its switch, then its name and its kind.
fn tile(p: &Pal, key: &str, name: &str, hint: &str, sample: Sample, accent: Color, on: bool) -> El {
    let line = |key: &str, w: f32, color: Color| el().key(key.to_owned()).w(w).h(4.0).radius(2.0).fill(color);
    let dots = col().key("dots").gap(4.0).children((0..3).map(|i| el().key(format!("dot-{i}")).w(4.0).h(4.0).radius(2.0).fill(sample.faint)));
    let knob = el().key("knob").w(8.0).h(8.0).radius(4.0).fill(Color::WHITE);
    let switch = row().key("switch").w(22.0).h(12.0).px(2.0).radius(6.0).fill(accent).child(el().grow(1.0)).child(knob).center_y();
    let column = col()
        .key("column")
        .grow(1.0)
        .h_full()
        .px(8.0)
        .py(8.0)
        .gap(5.0)
        .radius(6.0)
        .fill(sample.column)
        .child(line("l1", 40.0, sample.text))
        .child(line("l2", 56.0, sample.faint))
        .child(line("l3", 36.0, sample.faint))
        .child(el().key("gap").grow(1.0))
        .child(row().key("foot").w_full().child(el().grow(1.0)).child(switch));
    let picture = row()
        .key("picture")
        .w_full()
        .h(76.0)
        .pl(8.0)
        .pr(6.0)
        .py(6.0)
        .gap(6.0)
        .radius(12.0)
        .fill(sample.window)
        .border(1.0, p.border)
        .child(dots)
        .child(column);
    // The ring stands a little off the picture: laid on its edge, a dark ring is lost on a dark look's card.
    let ringed = row().key("ring").w_full().px(3.0).py(3.0).radius(15.0).border(2.0, if on { p.text } else { Color::TRANSPARENT }).child(picture);
    col()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .grow(1.0)
        .flex_basis(TILE_MIN)
        .min_w(TILE_MIN)
        .gap(6.0)
        .child(ringed)
        .child(text(name.to_owned()).color(p.text).truncate())
        .child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).truncate())
}

/// The accent, the Dock's icon and the right panel's ground.
fn color(s: &Host, p: &Pal) -> El {
    let mut rows = vec![item(p, "accent", None, t!("accent_label"), Some(t!("accent_hint").into()), vec![crate::accent::swatches(s, p)])];
    // Only the Mac's Dock takes another icon while the app runs.
    if cfg!(target_os = "macos") {
        rows.push(item(p, "app-icon", None, t!("look_icon"), Some(t!("look_icon_hint").into()), vec![crate::app_icon::swatches(s, p)]));
    }
    let as_list = s.prefs.panel_as_list;
    rows.push(item(p, "panel-as-list", None, t!("look_panel"), Some(t!("look_panel_hint").into()), vec![
        shell::switch(p, "panel-as-list-switch", as_list).on_press(move |s: &mut Host| {
            s.prefs.panel_as_list = !as_list;
            s.save_prefs();
        }),
    ]));
    card(p, "look-color", Some(t!("look_color")), None, rows)
}

/// How big the words and buttons are.
fn words(s: &Host, p: &Pal) -> El {
    let zooms: Vec<String> = ZOOMS.iter().map(|z| t!("settings_zoom_percent", value = (z * 100.0).round())).collect();
    let at = ZOOMS.iter().position(|z| (z - s.prefs.zoom).abs() < 0.001).unwrap_or(3);
    let zoom = choose(s, p, "zoom", t!("general_size"), &zooms, zooms.get(at).map_or("", String::as_str), |s, chosen| {
        let percent = chosen.trim_matches(|c: char| !c.is_ascii_digit()).parse::<f32>().unwrap_or(100.0);
        s.prefs.zoom = ZOOMS.iter().copied().find(|z| (z * 100.0).round() == percent).unwrap_or(1.0);
        s.save_prefs();
    });
    card(p, "look-words", Some(t!("look_text")), None, vec![item(p, "zoom", None, t!("general_size"), Some(t!("general_size_hint").into()), vec![zoom])])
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
    card(p, "look-background", Some(t!("general_wallpaper")), None, rows)
}

/// How wide the chat is, how tight the list, and how much of a bot's work shows while it answers.
fn layout(s: &Host, p: &Pal) -> El {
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
    card(
        p,
        "look-layout",
        Some(t!("look_layout")),
        None,
        vec![
            item(p, "chat-width", None, t!("settings_chat_width"), Some(t!("settings_chat_width_hint").into()), vec![width]),
            item(p, "density", None, t!("settings_sidebar"), Some(t!("settings_sidebar_hint").into()), vec![density]),
            item(p, "turns", None, t!("settings_turns"), Some(t!("settings_turns_hint").into()), vec![turns]),
        ],
    )
}

/// Where the look chosen here is kept between runs: the app's own data folder, also when it talks to another server.
fn theme_file() -> std::path::PathBuf {
    client::local::default_data_dir().join("desktop-theme")
}

/// The look chosen in the settings before, if any.
pub fn saved_theme() -> Option<String> {
    std::fs::read_to_string(theme_file()).ok().map(|t| t.trim().to_owned())
}

impl Host {
    pub(crate) fn set_theme(&mut self, dark: bool) {
        self.dark = dark;
        self.follow_system = false;
        self.save_theme(if dark { "dark" } else { "light" });
    }

    /// The look follows the computer's own light or dark setting from now on.
    pub(crate) fn follow_system_theme(&mut self) {
        self.follow_system = true;
        self.save_theme("system");
    }

    fn save_theme(&mut self, theme: &str) {
        let file = theme_file();
        let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, theme));
        if let Err(e) = saved {
            self.said = Some(t!("settings_theme_unsaved", error = e));
        }
    }
}
