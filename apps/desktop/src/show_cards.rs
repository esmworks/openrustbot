//! The cards a bot shows to be read, not answered: headline numbers, a chart over a few labels (or a ring of shares),
//! a day's events on an hour track, and a service the bot needs connected. Each is drawn from its spec alone; a value
//! or an event tells more when the pointer rests on it.

use crate::Host;
use crate::shell::hex;
use crate::text::t;
use protocol::{CardStat, ChartKind, ChartSeries, TimelineEvent, Trend};
use rune::tok::type_;
use rune::{Color, El, Icon, Shape, TextStyle, canvas, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The plot's height; values sit between [`PAD`] from its top and bottom, so the first and last tick's labels
/// centre on their lines.
const CHART_H: f32 = 180.0;
const PAD: f32 = 8.0;
/// A lane of the hour track and the gap between lanes.
const LANE: f32 = 32.0;
const LANE_GAP: f32 = 4.0;
/// An event without an end is drawn this long, in minutes.
const BARE_EVENT: u32 = 30;
/// A donut's size, and its ring's width as a share of its radius.
const RING: f32 = 132.0;
const RING_WIDTH: f32 = 0.34;
/// The chart colours in the server's order, for a donut from a server that gave its slices none.
const SLICE_ORDER: [&str; 8] = ["blue", "orange", "aqua", "yellow", "magenta", "green", "violet", "red"];

macro_rules! lucide {
    ($name:ident, $id:literal, $body:literal) => {
        static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

lucide!(TRENDING_UP, "lb-trending-up", r#"<path d="M16 7h6v6"/><path d="m22 7-8.5 8.5-5-5L2 17"/>"#);
lucide!(TRENDING_DOWN, "lb-trending-down", r#"<path d="M16 17h6v-6"/><path d="m22 17-8.5-8.5-5 5L2 7"/>"#);
lucide!(FLAT, "lb-move-right", r#"<path d="M18 8l4 4-4 4"/><path d="M2 12h20"/>"#);

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// A chart colour the server named, in the step that reads on this theme; every app paints a chart alike.
pub fn chart_color(p: &Pal, name: &str) -> Color {
    let (light, dark) = match name {
        "orange" => ("#eb6834", "#d95926"),
        "aqua" => ("#1baf7a", "#199e70"),
        "yellow" => ("#eda100", "#c98500"),
        "magenta" => ("#e87ba4", "#d55181"),
        "green" => ("#008300", "#0ca30c"),
        "violet" => ("#6250d6", "#9085e9"),
        "red" => ("#e34948", "#e66767"),
        _ => ("#2a78d6", "#3987e5"),
    };
    hex(if p.dark { dark } else { light })
}

fn heading(p: &Pal, words: &str) -> El {
    text(words.to_owned()).font(style(15.0, 500.0)).color(p.text).wrap()
}

/// Headline numbers as tiles side by side, each with what it counts, how it moved and a line under it.
pub fn stats(p: &Pal, title: Option<&str>, stats: &[CardStat]) -> El {
    let tiles = stats.iter().enumerate().map(|(i, s)| tile(p, i, s));
    col()
        .key("stats")
        .w_full()
        .gap(12.0)
        .children(title.map(|t| heading(p, t)))
        .child(row().key("stat-tiles").w_full().gap(10.0).flex_wrap().children(tiles))
}

fn tile(p: &Pal, i: usize, s: &CardStat) -> El {
    let (mark, tint): (&Icon, Color) = match s.trend {
        Some(Trend::Up) => (&TRENDING_UP, p.success),
        Some(Trend::Down) => (&TRENDING_DOWN, p.danger),
        _ => (&FLAT, p.muted),
    };
    let moved = (s.delta.is_some() || matches!(s.trend, Some(Trend::Up | Trend::Down))).then(|| {
        row()
            .key("stat-delta")
            .gap(4.0)
            .center_y()
            .child(icon(mark, 14.0).color(tint))
            .children(s.delta.clone().map(|d| text(d).font(style(13.0, 500.0)).color(tint)))
    });
    col()
        .key(format!("stat-{i}"))
        .w(150.0)
        .grow(1.0)
        .min_w(0.0)
        .px(14.0)
        .py(12.0)
        .gap(4.0)
        .radius(16.0)
        .fill(p.layer2)
        .border(1.0, p.border)
        .child(text(s.label.clone()).font(style(13.0, 400.0)).color(p.muted).truncate())
        .child(text(s.value.clone()).font(style(22.0, 600.0)).color(p.text).wrap())
        .children(moved)
        .children(s.caption.clone().map(|c| text(c).font(style(12.0, 400.0)).color(p.muted).wrap()))
}

/// A number as an axis or a tip shows it: whole numbers plain, large ones shortened, others to two places.
fn number(v: f64) -> String {
    let short = |v: f64, unit: &str| format!("{}{unit}", trim(format!("{v:.1}")));
    match v.abs() {
        a if a >= 1e9 => short(v / 1e9, "B"),
        a if a >= 1e6 => short(v / 1e6, "M"),
        a if a >= 1e4 => short(v / 1e3, "k"),
        _ if v.fract() == 0.0 => format!("{}", v as i64),
        _ => trim(format!("{v:.2}")),
    }
}

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

/// Round steps that cover `lo..hi` (which holds zero) in about four parts.
fn ticks(lo: f64, hi: f64) -> Vec<f64> {
    let span = hi - lo;
    if span <= 0.0 {
        return vec![0.0, 1.0];
    }
    let rough = span / 4.0;
    let mag = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= rough).unwrap_or(10.0 * mag);
    let (first, last) = ((lo / step).floor() as i64, (hi / step).ceil() as i64);
    (first..=last).map(|i| i as f64 * step).collect()
}

/// Bars side by side, or lines, over the labels: one value per label in each series, a gap where there is none.
/// The plot stretches to the card; a press-free column over each label tells its values when the pointer rests.
pub fn chart(
    p: &Pal,
    inner: f32,
    title: &str,
    kind: ChartKind,
    labels: &[String],
    series: &[ChartSeries],
    unit: Option<&str>,
) -> El {
    if kind == ChartKind::Donut
        && let Some(s) = series.first()
    {
        return donut(p, title, labels, s, unit);
    }
    let shown = series.iter().flat_map(|s| s.values.iter().flatten().copied());
    let (lo, hi) = shown.fold((0.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)));
    let ticks = ticks(lo, hi);
    // Ticks always hold at least two values; with none there is no chart to draw.
    let (Some(&bottom), Some(&top)) = (ticks.first(), ticks.last()) else { return el() };
    let span = top - bottom;
    let y = |v: f64| PAD + (CHART_H - 2.0 * PAD) * (1.0 - ((v - bottom) / span) as f32);
    let n = labels.len().max(1) as f32;
    let mut shape = Shape::new().view_box(n, CHART_H);
    for t in &ticks {
        let at = y(*t);
        shape = shape.stroke(vec![[0.0, at], [n, at]], if *t == 0.0 { 1.0 } else { 0.5 }, p.border);
    }
    let zero = y(0.0f64.clamp(bottom, top));
    if kind == ChartKind::Line {
        for s in series {
            let ink = chart_color(p, &s.color);
            let mut run: Vec<[f32; 2]> = Vec::new();
            let mut lines: Vec<Vec<[f32; 2]>> = Vec::new();
            for (i, v) in s.values.iter().enumerate() {
                match v {
                    Some(v) => run.push([i as f32 + 0.5, y(*v)]),
                    None => lines.push(std::mem::take(&mut run)),
                }
            }
            lines.push(run);
            for line in lines.into_iter().filter(|l| !l.is_empty()) {
                // A lone value between gaps is a short dash, so it still shows.
                let line = if let [[x, at]] = line[..] { vec![[x - 0.08, at], [x + 0.08, at]] } else { line };
                shape = shape.stroke(line, 2.0, ink);
            }
        }
    } else {
        let width = 0.7 / series.len().max(1) as f32;
        for (j, s) in series.iter().enumerate() {
            let ink = chart_color(p, &s.color);
            for (i, v) in s.values.iter().enumerate() {
                let Some(v) = v else { continue };
                let (a, b) = (y(*v), zero);
                let x = i as f32 + 0.15 + j as f32 * width;
                shape = shape.rect([x + width * 0.08, a.min(b), width * 0.84, (a - b).abs().max(1.0)], ink);
            }
        }
    }
    let tick_text: Vec<String> = ticks.iter().map(|t| number(*t)).collect();
    let axis_w = tick_text.iter().map(|t| t.chars().count()).max().unwrap_or(1) as f32 * 6.5 + 8.0;
    let axis = col()
        .key("chart-axis")
        .w(axis_w)
        .h(CHART_H)
        .justify_between()
        .children(tick_text.into_iter().rev().map(|t| {
            row().h(2.0 * PAD).w_full().center_y().child(spacer()).child(text(t).font(style(11.0, 400.0)).color(p.muted))
        }));
    // A label every few, so their words never run into each other.
    let longest = labels.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32 * 6.5 + 8.0;
    let every = ((longest * n) / (inner - axis_w - 8.0).max(1.0)).ceil().max(1.0) as usize;
    let unit_words = unit.map(|u| format!(" {u}")).unwrap_or_default();
    let bands = labels.iter().enumerate().map(|(i, l)| {
        let tip: Vec<String> = series
            .iter()
            .map(|s| match s.values.get(i).copied().flatten() {
                Some(v) => format!("{}: {}{unit_words}", s.label, trim(format!("{v:.2}"))),
                None => format!("{}: —", s.label),
            })
            .collect();
        el().key(format!("band-{i}")).w(0.0).grow(1.0).h_full().hover(p.hover).help(format!("{l}\n{}", tip.join("\n")))
    });
    let names = labels.iter().enumerate().map(|(i, l)| {
        let words = if i % every == 0 { l.clone() } else { String::new() };
        row()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .child(spacer())
            .child(text(words).font(style(11.0, 400.0)).color(p.muted).truncate())
            .child(spacer())
    });
    let plot = col()
        .key("chart-plot")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            el().key("chart-area")
                .w_full()
                .h(CHART_H)
                .child(canvas(shape).w_full().h(CHART_H))
                .child(row().key("chart-bands").absolute(0.0, 0.0).w_full().h(CHART_H).children(bands)),
        )
        .child(row().key("chart-labels").w_full().children(names));
    let legend = (series.len() > 1).then(|| {
        row().key("chart-legend").w_full().gap(14.0).flex_wrap().children(series.iter().map(|s| {
            row()
                .gap(6.0)
                .center_y()
                .child(el().w(10.0).h(10.0).radius(3.0).fill(chart_color(p, &s.color)))
                .child(text(s.label.clone()).font(style(12.0, 400.0)).color(p.muted))
        }))
    });
    col()
        .key("chart")
        .w_full()
        .gap(12.0)
        .child(
            row()
                .key("chart-head")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(heading(p, title).grow(1.0).min_w(0.0))
                .children(unit.map(|u| text(u.to_owned()).font(style(12.0, 400.0)).color(p.muted))),
        )
        // The drawing runs from the left, so its axis and its labels do as well.
        .child(row().key("chart-body").dir(rune::Direction::Ltr).w_full().gap(8.0).child(axis).child(plot))
        .children(legend)
}

/// The slices of a ring, as `(from, to)` turns of the circle (0 to 1, clockwise from the top), one for each value;
/// a value of none or below zero is an empty slice.
fn slices(values: &[Option<f64>]) -> Vec<(f32, f32)> {
    let sum: f64 = values.iter().flatten().filter(|v| **v > 0.0).sum();
    let mut at = 0.0f64;
    values
        .iter()
        .map(|v| {
            let share = if sum > 0.0 { v.filter(|v| *v > 0.0).unwrap_or(0.0) / sum } else { 0.0 };
            let from = at;
            at += share;
            (from as f32, at as f32)
        })
        .collect()
}

/// One slice of a ring as a filled outline: the outer arc forwards and the inner one back, a point every few degrees.
fn slice_points(from: f32, to: f32, outer: f32, inner: f32, centre: f32) -> Vec<[f32; 2]> {
    let steps = (((to - from) * 96.0).ceil() as usize).max(2);
    let at = |turn: f32, r: f32| {
        let a = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        [centre + r * a.cos(), centre + r * a.sin()]
    };
    let arc = |r: f32| (0..=steps).map(move |i| at(from + (to - from) * i as f32 / steps as f32, r));
    let mut points: Vec<[f32; 2]> = arc(outer).collect();
    points.extend(arc(inner).collect::<Vec<_>>().into_iter().rev());
    points
}

/// Shares of one series as a ring, with the total in its middle and each slice's label, value and share beside it.
fn donut(p: &Pal, title: &str, labels: &[String], s: &ChartSeries, unit: Option<&str>) -> El {
    let unit_words = unit.map(|u| format!(" {u}")).unwrap_or_default();
    let ink = |i: usize| {
        let name = s.colors.get(i).map(String::as_str).or_else(|| SLICE_ORDER.get(i % SLICE_ORDER.len()).copied());
        chart_color(p, name.unwrap_or("blue"))
    };
    let parts = slices(&s.values);
    let total: f64 = s.values.iter().flatten().filter(|v| **v > 0.0).sum();
    let (outer, centre) = (50.0, 50.0);
    let inner = outer * (1.0 - RING_WIDTH);
    // An empty ring first, so slices of nothing still leave a ring to read.
    let mut shape = Shape::new().view_box(100.0, 100.0).fill(slice_points(0.0, 1.0, outer, inner, centre), p.layer2);
    for (i, (from, to)) in parts.iter().enumerate() {
        if to > from {
            // A hair between slices, so two close colours still read as two.
            let gap = if parts.len() > 1 { 0.002 } else { 0.0 };
            shape = shape.fill(slice_points(from + gap, (to - gap).max(from + gap), outer, inner, centre), ink(i));
        }
    }
    let ring = el()
        .key("donut-ring")
        .w(RING)
        .h(RING)
        .child(canvas(shape).w(RING).h(RING))
        .child(
            col()
                .key("donut-total")
                .absolute(0.0, 0.0)
                .w(RING)
                .h(RING)
                .center()
                .child(text(number(total)).font(style(18.0, 600.0)).color(p.text))
                .children(unit.map(|u| text(u.to_owned()).font(style(11.0, 400.0)).color(p.muted))),
        );
    let rows = labels.iter().enumerate().map(|(i, l)| {
        let v = s.values.get(i).copied().flatten().unwrap_or(0.0);
        let share = if total > 0.0 { format!("{}%", (v.max(0.0) / total * 100.0).round()) } else { String::new() };
        row()
            .key(format!("slice-{i}"))
            .w_full()
            .gap(8.0)
            .center_y()
            .help(format!("{l}: {}{unit_words} {share}", trim(format!("{v:.2}"))))
            .child(el().w(10.0).h(10.0).radius(3.0).fill(ink(i)))
            .child(text(l.clone()).font(style(13.0, 400.0)).color(p.text).truncate().grow(1.0).min_w(0.0))
            .child(text(share).font(style(12.0, 400.0)).color(p.muted))
            .child(text(format!("{}{unit_words}", trim(format!("{v:.2}")))).font(style(13.0, 500.0)).color(p.text))
    });
    col()
        .key("chart")
        .w_full()
        .gap(12.0)
        .child(heading(p, title))
        .child(
            row()
                .key("donut-body")
                .w_full()
                .gap(16.0)
                .center_y()
                .child(ring)
                .child(col().key("donut-slices").grow(1.0).min_w(0.0).gap(6.0).children(rows)),
        )
}

/// `09:30` as minutes into the day.
fn minutes(clock: &str) -> Option<u32> {
    let (h, m) = clock.split_once(':')?;
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().get(..2).unwrap_or(m).parse().ok()?);
    (h <= 24 && m < 60).then_some(h * 60 + m)
}

fn clock(at: u32) -> String {
    format!("{:02}:{:02}", at / 60, at % 60)
}

/// A day on an hour track: each event a block in its colour, ones that overlap in lanes below. Resting the pointer
/// on a block tells its time, its words and its detail.
pub fn timeline(p: &Pal, title: &str, day: Option<&str>, events: &[TimelineEvent]) -> El {
    let placed: Vec<(u32, u32, &TimelineEvent)> = events
        .iter()
        .filter_map(|e| {
            let start = minutes(&e.start)?;
            let end = e.end.as_deref().and_then(minutes).filter(|end| *end > start).unwrap_or(start + BARE_EVENT);
            Some((start, end.min(24 * 60), e))
        })
        .collect();
    let first = placed.iter().map(|e| e.0).min().unwrap_or(9 * 60);
    let last = placed.iter().map(|e| e.1).max().unwrap_or(17 * 60);
    let hours = (last.div_ceil(60) - first / 60).max(2);
    let step = match hours {
        0..=8 => 60,
        9..=16 => 120,
        _ => 180,
    };
    let lo = first / step * step;
    let hi = (last.div_ceil(step) * step).max(lo + 2 * 60).min(24 * 60);
    // The first lane whose last event has ended takes the next one.
    let mut lanes: Vec<Vec<(u32, u32, &TimelineEvent)>> = Vec::new();
    for e in &placed {
        match lanes.iter_mut().find(|l| l.last().is_some_and(|x| x.1 <= e.0)) {
            Some(lane) => lane.push(*e),
            None => lanes.push(vec![*e]),
        }
    }
    let track_h = lanes.len().max(1) as f32 * (LANE + LANE_GAP) - LANE_GAP + 8.0;
    let span = (hi - lo) as f32;
    let mut grid = Shape::new().view_box(span, 1.0);
    for at in (lo..=hi).step_by(step as usize) {
        let x = (at - lo) as f32;
        grid = grid.stroke(vec![[x, 0.0], [x, 1.0]], 1.0, p.border.alpha(0.7));
    }
    let lane_rows = lanes.iter().enumerate().map(|(n, lane)| {
        let mut out = row().key(format!("lane-{n}")).w_full().h(LANE);
        let mut cursor = lo;
        for (i, (start, end, e)) in lane.iter().enumerate() {
            out = out.child(el().w(0.0).grow((start - cursor) as f32)).child(block(p, n, i, *start, *end, e));
            cursor = *end;
        }
        out.child(el().w(0.0).grow(hi.saturating_sub(cursor) as f32))
    });
    let ticks = (lo..hi).step_by(step as usize).map(|at| {
        row().w(0.0).grow(step as f32).min_w(0.0).child(text(clock(at)).font(style(11.0, 400.0)).color(p.muted))
    });
    col()
        .key("timeline")
        .w_full()
        .gap(6.0)
        .child(heading(p, title))
        .children(day.map(|d| text(d.to_owned()).font(style(13.0, 400.0)).color(p.muted).mt(-4.0)))
        .child(
            // The hour lines lie under the lanes: an element out of flow is painted over the ones in it.
            el().key("timeline-track")
                .dir(rune::Direction::Ltr)
                .w_full()
                .h(track_h)
                .radius(10.0)
                .border(1.0, p.border)
                .fill(p.layer2.alpha(0.5))
                .child(canvas(grid).w_full().h(track_h))
                .child(col().key("timeline-lanes").absolute(0.0, 0.0).w_full().h(track_h).py(4.0).gap(LANE_GAP).children(lane_rows)),
        )
        .child(row().key("timeline-hours").dir(rune::Direction::Ltr).w_full().children(ticks))
}

fn block(p: &Pal, lane: usize, i: usize, start: u32, end: u32, e: &TimelineEvent) -> El {
    let ink = chart_color(p, &e.color);
    let time = match &e.end {
        Some(_) => format!("{}–{}", clock(start), clock(end)),
        None => clock(start),
    };
    let tip = match &e.detail {
        Some(d) => format!("{time} {}\n{d}", e.label),
        None => format!("{time} {}", e.label),
    };
    // A tint of its colour on a solid ground, so the hour lines under it don't show through.
    let inside = row()
        .w_full()
        .h_full()
        .fill(ink.alpha(0.16))
        .hover(ink.alpha(0.26))
        .child(el().w(3.0).h_full().fill(ink))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .px(6.0)
                .justify_center()
                .child(text(e.label.clone()).font(style(12.0, 500.0)).color(p.text).truncate())
                .child(text(time.clone()).font(style(11.0, 400.0)).color(p.muted).truncate()),
        );
    el().key(format!("event-{lane}-{i}"))
        .label(format!("{time} {}", e.label))
        .help(tip)
        .w(0.0)
        .grow((end - start) as f32)
        .min_w(4.0)
        .h_full()
        .radius(6.0)
        .clip_rounded(6.0)
        .fill(p.layer1)
        .child(inside)
}

/// A service the bot needs and the person has not connected: what the bot needs it for, and a button that opens the
/// service's page under Keşfet › Bağlantılar. Once the person connects it and the bot may use it, the server wakes
/// the bot to go on and marks the card connected.
pub fn connect(p: &Pal, body: El, card: &str, service: &str, name: &str, why: &str, connected: bool) -> El {
    let action = if connected {
        text(t!("discover_status_connected")).font(type_::LABEL).color(p.success)
    } else {
        let target = service.to_owned();
        button(p, &format!("connect-card-{card}"), t!("discover_connect"), Variant::Submit, None, true).on_press(move |s: &mut Host| {
            s.discover.part = crate::discover::Part::Connections;
            s.open_tool(crate::today::Tool::Discover);
            s.open_service(&target);
        })
    };
    body.child(
        row()
            .key("connect-head")
            .w_full()
            .gap(12.0)
            .center_y()
            .child(crate::discover_apps::logo(p, Some(service), name, 40.0))
            .child(
                col()
                    .key("connect-words")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(name.to_owned()).font(TextStyle::new(15.0, 500.0)).color(p.text).truncate())
                    .child(text(why.to_owned()).font(type_::LABEL).color(p.muted).wrap()),
            )
            .child(action),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round_and_hold_the_values_and_zero() {
        assert_eq!(ticks(0.0, 7.0), vec![0.0, 2.0, 4.0, 6.0, 8.0]);
        assert_eq!(ticks(-3.0, 9.0), vec![-5.0, 0.0, 5.0, 10.0]);
        assert_eq!(ticks(0.0, 0.0), vec![0.0, 1.0]);
    }

    #[test]
    fn numbers_read_short() {
        assert_eq!((number(12.0), number(2.5), number(12500.0), number(3_400_000.0)), ("12".into(), "2.5".into(), "12.5k".into(), "3.4M".into()));
        assert_eq!((minutes("09:30"), minutes("24:00"), minutes("x")), (Some(570), Some(1440), None));
    }

    #[test]
    fn a_ring_shares_its_turn_among_the_values() {
        assert_eq!(slices(&[Some(1.0), None, Some(3.0)]), vec![(0.0, 0.25), (0.25, 0.25), (0.25, 1.0)]);
        assert_eq!(slices(&[Some(0.0), Some(-2.0)]), vec![(0.0, 0.0), (0.0, 0.0)], "nothing to share leaves empty slices");
        let outline = slice_points(0.0, 0.25, 50.0, 30.0, 50.0);
        assert_eq!(outline.first().map(|p| [p[0].round(), p[1].round()]), Some([50.0, 0.0]), "a slice starts at the top");
        assert_eq!(outline.last().map(|p| [p[0].round(), p[1].round()]), Some([50.0, 20.0]), "and comes back on the inner arc");
    }
}
