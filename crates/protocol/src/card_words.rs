//! What a card says of itself: whether it waits for an answer, and the plain words a chat's text and a chat app
//! show for one that only shows something.

use crate::{Card, CardSpec, ChartKind};

impl CardSpec {
    /// A card that only shows something: it waits for no answer.
    pub fn shows_only(&self) -> bool {
        matches!(
            self,
            CardSpec::Status { .. }
                | CardSpec::Page { .. }
                | CardSpec::Stats { .. }
                | CardSpec::Chart { .. }
                | CardSpec::Timeline { .. }
                | CardSpec::Items { .. }
                | CardSpec::Connect { .. }
        )
    }

    /// A card that only shows something, in plain words: what a chat's text says for it, and what copying it
    /// copies. `None` for the cards that are answered and for a status or a page, which say themselves.
    pub fn summary(&self) -> Option<String> {
        let num = |v: f64| if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") };
        match self {
            CardSpec::Stats { title, stats } => {
                let parts: Vec<String> = stats
                    .iter()
                    .map(|s| match &s.delta {
                        Some(d) => format!("{}: {} ({d})", s.label, s.value),
                        None => format!("{}: {}", s.label, s.value),
                    })
                    .collect();
                Some(match title {
                    Some(t) => format!("{t} — {}", parts.join(" · ")),
                    None => parts.join(" · "),
                })
            }
            CardSpec::Chart { title, chart: ChartKind::Donut, labels, series, unit } => {
                // Each slice with its value and its share of the ring.
                let unit = unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
                let values: Vec<f64> = series.first().map(|s| s.values.iter().map(|v| v.unwrap_or(0.0)).collect()).unwrap_or_default();
                let sum: f64 = values.iter().sum();
                let lines: Vec<String> = labels
                    .iter()
                    .zip(&values)
                    .map(|(l, v)| match sum > 0.0 {
                        true => format!("{l}: {}{unit} ({}%)", num(*v), (v / sum * 100.0).round()),
                        false => format!("{l}: {}{unit}", num(*v)),
                    })
                    .collect();
                Some(format!("{title}\n{}", lines.join("\n")))
            }
            CardSpec::Chart { title, labels, series, unit, .. } => {
                let unit = unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
                let lines: Vec<String> = series
                    .iter()
                    .map(|s| {
                        let shown: Vec<f64> = s.values.iter().flatten().copied().collect();
                        let lo = shown.iter().copied().fold(f64::INFINITY, f64::min);
                        let hi = shown.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                        match shown.len() {
                            0 => format!("{}: —", s.label),
                            _ if lo == hi => format!("{}: {}{unit}", s.label, num(lo)),
                            _ => format!("{}: {}–{}{unit}", s.label, num(lo), num(hi)),
                        }
                    })
                    .collect();
                let span = match (labels.first(), labels.last()) {
                    (Some(a), Some(b)) if a != b => format!(" ({a} – {b})"),
                    _ => String::new(),
                };
                Some(format!("{title}{span}\n{}", lines.join("\n")))
            }
            CardSpec::Timeline { title, events, .. } => {
                let lines: Vec<String> = events
                    .iter()
                    .map(|e| match &e.end {
                        Some(end) => format!("{}–{end} {}", e.start, e.label),
                        None => format!("{} {}", e.start, e.label),
                    })
                    .collect();
                Some(format!("{title}\n{}", lines.join("\n")))
            }
            CardSpec::Items { title, items, total, .. } => {
                let mut lines: Vec<String> = title.iter().cloned().collect();
                lines.extend(items.iter().map(|i| format!("• {}", i.summary())));
                if let Some(t) = total {
                    lines.push(match &t.note {
                        Some(n) => format!("{}: {} ({n})", t.label, t.value),
                        None => format!("{}: {}", t.label, t.value),
                    });
                }
                Some(lines.join("\n"))
            }
            // In no one language: the service's name and the bot's own words say it.
            CardSpec::Connect { name, why, .. } => Some(format!("🔌 {name} — {why}")),
            _ => None,
        }
    }
}

impl Card {
    /// The chat the person sees the card in and answers it from.
    pub fn place(&self) -> &str {
        self.shown_in.as_deref().unwrap_or(&self.chat)
    }
}

/// A number as a person writes it in a form: `12,5`, `1.250,75`, `1,250.75`, `1.250.000` or `1250.75`. Whichever of a
/// comma and a point comes last is the decimal mark, unless it is the only kind and comes more than once: then it
/// marks the thousands, each group after the first three digits long. Spaces are ignored. `None` for words.
pub fn written_number(written: &str) -> Option<f64> {
    let w: String = written.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let thousands = match (w.matches(',').count(), w.matches('.').count()) {
        (n, 0) if n > 1 => Some(','),
        (0, n) if n > 1 => Some('.'),
        _ => None,
    };
    if let Some(mark) = thousands {
        let mut groups = w.split(mark);
        let mut whole = groups.next()?.to_string();
        for group in groups {
            if group.len() != 3 || !group.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            whole.push_str(group);
        }
        return whole.parse().ok().filter(|v: &f64| v.is_finite());
    }
    let w = match (w.rfind(','), w.rfind('.')) {
        (Some(c), Some(d)) if c > d => w.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => w.replace(',', ""),
        (Some(_), None) => w.replace(',', "."),
        _ => w,
    };
    w.parse().ok().filter(|v: &f64| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::written_number;

    #[test]
    fn a_number_with_its_thousands_marked_more_than_once_is_read_whole() {
        assert_eq!(written_number("1.250.000"), Some(1_250_000.0));
        assert_eq!(written_number("1,250,000"), Some(1_250_000.0));
        assert_eq!(written_number("-1.250.000"), Some(-1_250_000.0));
        assert_eq!(written_number("1.250.000,5"), Some(1_250_000.5));
        assert_eq!(written_number("1,250,000.5"), Some(1_250_000.5));
        assert_eq!(written_number("12,5"), Some(12.5));
        assert_eq!(written_number("1.2.3"), None);
        assert_eq!(written_number("1..250"), None);
    }
}
