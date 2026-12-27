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
use rune::{Color, El, Shape, Tx, canvas_with, col, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A look's card: its least width, so four sit in a row on the page with room for their names.
const TILE_MIN: f32 = 152.0;
/// The room between two cards, which each holds in itself, half at either side and the whole under it.
const TILE_GAP: f32 = 12.0;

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

/// The looks as cards, one of them chosen: light, the computer's own light or dark, and each dark shade.
fn theme(s: &Host, p: &Pal) -> El {
    let shown = s.prefs.surface;
    let chosen = if s.follow_system { None } else { Some(p.dark) };
    let accent = rune::color::hex(s.prefs.accent.colors().0).unwrap_or(p.accent);
    let light = tile(p, "look-light", t!("look_light"), t!("look_light_hint"), picture(p, Sample::light(), None, accent), chosen == Some(false))
        .on_press(|s: &mut Host| s.set_theme(false));
    // Its dark half is the shade last picked, which its hint names, so a person sees what the evening brings.
    let both = format!("{} / {}", t!("look_light"), shown.label());
    let system = tile(p, "look-system", t!("look_follow"), &both, picture(p, Sample::light(), Some(Sample::dark(shown)), accent), chosen.is_none())
        .help(t!("look_follow_hint"))
        .on_press(|s: &mut Host| s.follow_system_theme());
    let shades = Surface::ALL.into_iter().map(|shade| {
        let on = chosen == Some(true) && shown == shade;
        tile(p, &format!("look-{}", shade.key()), shade.label(), shade.hint(), picture(p, Sample::dark(shade), None, accent), on).on_press(move |s: &mut Host| {
            s.prefs.surface = shade;
            s.save_prefs();
            s.set_theme(true);
        })
    });
    let tiles = row()
        .key("look-tiles")
        .w_full()
        .px(16.0 - TILE_GAP / 2.0)
        .pt(16.0)
        .pb(16.0 - TILE_GAP)
        .flex_wrap()
        .child(light)
        .child(system)
        .children(shades)
        // The room of the cards the last row lacks, so its own are as wide as those above them, in rows of four, three
        // or two. One that falls on a row of its own takes no height, as the cards hold the room between them.
        .children((0..2).map(|i| el().key(format!("look-rest-{i}")).h(0.0).grow(1.0).flex_basis(TILE_MIN).min_w(TILE_MIN)));
    card(p, "look-theme", Some(t!("look_theme")), None, vec![tiles])
}

/// The small window's measures, which `dark_half` draws over: its edge to the column, the column's own padding, the
/// dots at its left with the gap after them, and its lines of text as their widths.
const PICTURE_H: f32 = 76.0;
const EDGE: f32 = 6.0;
const PAD: f32 = 8.0;
const COLUMN_X: f32 = PAD + 4.0 + EDGE;
const LINES: [f32; 3] = [40.0, 56.0, 36.0];
const LINE_H: f32 = 4.0;
const LINE_GAP: f32 = 5.0;
const SWITCH: [f32; 2] = [22.0, 12.0];
const KNOB: f32 = 8.0;

/// A small window in a look's colours with the accent on its switch; with `over`, its right half in that look, parted
/// by a slanted line.
fn picture(p: &Pal, sample: Sample, over: Option<Sample>, accent: Color) -> El {
    let [l1, l2, l3] = LINES;
    let line = |key: &str, w: f32, color: Color| el().key(key.to_owned()).w(w).h(LINE_H).radius(2.0).fill(color);
    let dots = col().key("dots").gap(4.0).children((0..3).map(|i| el().key(format!("dot-{i}")).w(4.0).h(4.0).radius(2.0).fill(sample.faint)));
    let knob = el().key("knob").w(KNOB).h(KNOB).radius(KNOB / 2.0).fill(Color::WHITE);
    let switch = row().key("switch").w(SWITCH[0]).h(SWITCH[1]).px(2.0).radius(SWITCH[1] / 2.0).fill(accent).child(el().grow(1.0)).child(knob).center_y();
    let column = col()
        .key("column")
        .grow(1.0)
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(LINE_GAP)
        .radius(6.0)
        .fill(sample.column)
        .child(line("l1", l1, sample.text))
        .child(line("l2", l2, sample.faint))
        .child(line("l3", l3, sample.faint))
        .child(el().key("gap").grow(1.0))
        .child(row().key("foot").w_full().child(el().grow(1.0)).child(switch));
    let frame = row().key("picture").w_full().h(PICTURE_H).pl(PAD).pr(EDGE).py(EDGE).gap(EDGE).radius(12.0);
    let Some(dark) = over else {
        return frame.fill(sample.window).border(1.0, p.border).child(dots).child(column);
    };
    // Each half's ground is drawn only where it shows: laid under the other, its colour rims that one's corners.
    let over = |key: &str, e: El| e.key(key.to_owned()).absolute(0.0, 0.0).w_full().h_full();
    let ground = canvas_with(move |[w, h], _| {
        // A little past the line, so nothing shows through where the halves meet.
        Shape::new().fill(cut(&rounded(0.0, 0.0, w, h, 12.0), |at| 1.0 - right_of([w, h], at)), sample.window)
    });
    frame
        .child(over("light-ground", ground))
        .child(dots)
        .child(column)
        .child(over("dark-half", canvas_with(move |size, _| dark_half(size, &dark, accent))))
        .child(over("edge", el().radius(12.0).border(1.0, p.border)))
}

/// How far right a point lies of the line that parts a picture `size` large: it goes through the middle and leans to
/// the right going up, by a quarter of the height to either side.
fn right_of([w, h]: [f32; 2], [x, y]: [f32; 2]) -> f32 {
    x - w / 2.0 - (h / 2.0 - y) * 0.5
}

/// The same small window in `look`, `size` large, cut to what lies right of the line (`right_of`).
fn dark_half([w, h]: [f32; 2], look: &Sample, accent: Color) -> Shape {
    let part = |x: f32, y: f32, pw: f32, ph: f32, r: f32| cut(&rounded(x, y, pw, ph, r), |at| right_of([w, h], at));
    let mut shape = Shape::new();
    let mut draw = |points: Vec<[f32; 2]>, color: Color| {
        if points.len() > 2 {
            shape = std::mem::take(&mut shape).fill(points, color);
        }
    };
    draw(part(0.0, 0.0, w, h, 12.0), look.window);
    draw(part(COLUMN_X, EDGE, w - COLUMN_X - EDGE, h - 2.0 * EDGE, 6.0), look.column);
    for (i, (len, color)) in LINES.into_iter().zip([look.text, look.faint, look.faint]).enumerate() {
        draw(part(COLUMN_X + PAD, EDGE + PAD + i as f32 * (LINE_H + LINE_GAP), len, LINE_H, 2.0), color);
    }
    let [sw, sh] = SWITCH;
    let (x, y) = (w - EDGE - PAD - sw, h - EDGE - PAD - sh);
    draw(part(x, y, sw, sh, sh / 2.0), accent);
    draw(part(x + sw - 2.0 - KNOB, y + (sh - KNOB) / 2.0, KNOB, KNOB, KNOB / 2.0), Color::WHITE);
    shape
}

/// The outline of a box with rounded corners.
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 8;
    let corners = [(x + w - r, y + r, -90.0_f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)];
    corners
        .into_iter()
        .flat_map(|(cx, cy, from)| {
            (0..=STEPS).map(move |i| {
                let (sin, cos) = (from + 90.0 * i as f32 / STEPS as f32).to_radians().sin_cos();
                [cx + r * cos, cy + r * sin]
            })
        })
        .collect()
}

/// What of an outline with no dents lies where `side` is positive; `side` grows evenly across the plane, so an edge
/// it changes sign on is cut where it is zero.
fn cut(points: &[[f32; 2]], side: impl Fn([f32; 2]) -> f32) -> Vec<[f32; 2]> {
    let mut kept = Vec::with_capacity(points.len() + 2);
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let (at_a, at_b) = (side(*a), side(*b));
        if at_a >= 0.0 {
            kept.push(*a);
        }
        if (at_a >= 0.0) != (at_b >= 0.0) {
            let t = at_a / (at_a - at_b);
            kept.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    kept
}

/// A look's card: its small window, then its name and its kind.
fn tile(p: &Pal, key: &str, name: &str, hint: &str, picture: El, on: bool) -> El {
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
        .px(TILE_GAP / 2.0)
        .pb(TILE_GAP)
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

#[cfg(test)]
mod tests {
    use super::{cut, rounded};

    #[test]
    fn a_cut_keeps_only_what_lies_on_its_side() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(cut(&square, |[x, _]| x - 4.0), vec![[4.0, 0.0], [10.0, 0.0], [10.0, 10.0], [4.0, 10.0]]);
        assert_eq!(cut(&square, |_| 1.0), square.to_vec());
        assert!(cut(&rounded(0.0, 0.0, 10.0, 10.0, 3.0), |[x, _]| x - 20.0).is_empty());
    }
}
