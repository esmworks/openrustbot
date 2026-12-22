//! How a cell's number is written in the box the person types in, and read back from it: as the app's language writes
//! numbers and dates, and as the cell's own format shows them. What the box holds is always read back as the number
//! it was written from, so a cell opened and corrected in one place keeps the rest.

use gridcraft_core::parse::{Parsed, parse_input_in};
use gridcraft_core::region::{DateOrder, Region, default_region, lookup};
use gridcraft_core::{DateSystem, Value as Held};
use gridcraft_numfmt::NumberFormat;
use serde_json::Value;

/// What a cell's format makes of a number typed in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Kind {
    #[default]
    Plain,
    /// It shows as a day, a time or both.
    Date,
    /// It shows as a percentage: `20` typed there is 20%.
    Percent,
    /// Everything typed there is words.
    Text,
}

impl Kind {
    pub(super) fn of(format: &NumberFormat) -> Kind {
        match () {
            () if format.is_text() => Kind::Text,
            () if format.is_date() => Kind::Date,
            () if format.is_percent() => Kind::Percent,
            () => Kind::Plain,
        }
    }
}

/// How a workbook counts its days, and how the person writes numbers and dates.
#[derive(Clone, Copy, Debug)]
pub(super) struct Written {
    system: DateSystem,
    region: &'static Region,
}

impl Default for Written {
    fn default() -> Self {
        Written { system: DateSystem::default(), region: default_region() }
    }
}

impl Written {
    /// As the language `id` of the app writes them. One the library has no region for takes that of a language which
    /// writes numbers and dates the same way.
    pub(super) fn new(system: DateSystem, id: &str) -> Written {
        let tag = match id {
            "tr" => "de",
            "pl" | "uk" => "ru",
            "id" | "vi" => "it",
            "ar" => "en-GB",
            "hi" => "en-IN",
            other => other,
        };
        Written { system, region: lookup(tag) }
    }

    /// `n` for the box of a cell of this `kind`.
    pub(super) fn number(self, n: f64, kind: Kind, format: &NumberFormat) -> String {
        let plain = |n: f64| Held::number(n).display().replace('.', &self.region.decimal.to_string());
        match kind {
            Kind::Percent => format!("{}%", plain(n * 100.0)),
            Kind::Date => self.moment(n, format).unwrap_or_else(|| plain(n)),
            Kind::Plain | Kind::Text => plain(n),
        }
    }

    /// `n` as a day, a time or both; none when that would not be read back as the same moment.
    fn moment(self, n: f64, format: &NumberFormat) -> Option<String> {
        let at = gridcraft_core::date::datetime_from_serial(self.system, n)?;
        // A length of time (`[h]:mm`) goes on past a day's hours.
        let length = format.date_shape(n).is_none();
        let hours = if length { (n * 24.0 + 1e-6).floor() as i64 } else { i64::from(at.hour) };
        let seconds = if at.second == 0 { String::new() } else { format!(":{:02}", at.second) };
        let time = format!("{hours:02}:{:02}{seconds}", at.minute);
        let (y, m, d, sep) = (at.year, at.month, at.day, self.region.date_sep);
        let day = match self.region.date_order {
            DateOrder::Dmy => format!("{d:02}{sep}{m:02}{sep}{y}"),
            DateOrder::Mdy => format!("{m}{sep}{d}{sep}{y}"),
            DateOrder::Ymd => format!("{y}{sep}{m:02}{sep}{d:02}"),
        };
        let words = match () {
            () if length || n < 1.0 => time,
            () if n.fract() == 0.0 => day,
            () => format!("{day} {time}"),
        };
        self.read(&words, self.region).is_some_and(|(back, _)| (back - n).abs() < 1e-9).then_some(words)
    }

    /// The number `words` are in `region`, and the format they are written in.
    fn read(self, words: &str, region: &Region) -> Option<(f64, Option<&'static str>)> {
        match parse_input_in(words, self.system, region) {
            Parsed { value: Held::Number(n), format } => Some((n, format)),
            _ => None,
        }
    }

    /// What the server is given for the words typed in a cell of this `kind`.
    pub(super) fn value_of(self, typed: &str, kind: Kind) -> Value {
        let words = typed.trim();
        if words.is_empty() {
            return Value::Null;
        }
        // Kept as text by the person: the mark goes, but where the server needs it to tell the text from a formula.
        if let Some(text) = typed.strip_prefix('\'') {
            return if text.starts_with('=') { typed.into() } else { text.into() };
        }
        if kind == Kind::Text {
            return if typed.starts_with('=') { format!("'{typed}").into() } else { typed.into() };
        }
        if words.starts_with('=') {
            return words.into();
        }
        // A phone number or an account number is digits, not an amount: as a number it would lose its zero or its end.
        let digits = words.bytes().all(|b| b.is_ascii_digit());
        if digits && (words.len() > 15 || (words.len() > 1 && words.starts_with('0'))) {
            return words.into();
        }
        if let Held::Bool(b) = parse_input_in(words, self.system, self.region).value {
            return b.into();
        }
        // A date is a number only a date's format shows as one; elsewhere it stays as it was typed.
        let day = |f: Option<&str>| f.is_some_and(|f| f.contains(['y', 'd', 'h', 'm']));
        let own = self.read(words, self.region).filter(|(_, f)| kind == Kind::Date || !day(*f));
        // What the person's own way of writing leaves unread may still be a number with the other decimal mark. A day
        // is taken from there only with its month's name in it: in digits alone it could name another.
        let found = own.or_else(|| {
            let other = decimal_point(words);
            let named = kind == Kind::Date && words.contains(|c: char| c.is_ascii_alphabetic());
            self.read(other.as_deref().unwrap_or(words), default_region()).filter(|(_, f)| named || !day(*f))
        });
        let Some((n, format)) = found else { return typed.into() };
        // Divided as it is written, so `7` is the 0.07 that `7%` is.
        let n = if kind == Kind::Percent && !format.is_some_and(|f| f.contains('%')) { n / 100.0 } else { n };
        if n.fract() == 0.0 && n.abs() < 1e15 {
            return Value::from(n as i64);
        }
        serde_json::Number::from_f64(n).map_or_else(|| typed.into(), Value::Number)
    }
}

/// A number typed with a decimal comma, as much of the world writes it, in the form the sheet reads: `12,5` and
/// `1.250,50`. `1,250` is left as it is, a thousand in the sheet's own form.
fn decimal_point(typed: &str) -> Option<String> {
    let (whole, part) = typed.rsplit_once(',')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let sign = if whole.starts_with('-') { "-" } else { "" };
    let whole = whole.trim_start_matches('-');
    let grouped = whole.contains('.');
    let whole_ok = if grouped {
        let mut groups = whole.split('.');
        groups.next().is_some_and(|g| digits(g) && g.len() <= 3) && groups.all(|g| digits(g) && g.len() == 3)
    } else {
        digits(whole)
    };
    let percent = part.ends_with('%');
    let part = part.trim_end_matches('%').trim_end();
    (whole_ok && digits(part) && (grouped || part.len() != 3)).then(|| format!("{sign}{}.{part}{}", whole.replace('.', ""), if percent { "%" } else { "" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(id: &str) -> Written {
        Written::new(DateSystem::default(), id)
    }

    #[test]
    fn typed_words_are_what_the_person_means_by_them() {
        let read = |typed: &str| of("en").value_of(typed, Kind::Plain);
        assert_eq!([read("12"), read("-3.5"), read("12,5"), read("1.250,50"), read("1,250")], [json!(12), json!(-3.5), json!(12.5), json!(1250.5), json!(1250)]);
        assert_eq!([read("%15"), read("15%"), read("7,5%")], [json!("%15"), json!(0.15), json!(0.075)]);
        assert_eq!([read(" "), read("=A1*2"), read("'=A1"), read("'12"), read("true")], [json!(null), json!("=A1*2"), json!("'=A1"), json!("12"), json!(true)]);
        assert_eq!([read("05321234567"), read("0"), read("12345678901234567890"), read("Vida, somun")], [json!("05321234567"), json!(0), json!("12345678901234567890"), json!("Vida, somun")]);
        assert_eq!(read("2026-12-22"), json!("2026-12-22"), "a date in a cell that shows no dates stays as typed");
        assert_eq!(of("en").value_of("2026-12-22", Kind::Date), json!(46378));
    }

    #[test]
    fn numbers_and_dates_are_read_as_the_apps_language_writes_them() {
        let tr = |typed: &str| of("tr").value_of(typed, Kind::Plain);
        assert_eq!([tr("1.250"), tr("1.250,50"), tr("1,250"), tr("12,5")], [json!(1250), json!(1250.5), json!(1.25), json!(12.5)]);
        assert_eq!([tr("12.5"), tr("-3.5"), tr("1.25")], [json!(12.5), json!(-3.5), json!(1.25)], "a point that can only be a decimal one is");
        let day = |id: &str, typed: &str| of(id).value_of(typed, Kind::Date);
        let fifth_of_march = json!(46086);
        for id in ["tr", "de", "fr", "es", "it", "pt", "pl", "ru", "uk", "ar", "hi", "id", "vi"] {
            assert_eq!(day(id, "05/03/2026"), fifth_of_march, "{id}");
        }
        assert_eq!([day("en", "3/5/2026"), day("zh", "2026/3/5"), day("tr", "5 Mar 2026")], [fifth_of_march.clone(), fifth_of_march.clone(), fifth_of_march]);
        assert_eq!(day("tr", "12/25/2026"), json!("12/25/2026"), "never turned round to find a day");
    }

    #[test]
    fn a_cells_format_says_what_a_number_typed_in_it_is() {
        let percent = |typed: &str| of("tr").value_of(typed, Kind::Percent);
        assert_eq!([percent("20"), percent("20%"), percent("7,5"), percent("7"), percent("=A1")], [json!(0.2), json!(0.2), json!(0.075), json!(0.07), json!("=A1")]);
        let text = |typed: &str| of("tr").value_of(typed, Kind::Text);
        assert_eq!([text("20"), text("1.250"), text("true"), text("=A1"), text("")], [json!("20"), json!("1.250"), json!("true"), json!("'=A1"), json!(null)]);
    }

    #[test]
    fn what_the_box_holds_is_read_back_as_the_same_number() {
        for id in crate::text::languages().iter().map(|l| l.id()) {
            for (code, numbers) in [
                ("General", &[12.5, -0.001, 1250.5, 1.25, 1e20][..]),
                ("0%", &[0.15, 0.07, 0.075, 1.5][..]),
                ("dd.mm.yyyy", &[46378.0, 46086.0][..]),
                ("dd.mm.yyyy hh:mm", &[46378.75, 46378.0][..]),
                ("hh:mm", &[0.5, 0.75][..]),
                ("[h]:mm", &[1.5, 0.25][..]),
            ] {
                let format = NumberFormat::parse(code);
                let kind = Kind::of(&format);
                for n in numbers {
                    let words = of(id).number(*n, kind, &format);
                    let back = of(id).value_of(&words, kind).as_f64();
                    assert!(back.is_some_and(|b| (b - n).abs() <= n.abs() * 1e-12), "{id} {code}: {n} as {words:?} is {back:?}");
                }
            }
        }
        let format = NumberFormat::parse("m/d/yyyy");
        assert_eq!(of("tr").number(46378.0, Kind::Date, &format), "22.12.2026");
        assert_eq!(of("tr").number(0.15, Kind::Percent, &format), "15%");
    }
}
