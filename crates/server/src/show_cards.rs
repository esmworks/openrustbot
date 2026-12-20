//! Cards that only show something: headline numbers, a chart (bars, lines or a donut of shares) and a day's timeline,
//! made with the `show_card` tool.
//! What a bot writes is checked here once, so every app reads the same small, sound card: limits are kept, a
//! colour name is read as one of the chart colours, and a series or event without one takes the next free colour
//! in a fixed order, so the same card always paints alike.

use anyhow::{bail, Context};
use protocol::{CardSpec, CardStat, ChartKind, ChartSeries, TimelineEvent, Trend};
use serde_json::Value;

pub const NAME: &str = "show_card";

const TITLE_MAX: usize = 200;
const LABEL_MAX: usize = 80;
const VALUE_MAX: usize = 40;
const CAPTION_MAX: usize = 200;
const DETAIL_MAX: usize = 500;
const STATS_MAX: usize = 6;
const LABELS_MAX: usize = 60;
const SERIES_MAX: usize = 6;
const EVENTS_MAX: usize = 24;
/// A donut's slices: one colour each, so no two share one; past it the small ones go into an "other" slice.
const SLICES_MAX: usize = COLORS.len();

/// The chart colours, in the order a series or an event without one takes them.
pub const COLORS: [&str; 8] = ["blue", "orange", "aqua", "yellow", "magenta", "green", "violet", "red"];

/// A colour as a bot names it (`purple`, `teal-500`, `success`), read as the nearest chart colour.
fn color_of(word: &str) -> Option<&'static str> {
    let w = word.trim().to_lowercase();
    let w = w.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(['-', '_', ' ']);
    Some(match w {
        "blue" | "primary" | "info" | "sky" => "blue",
        "orange" | "caution" => "orange",
        "aqua" | "teal" | "cyan" | "mint" | "emerald" => "aqua",
        "yellow" | "amber" | "gold" | "warning" => "yellow",
        "magenta" | "pink" | "rose" | "fuchsia" => "magenta",
        "green" | "success" | "lime" => "green",
        "violet" | "purple" | "indigo" => "violet",
        "red" | "danger" | "error" => "red",
        _ => return None,
    })
}

/// Each item's colour: the one it names, else the next one no item named.
fn colors(named: &[Option<&'static str>]) -> Vec<String> {
    let free: Vec<&str> = COLORS.iter().copied().filter(|c| !named.contains(&Some(*c))).collect();
    let mut next = 0;
    named
        .iter()
        .map(|n| {
            n.unwrap_or_else(|| {
                let c = free.get(next % free.len().max(1)).copied().unwrap_or(COLORS[0]);
                next += 1;
                c
            })
            .to_owned()
        })
        .collect()
}

fn text(v: &Value, key: &str, what: &str, max: usize, needed: bool) -> anyhow::Result<Option<String>> {
    let raw = match &v[key] {
        Value::Null => None,
        Value::String(s) => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => bail!("{what} is text."),
    }
    .filter(|s| !s.is_empty());
    match raw {
        None if needed => bail!("{what} is needed."),
        Some(s) if s.chars().count() > max => bail!("{what} is at most {max} characters."),
        other => Ok(other),
    }
}

fn list<'a>(v: &'a Value, key: &str, what: &str, max: usize) -> anyhow::Result<&'a Vec<Value>> {
    v[key].as_array().filter(|l| (1..=max).contains(&l.len())).with_context(|| format!("Give 1 to {max} {what}."))
}

/// `HH:MM` (or `H.MM`, or the time of an ISO date and time) as minutes from midnight.
fn minutes(clock: &str) -> Option<u32> {
    let s = clock.trim();
    let s = s.split_once(['T', ' ']).map_or(s, |(_, t)| t);
    let (h, m) = s.split_once([':', '.'])?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.get(..2)?.parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// A value written as text, with `.` or `,` as its decimal or thousands mark. One mark before exactly three digits
/// ("12,500", "1.250") is a thousands mark in one language and a decimal mark in another, so it is not guessed.
fn chart_number(written: &str) -> Option<f64> {
    let w: String = written.chars().filter(|c| !c.is_whitespace()).collect();
    let marks: Vec<usize> = w.match_indices([',', '.']).map(|(at, _)| at).collect();
    if let [at] = marks.as_slice()
        && w.get(at + 1..).is_some_and(|rest| rest.len() == 3 && rest.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    protocol::written_number(&w)
}

/// The card `show_card` asks for, checked.
pub fn spec(args: &Value) -> anyhow::Result<CardSpec> {
    match args["kind"].as_str().unwrap_or_default() {
        "stats" => stats(args),
        "chart" => chart(args),
        "timeline" => timeline(args),
        "items" => crate::show_items::spec(args),
        other => bail!("kind is stats, chart, timeline or items, not {other:?}."),
    }
}

fn stats(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text(args, "title", "The title", TITLE_MAX, false)?;
    let mut stats = vec![];
    for s in list(args, "stats", "stats", STATS_MAX)? {
        let trend = match s["trend"].as_str() {
            None => None,
            Some("up") => Some(Trend::Up),
            Some("down") => Some(Trend::Down),
            Some("flat") => Some(Trend::Flat),
            Some(other) => bail!("A trend is up, down or flat, not {other:?}."),
        };
        stats.push(CardStat {
            label: text(s, "label", "A stat's label", LABEL_MAX, true)?.unwrap_or_default(),
            value: text(s, "value", "A stat's value", VALUE_MAX, true)?.unwrap_or_default(),
            delta: text(s, "delta", "A stat's delta", VALUE_MAX, false)?,
            trend,
            caption: text(s, "caption", "A stat's caption", CAPTION_MAX, false)?,
        });
    }
    Ok(CardSpec::Stats { title, stats })
}

fn chart(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text(args, "title", "The title", TITLE_MAX, true)?.unwrap_or_default();
    let chart = match args["chart"].as_str().unwrap_or("bar") {
        "bar" => ChartKind::Bar,
        "line" => ChartKind::Line,
        "donut" => ChartKind::Donut,
        other => bail!("chart is bar, line or donut, not {other:?}."),
    };
    let labels: Vec<String> = list(args, "labels", "labels", LABELS_MAX)?
        .iter()
        .map(|l| match l {
            Value::String(s) => Ok(s.trim().chars().take(LABEL_MAX).collect()),
            Value::Number(n) => Ok(n.to_string()),
            _ => bail!("A label is text."),
        })
        .collect::<anyhow::Result<_>>()?;
    let mut named = vec![];
    let mut series = vec![];
    for s in list(args, "series", "series", SERIES_MAX)? {
        let label = text(s, "label", "A series' label", LABEL_MAX, true)?.unwrap_or_default();
        let raw = s["values"].as_array().context("A series has values, one for each label.")?;
        if raw.len() != labels.len() {
            bail!("The series {label:?} has {} values for {} labels; give one for each label (null for none).", raw.len(), labels.len());
        }
        let values: Vec<Option<f64>> = raw
            .iter()
            .map(|v| match v {
                Value::Null => Ok(None),
                Value::Number(n) => Ok(n.as_f64().filter(|f| f.is_finite())),
                Value::String(s) => chart_number(s).map(Some).with_context(|| {
                    format!("The series {label:?} has a value that is not a number read one way only: {s:?}; give it as a plain number, like 12500 or 12.5.")
                }),
                _ => bail!("The series {label:?} has a value that is not a number."),
            })
            .collect::<anyhow::Result<_>>()?;
        if values.iter().all(Option::is_none) {
            bail!("The series {label:?} has no value.");
        }
        named.push(s["color"].as_str().and_then(color_of));
        series.push(ChartSeries { label, values, color: String::new(), colors: vec![] });
    }
    for (s, c) in series.iter_mut().zip(colors(&named)) {
        s.color = c;
    }
    let unit = text(args, "unit", "The unit", 16, false)?;
    if chart == ChartKind::Donut {
        donut(&labels, &mut series, args)?;
    }
    Ok(CardSpec::Chart { title, chart, labels, series, unit })
}

/// A donut is one series of shares: none below zero, some above it, few enough slices to tell apart. Its slices take
/// their colours as a series does, from `slice_colors` or in order.
fn donut(labels: &[String], series: &mut [ChartSeries], args: &Value) -> anyhow::Result<()> {
    let [s] = series else { bail!("A donut has one series: the value of each slice.") };
    if labels.len() > SLICES_MAX {
        bail!("A donut has at most {SLICES_MAX} slices; put the small ones together in one, such as \"Other\".");
    }
    if s.values.iter().flatten().any(|v| *v < 0.0) {
        bail!("A donut's values are shares, none below zero.");
    }
    if !s.values.iter().flatten().any(|v| *v > 0.0) {
        bail!("A donut needs a value above zero.");
    }
    let named: Vec<Option<&'static str>> = (0..labels.len()).map(|i| args.get("slice_colors").and_then(|c| c.get(i)).and_then(Value::as_str).and_then(color_of)).collect();
    s.colors = colors(&named);
    Ok(())
}

fn timeline(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text(args, "title", "The title", TITLE_MAX, true)?.unwrap_or_default();
    let day = text(args, "day", "The day", 10, false)?;
    if let Some(d) = &day
        && d.parse::<jiff::civil::Date>().is_err()
    {
        bail!("The day is YYYY-MM-DD, not {d:?}.");
    }
    let mut named = vec![];
    let mut events = vec![];
    for e in list(args, "events", "events", EVENTS_MAX)? {
        let label = text(e, "label", "An event's label", LABEL_MAX, true)?.unwrap_or_default();
        let start_text = text(e, "start", "An event's start", 32, true)?.unwrap_or_default();
        let start = minutes(&start_text).with_context(|| format!("The start of {label:?} is a time like 09:30, not {start_text:?}."))?;
        let end = match text(e, "end", "An event's end", 32, false)? {
            None => None,
            Some(t) => {
                let end = minutes(&t).with_context(|| format!("The end of {label:?} is a time like 17:00, not {t:?}."))?;
                // A night past midnight is not one day's: the bot learns its event was not drawn as meant.
                if end <= start {
                    bail!("The end of {label:?} is not after its start; a day's timeline runs from 00:00 to 24:00.");
                }
                Some(end)
            }
        };
        named.push(e["color"].as_str().and_then(color_of));
        let detail = text(e, "detail", "An event's detail", DETAIL_MAX, false)?;
        events.push((start, TimelineEvent { label, start: clock(start), end: end.map(clock), detail, color: String::new() }));
    }
    for ((_, e), c) in events.iter_mut().zip(colors(&named)) {
        e.color = c;
    }
    events.sort_by_key(|(start, _)| *start);
    Ok(CardSpec::Timeline { title, day, events: events.into_iter().map(|(_, e)| e).collect() })
}

/// The tool, for the bot's list.
pub fn tool() -> crate::mcp::Tool {
    let mut input_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["stats", "chart", "timeline", "items"] },
            "title": { "type": "string" },
            "stats": { "type": "array", "items": { "type": "object", "properties": {
                "label": { "type": "string" }, "value": { "type": "string" }, "delta": { "type": "string" },
                "trend": { "type": "string", "enum": ["up", "down", "flat"] }, "caption": { "type": "string" }
            }, "required": ["label", "value"] } },
            "chart": { "type": "string", "enum": ["bar", "line", "donut"] },
            "slice_colors": { "type": "array", "items": { "type": "string" } },
            "labels": { "type": "array", "items": { "type": "string" } },
            "series": { "type": "array", "items": { "type": "object", "properties": {
                "label": { "type": "string" }, "values": { "type": "array", "items": { "type": ["number", "null"] } },
                "color": { "type": "string" }
            }, "required": ["label", "values"] } },
            "unit": { "type": "string" },
            "day": { "type": "string" },
            "events": { "type": "array", "items": { "type": "object", "properties": {
                "label": { "type": "string" }, "start": { "type": "string" }, "end": { "type": "string" },
                "detail": { "type": "string" }, "color": { "type": "string" }
            }, "required": ["label", "start"] } }
        },
        "required": ["kind"]
    });
    if let Some(props) = input_schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.extend(crate::show_items::schema_properties());
    }
    crate::mcp::Tool {
        name: NAME,
        description: DESCRIPTION.get_or_init(|| format!("{SHOWN} {}", crate::show_items::ABOUT)).as_str(),
        input_schema,
    }
}

static DESCRIPTION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

const SHOWN: &str = "Show the person numbers at a glance in the chat; nothing to answer, does not wait. \
                      kind \"stats\": up to 6 headline numbers, each {label, value as shown (\"₺12.500\", \"%94\"), \
                      delta (\"+12%\"), trend up|down|flat, caption}. kind \"chart\": bars or lines (chart: bar|line) \
                      over up to 60 labels, with up to 6 series, each {label, values: one number (or null) for each \
                      label, color}, and a unit written after the values; chart: donut shows the shares of one \
                      series as a ring, a slice for each label (up to 8, colours in slice_colors), for where money or \
                      time went. kind \"timeline\": a day's events on its \
                      hours, up to 24, each {label, start \"HH:MM\", end \"HH:MM\", detail, color}, with day \
                      YYYY-MM-DD when it is not today. Colors: blue, orange, aqua, yellow, magenta, green, violet, \
                      red; left out, each takes the next free one. Use it when numbers say more than a sentence; \
                      write what they mean in your message as well.";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_chart_takes_free_colors_in_order_and_one_value_for_each_label() {
        let spec = spec(&json!({
            "kind": "chart", "title": "Satış", "labels": ["Eki", "Kas", "Ara"],
            "series": [{ "label": "2025", "values": [1, null, "3,5"] }, { "label": "2026", "values": [2, 3, 4], "color": "blue-500" }]
        }))
        .unwrap();
        let CardSpec::Chart { series, chart, .. } = &spec else { panic!() };
        assert_eq!(*chart, ChartKind::Bar);
        assert_eq!(series[0].values, vec![Some(1.0), None, Some(3.5)]);
        assert_eq!((series[0].color.as_str(), series[1].color.as_str()), ("orange", "blue"), "blue is named, so the first free one is orange");
        assert!(spec.summary().unwrap().contains("2025: 1–3.5"));
        // A value that reads two ways, or as no finite number, is refused rather than drawn wrong.
        for odd in ["12,500", "1.250", "inf", "NaN"] {
            let one = json!({ "kind": "chart", "title": "x", "labels": ["a"], "series": [{ "label": "s", "values": [odd] }] });
            assert!(super::spec(&one).is_err(), "{odd}");
        }
        assert_eq!(chart_number("1.234,5"), Some(1234.5));
        assert_eq!(chart_number("12,500.75"), Some(12500.75));
        let short = json!({ "kind": "chart", "title": "x", "labels": ["a", "b"], "series": [{ "label": "s", "values": [1] }] });
        assert!(super::spec(&short).unwrap_err().to_string().contains("1 values for 2 labels"));
    }

    #[test]
    fn a_timeline_reads_times_sorts_its_events_and_refuses_a_night() {
        let spec = spec(&json!({ "kind": "timeline", "title": "Pazartesi", "events": [
            { "label": "Servis", "start": "14.00", "end": "15:30" },
            { "label": "Toplantı", "start": "2026-12-08T09:00:00", "end": "10:00", "color": "success" }
        ] }))
        .unwrap();
        let CardSpec::Timeline { events, .. } = &spec else { panic!() };
        assert_eq!(events.iter().map(|e| (e.start.as_str(), e.color.as_str())).collect::<Vec<_>>(), [("09:00", "green"), ("14:00", "blue")]);
        let night = json!({ "kind": "timeline", "title": "x", "events": [{ "label": "Gece", "start": "22:00", "end": "06:00" }] });
        assert!(super::spec(&night).is_err());
        assert!(super::spec(&json!({ "kind": "timeline", "title": "x", "events": [{ "label": "a", "start": "9" }] })).is_err());
    }

    #[test]
    fn stats_keep_their_words_and_refuse_too_many() {
        let spec = spec(&json!({ "kind": "stats", "stats": [{ "label": "Ciro", "value": 12500, "delta": "+12%", "trend": "up" }] })).unwrap();
        assert_eq!(spec.summary().unwrap(), "Ciro: 12500 (+12%)");
        let many: Vec<_> = (0..7).map(|i| json!({ "label": i.to_string(), "value": "1" })).collect();
        assert!(super::spec(&json!({ "kind": "stats", "stats": many })).is_err());
        assert!(super::spec(&json!({ "kind": "pie" })).is_err());
    }

    #[test]
    fn a_donut_is_one_series_of_shares_with_a_colour_for_each_slice() {
        let spec = spec(&json!({
            "kind": "chart", "chart": "donut", "title": "Kasım", "unit": "TL", "labels": ["Kira", "Market", "Diğer"],
            "series": [{ "label": "Harcama", "values": [1240, 760, null] }], "slice_colors": [null, "blue"]
        }))
        .unwrap();
        let CardSpec::Chart { series, chart, .. } = &spec else { panic!() };
        assert_eq!(*chart, ChartKind::Donut);
        assert_eq!(series[0].colors, ["orange", "blue", "aqua"], "the named one keeps blue, the others take the free ones");
        assert_eq!(spec.summary().unwrap(), "Kasım\nKira: 1240 TL (62%)\nMarket: 760 TL (38%)\nDiğer: 0 TL (0%)");
        let two = json!({ "kind": "chart", "chart": "donut", "title": "x", "labels": ["a"], "series": [{ "label": "s", "values": [1] }, { "label": "t", "values": [2] }] });
        assert!(super::spec(&two).is_err());
        let below = json!({ "kind": "chart", "chart": "donut", "title": "x", "labels": ["a", "b"], "series": [{ "label": "s", "values": [3, -1] }] });
        assert!(super::spec(&below).is_err());
        let labels: Vec<String> = (0..9).map(|i| i.to_string()).collect();
        let many = json!({ "kind": "chart", "chart": "donut", "title": "x", "labels": labels, "series": [{ "label": "s", "values": vec![1; 9] }] });
        assert!(super::spec(&many).unwrap_err().to_string().contains("Other"));
    }
}
