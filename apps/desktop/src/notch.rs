//! Settings › Çentik: the strip at the top of the screen (`island`) on a page of its own: whether it is there, how
//! large it draws, seen at once on a small picture of both kinds of screen and on the strip itself, and what it does.
//! With the strip off there is nothing to set, so only its switch shows.

use crate::island::{self, Choices, HEIGHTS, Rest, WIDTHS};
use crate::settings::{card, choose, item};
use crate::text::t;
use crate::{Host, shell};
use rune::tok::type_;
use rune::{Color, El, col, el, row, spacer, text};
use rune_kit::Slider;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How large the small pictures draw the strip, of its size on the screen.
const SCALE: f32 = 0.7;
/// How far the sliders step, in percent: fine enough to fit a menu bar, coarse enough to find 100 again.
const STEP: f32 = 5.0;

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let mut out = vec![shown(s, p)];
    if s.prefs.island {
        out.extend([size(s, p), behavior(s, p), cards(s, p)]);
    }
    out
}

impl Host {
    /// Changes the strip's choices, shown on it at once; `keep` writes them down.
    fn set_strip(&mut self, change: impl FnOnce(&mut Choices), keep: bool) {
        change(&mut self.prefs.strip);
        if keep {
            self.save_prefs();
        }
        island::feed(self);
    }
}

fn shown(s: &Host, p: &Pal) -> El {
    let on = s.prefs.island;
    let switch = shell::switch(p, "island-switch", on).on_press(move |s: &mut Host| {
        s.prefs.island = !on;
        s.save_prefs();
        island::feed(s);
    });
    card(p, "notch-shown", None, None, vec![item(p, "island", None, t!("general_island"), Some(t!("general_island_hint").into()), vec![switch])])
}

/// The strip's size, with a picture of it on a screen with a camera notch and on one without.
fn size(s: &Host, p: &Pal) -> El {
    let c = &s.prefs.strip;
    let pictures = row()
        .key("notch-pictures")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .flex_wrap()
        .child(picture(s, p, true))
        .child(picture(s, p, false));
    let slider = |key: &'static str, label: &str, value: u16, within: std::ops::RangeInclusive<u16>, set: fn(&mut Choices, u16)| {
        let mut track = el();
        let percent = t!("settings_zoom_percent", value = value);
        let slider = Slider::new(key, f32::from(value))
            .range(f32::from(*within.start())..=f32::from(*within.end()))
            .step(STEP)
            .label(label)
            .hide_label()
            .value_text(percent.clone())
            .fill()
            .on_change(move |s: &mut Host, value, done| s.set_strip(|c| set(c, value.round() as u16), done));
        crate::ui::mount(p, |k, _| track = slider.build(k));
        row()
            .key(format!("{key}-row"))
            .w_full()
            .px(16.0)
            .py(10.0)
            .gap(16.0)
            .center_y()
            .child(el().w(96.0).child(text(label.to_owned()).color(p.text).truncate()))
            .child(el().grow(1.0).min_w(0.0).child(track))
            .child(el().w(48.0).child(text(percent).color(p.muted)))
    };
    let own = c.width == 100 && c.height == 100;
    let reset = button(p, "notch-reset", t!("notch_reset"), Variant::Ghost, None, !own).on_press(|s: &mut Host| {
        s.set_strip(|c| (c.width, c.height) = (100, 100), true);
    });
    let sliders = col()
        .key("notch-sliders")
        .w_full()
        .py(6.0)
        .child(slider("notch-width", t!("notch_width"), c.width, WIDTHS, |c, v| c.width = v))
        .child(slider("notch-height", t!("notch_height"), c.height, HEIGHTS, |c, v| c.height = v))
        .child(row().w_full().px(16.0).pb(6.0).child(spacer()).child(reset));
    card(p, "notch-size", Some(t!("notch_size")), None, vec![pictures, sliders])
}

/// The top of a screen with the strip on it, as it draws there with two things waiting.
fn picture(s: &Host, p: &Pal, notch: bool) -> El {
    let (width, height) = island::small_size(&s.prefs.strip, notch);
    let (width, height) = (width * SCALE, height * SCALE);
    let bar = if notch { 37.0 } else { 24.0 } * SCALE;
    let dot = (height - 7.0).clamp(7.0, 16.0);
    let strip = row()
        .key("strip")
        .w(width)
        .h(height)
        .px(if notch { 10.0 } else { 7.0 })
        .center_y()
        .fill(Color::BLACK)
        .child(el().w(dot).h(dot).radius(dot / 2.0).fill(p.accent))
        .child(spacer())
        .child(text("2").font(rune::TextStyle::new(10.0, 600.0)).color(shell::hex("#f59e0b")));
    // Around a notch it hangs from the edge, so its upper corners are cut by the picture's own top.
    let radius = if notch { (height / 2.0).min(11.0) } else { height / 2.0 };
    let strip = if notch { strip.h(height + radius).mt(-radius).pt(radius).radius(radius) } else { strip.mt(1.0).radius(radius) };
    let menu_bar = el().key("bar").pin(Some(0.0), Some(0.0), Some(0.0), None).h(bar).fill(p.text.alpha(0.12));
    let screen = col()
        .key("screen")
        .w_full()
        .h(96.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(p.text.alpha(0.16))
        .items_center()
        .child(menu_bar)
        .child(strip);
    col()
        .key(if notch { "notch-with" } else { "notch-without" })
        .grow(1.0)
        .flex_basis(240.0)
        .min_w(240.0)
        .gap(8.0)
        .items_center()
        .child(screen)
        .child(text(if notch { t!("notch_with") } else { t!("notch_without") }).font(type_::LABEL).color(p.muted))
}

/// A row with a switch for one of the strip's habits.
fn habit(p: &Pal, key: &str, label: &str, hint: &str, on: bool, set: fn(&mut Choices, bool)) -> El {
    let switch = shell::switch(p, &format!("{key}-switch"), on).on_press(move |s: &mut Host| s.set_strip(|c| set(c, !on), true));
    item(p, key, None, label, Some(hint.into()), vec![switch])
}

fn behavior(s: &Host, p: &Pal) -> El {
    let c = &s.prefs.strip;
    let rests = [t!("notch_rest_bot"), "OpenRustBot"];
    let rest = choose(s, p, "notch-rest", t!("notch_rest"), &rests, if c.rest == Rest::App { "OpenRustBot" } else { t!("notch_rest_bot") }, |s, chosen| {
        let rest = if chosen == "OpenRustBot" { Rest::App } else { Rest::Bot };
        s.set_strip(|c| c.rest = rest, true);
    });
    let mut rows = vec![
        habit(p, "notch-work", t!("notch_work"), t!("notch_work_hint"), c.work, |c, on| c.work = on),
        habit(p, "notch-answers", t!("notch_answers"), t!("notch_answers_hint"), c.answers, |c, on| c.answers = on),
        item(p, "notch-rest", None, t!("notch_rest"), Some(t!("notch_rest_hint").into()), vec![rest]),
        habit(p, "notch-plain", t!("notch_plain"), t!("notch_plain_hint"), c.plain, |c, on| c.plain = on),
    ];
    // Only a Mac's trackpad taps back.
    if cfg!(target_os = "macos") {
        rows.push(habit(p, "notch-haptics", t!("notch_haptics"), t!("notch_haptics_hint"), c.haptics, |c, on| c.haptics = on));
    }
    card(p, "notch-behavior", Some(t!("notch_behavior")), None, rows)
}

fn cards(s: &Host, p: &Pal) -> El {
    let on = s.prefs.strip.cards;
    let test = button(p, "notch-test", t!("notch_test"), Variant::Neutral, None, true).on_press(|_: &mut Host| island::sample());
    let switch = shell::switch(p, "notch-cards-switch", on).on_press(move |s: &mut Host| s.set_strip(|c| c.cards = !on, true));
    let row = item(p, "notch-cards", None, t!("notch_cards"), Some(t!("notch_cards_hint").into()), vec![test, switch]);
    card(p, "notch-cards-card", None, None, vec![row])
}
