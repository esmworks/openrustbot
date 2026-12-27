//! The app's icon in the Dock, in the colour the person picks. Each colour is the one icon recoloured when it is
//! needed rather than a picture of its own, so a change to the icon reaches every colour and the app carries no
//! copies: the bot's body takes another hue, or the slate ground behind it another shade, and the eyes and the light
//! on the body stay as drawn.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Color, El, Pixels, row};
use session_view::palette::Pal;

use crate::Host;
use crate::text::t;

/// The icon as the app bundle carries it: a rust bot on a slate ground, 512 pixels square.
const ICON: &[u8] = include_bytes!("../../../assets/icon/icon.png");

/// The slate ground, as the icon is drawn (`assets/icon/README.md`).
const SLATE: [f32; 3] = [61.0 / 255.0, 69.0 / 255.0, 83.0 / 255.0];

/// The side of a colour's picture in the settings, in pixels: sharp at twice the size it is drawn.
const THUMB: u32 = 76;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppIcon {
    #[default]
    Rust,
    Night,
    Light,
    Ocean,
    Forest,
    Lavender,
    Graphite,
}

/// What a colour changes: the body's hue, how much of its saturation and brightness it keeps; or the ground's shade.
enum Change {
    None,
    Body { hue: f32, saturation: f32, value: f32 },
    Ground([f32; 3]),
}

impl AppIcon {
    pub const ALL: [AppIcon; 7] = [AppIcon::Rust, AppIcon::Night, AppIcon::Light, AppIcon::Ocean, AppIcon::Forest, AppIcon::Lavender, AppIcon::Graphite];

    /// How it is saved.
    pub fn key(self) -> &'static str {
        match self {
            AppIcon::Rust => "rust",
            AppIcon::Night => "night",
            AppIcon::Light => "light",
            AppIcon::Ocean => "ocean",
            AppIcon::Forest => "forest",
            AppIcon::Lavender => "lavender",
            AppIcon::Graphite => "graphite",
        }
    }

    pub fn from_key(key: &str) -> Option<AppIcon> {
        AppIcon::ALL.into_iter().find(|a| a.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            AppIcon::Rust => t!("look_icon_rust"),
            AppIcon::Night => t!("look_icon_night"),
            AppIcon::Light => t!("look_icon_light"),
            AppIcon::Ocean => t!("look_icon_ocean"),
            AppIcon::Forest => t!("look_icon_forest"),
            AppIcon::Lavender => t!("look_icon_lavender"),
            AppIcon::Graphite => t!("look_icon_graphite"),
        }
    }

    fn change(self) -> Change {
        match self {
            AppIcon::Rust => Change::None,
            AppIcon::Night => Change::Ground([0.10, 0.10, 0.11]),
            AppIcon::Light => Change::Ground([0.94, 0.94, 0.93]),
            AppIcon::Ocean => Change::Body { hue: 0.60, saturation: 1.0, value: 1.0 },
            AppIcon::Forest => Change::Body { hue: 0.39, saturation: 0.80, value: 0.80 },
            AppIcon::Lavender => Change::Body { hue: 0.75, saturation: 0.75, value: 1.0 },
            AppIcon::Graphite => Change::Body { hue: 0.60, saturation: 0.08, value: 0.62 },
        }
    }
}

/// The icon in `tone`, straight-alpha RGBA.
fn recoloured(tone: AppIcon) -> Option<image::RgbaImage> {
    let mut img = image::load_from_memory(ICON).ok()?.to_rgba8();
    recolour(&mut img, tone);
    Some(img)
}

/// Recolours the icon's pixels in place. The body is told by its warmth (red well over blue), which the slate ground
/// and the cream eyes lack; the ground by its nearness to the slate. Both are weights rather than yes or no, so the
/// soft edge between them keeps its blend.
fn recolour(rgba: &mut [u8], tone: AppIcon) {
    let change = tone.change();
    if matches!(change, Change::None) {
        return;
    }
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        let [r, g, b, _] = *px;
        let c = [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0];
        let body = ((c[0] - c[2] - 0.10) / 0.12).clamp(0.0, 1.0);
        let out = match change {
            Change::None => c,
            Change::Body { hue, saturation, value } => {
                let (_, s, v) = hsv(c);
                let new = rgb(hue, (s * saturation).clamp(0.0, 1.0), (v * value).clamp(0.0, 1.0));
                mix(c, new, body)
            }
            Change::Ground(to) => {
                let far = ((c[0] - SLATE[0]).powi(2) + (c[1] - SLATE[1]).powi(2) + (c[2] - SLATE[2]).powi(2)).sqrt();
                let ground = (1.0 - (far - 0.05) / 0.10).clamp(0.0, 1.0) * (1.0 - body);
                let moved = [c[0] - SLATE[0] + to[0], c[1] - SLATE[1] + to[1], c[2] - SLATE[2] + to[2]];
                mix(c, moved, ground)
            }
        };
        for (slot, v) in px.iter_mut().zip(out) {
            *slot = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Hue (0 to 1), saturation and value.
fn hsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if max <= f32::EPSILON { 0.0 } else { d / max }, max)
}

fn rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

/// A small picture of the icon in `tone` for the settings, made once.
pub(crate) fn thumb(tone: AppIcon) -> Option<Pixels> {
    picture(tone, THUMB)
}

/// The icon in `tone`, `side` pixels square, made once for each size the app draws.
pub(crate) fn picture(tone: AppIcon, side: u32) -> Option<Pixels> {
    thread_local! {
        static MADE: RefCell<HashMap<(&'static str, u32), Option<Pixels>>> = RefCell::new(HashMap::new());
    }
    MADE.with(|m| {
        m.borrow_mut()
            .entry((tone.key(), side))
            .or_insert_with(|| {
                let full = recoloured(tone)?;
                let small = image::imageops::resize(&full, side, side, image::imageops::FilterType::Triangle);
                Some(Pixels::from_rgba(side, side, small.into_raw()))
            })
            .clone()
    })
}

/// A picture of each colour; the one in use is ringed. They wrap where the card is narrower than the row, so the last
/// ones stay in reach.
pub(crate) fn swatches(s: &Host, p: &Pal) -> El {
    let mut out = row().key("app-icons").shrink().gap(6.0).center_y().flex_wrap();
    for tone in AppIcon::ALL {
        let on = s.prefs.app_icon == tone;
        let mut tile = rune::el()
            .key(format!("app-icon-{}", tone.key()))
            .role("button")
            .label(tone.label().to_owned())
            .w(46.0)
            .h(46.0)
            .radius(12.0)
            .center()
            .border(2.0, if on { p.text } else { Color::TRANSPARENT });
        if let Some(px) = thumb(tone) {
            tile = tile.child(rune::el().key("picture").w(38.0).h(38.0).pixels(&px));
        }
        out = out.child(tile.on_press(move |s: &mut Host| {
            s.prefs.app_icon = tone;
            s.save_prefs();
            set_dock_icon(tone);
        }));
    }
    out
}

/// Puts the icon in `tone` in the Dock while the app runs. An app bundle names its icon in its Info.plist and the
/// Dock shows that one again once the app quits; run as a bare program, as from a build, the app would get the
/// system's blank one. Call it once AppKit has finished launching, which sets its own.
#[cfg(target_os = "macos")]
pub(crate) fn set_dock_icon(tone: AppIcon) {
    use objc2::AllocAnyThread;
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let png = match tone {
        AppIcon::Rust => ICON.to_vec(),
        other => {
            let Some(img) = recoloured(other) else { return };
            let Some(png) = png_of(&img, img.width(), img.height()) else { return };
            png
        }
    };
    let data = objc2_foundation::NSData::with_bytes(&png);
    let Some(image) = objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data) else { return };
    // SAFETY: on the main thread, with an image that lives as long as the app holds it.
    unsafe { objc2_app_kit::NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn set_dock_icon(_tone: AppIcon) {}

#[cfg(target_os = "macos")]
fn png_of(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_icon_colour_is_saved_by_a_key_of_its_own() {
        for tone in AppIcon::ALL {
            assert_eq!(AppIcon::from_key(tone.key()), Some(tone));
        }
        assert_eq!(AppIcon::from_key("rainbow"), None);
    }

    #[test]
    fn a_colour_moves_the_body_or_the_ground_and_leaves_the_eyes() {
        // The body's rust mid-tone, the slate ground and an eye's cream.
        let body = [0xA5, 0x47, 0x25, 255];
        let ground = [0x3D, 0x45, 0x53, 255];
        let eye = [0xEC, 0xE6, 0xDC, 255];
        let start: Vec<u8> = [body, ground, eye].concat();
        let mut ocean = start.clone();
        recolour(&mut ocean, AppIcon::Ocean);
        let px = |v: &[u8], i: usize| v.get(i * 4..i * 4 + 3).map(<[u8]>::to_vec).unwrap_or_default();
        assert!(px(&ocean, 0).get(2) > px(&ocean, 0).first(), "the body turns blue: {:?}", px(&ocean, 0));
        assert_eq!(px(&ocean, 1), px(&start, 1), "the ground stays");
        assert_eq!(px(&ocean, 2), px(&start, 2), "the eyes stay");
        let mut light = start.clone();
        recolour(&mut light, AppIcon::Light);
        assert_eq!(px(&light, 0), px(&start, 0), "the body stays");
        assert!(px(&light, 1).iter().all(|c| *c > 200), "the ground turns light: {:?}", px(&light, 1));
        let mut rust = start.clone();
        recolour(&mut rust, AppIcon::Rust);
        assert_eq!(rust, start);
    }

    #[test]
    fn hue_saturation_and_value_go_there_and_back() {
        for c in [[0.65, 0.28, 0.15], [0.2, 0.5, 0.9], [0.4, 0.4, 0.4], [0.1, 0.8, 0.3]] {
            let (h, s, v) = hsv(c);
            let back = rgb(h, s, v);
            for (a, b) in c.iter().zip(back) {
                assert!((a - b).abs() < 1e-4, "{c:?} → {back:?}");
            }
        }
    }
}
