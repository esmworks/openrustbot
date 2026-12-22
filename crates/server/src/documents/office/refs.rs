//! The cells a formula names, rewritten when rows come or go above them, or when a formula is taken to another cell.
//! Everything else in a formula (text, functions, names, tables, other workbooks) is left as it is.

/// The last row and column a sheet has.
pub const LAST_ROW: u32 = 1_048_576;
const LAST_COLUMN: u32 = 16_384;

/// A cell, a whole column or a whole row, each part with whether a `$` holds it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ref {
    pub col: Option<(bool, u32)>,
    pub row: Option<(bool, u32)>,
}

impl Ref {
    pub fn read(word: &str) -> Option<Ref> {
        let held = |s: &str| (s.starts_with('$'), s.strip_prefix('$').unwrap_or(s).len());
        let (col_held, _) = held(word);
        let rest = word.strip_prefix('$').unwrap_or(word);
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (name, tail) = rest.split_at(letters);
        if name.is_empty() {
            let row = rest.parse().ok().filter(|r| (1..=LAST_ROW).contains(r) && rest.bytes().all(|b| b.is_ascii_digit()))?;
            return Some(Ref { col: None, row: Some((col_held, row)) });
        }
        let col = column(name)?;
        if tail.is_empty() {
            return Some(Ref { col: Some((col_held, col)), row: None });
        }
        let (row_held, _) = held(tail);
        let digits = tail.strip_prefix('$').unwrap_or(tail);
        let row = digits.parse().ok().filter(|r| (1..=LAST_ROW).contains(r) && digits.bytes().all(|b| b.is_ascii_digit()))?;
        Some(Ref { col: Some((col_held, col)), row: Some((row_held, row)) })
    }

    fn cell(self) -> bool {
        self.col.is_some() && self.row.is_some()
    }

    fn moved(self, columns: i64, rows: i64) -> Option<Ref> {
        let go = |part: Option<(bool, u32)>, by: i64, last: u32| match part {
            Some((false, n)) => u32::try_from(i64::from(n) + by).ok().filter(|n| (1..=last).contains(n)).map(|n| Some((false, n))),
            other => Some(other),
        };
        Some(Ref { col: go(self.col, columns, LAST_COLUMN)?, row: go(self.row, rows, LAST_ROW)? })
    }
}

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sign = |held| if held { "$" } else { "" };
        if let Some((held, col)) = self.col {
            write!(f, "{}{}", sign(held), name(col))?;
        }
        if let Some((held, row)) = self.row {
            write!(f, "{}{row}", sign(held))?;
        }
        Ok(())
    }
}

/// A column's number from its letters, from 1.
pub fn column(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let n = letters.bytes().try_fold(0u32, |n, b| b.is_ascii_alphabetic().then(|| n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1))?;
    (n <= LAST_COLUMN).then_some(n)
}

/// A column's letters from its number, from 1.
pub fn name(column: u32) -> String {
    crate::documents::xlsx::column(usize::try_from(column.saturating_sub(1)).unwrap_or(0))
}

/// Rows that come or go on one sheet.
#[derive(Debug, Clone, Copy)]
pub enum Rows {
    Added { after: u32, count: u32 },
    Gone { from: u32, to: u32 },
}

impl Rows {
    /// Where the rows `start` to `end` are afterwards; none when they are gone. With `grow`, a range of several rows
    /// that ends at the row the new ones follow takes them in: a total over a list is over what is added to the list.
    pub fn moved(self, start: u32, end: u32, grow: bool) -> Option<(u32, u32)> {
        match self {
            Rows::Added { after, count } => {
                let go = |n: u32, on: bool| if on { n.saturating_add(count).min(LAST_ROW) } else { n };
                Some((go(start, start > after), go(end, end > after || (grow && end == after && start < end))))
            }
            Rows::Gone { from, to } => {
                if start >= from && end <= to {
                    return None;
                }
                let by = to - from + 1;
                let start = if start > to { start - by } else { start.min(from) };
                let end = if end > to { end - by } else if end >= from { from - 1 } else { end };
                Some((start, end))
            }
        }
    }

    pub fn row(self, row: u32) -> Option<u32> {
        self.moved(row, row, false).map(|(r, _)| r)
    }

    fn refs(self, a: Ref, b: Option<Ref>, grow: bool) -> Option<(Ref, Option<Ref>)> {
        let (Some((held, from)), other) = (a.row, b.and_then(|b| b.row)) else { return Some((a, b)) };
        let to = other.map_or(from, |(_, r)| r);
        let (low, high) = self.moved(from.min(to), from.max(to), grow)?;
        let (from, to) = if from <= to { (low, high) } else { (high, low) };
        let a = Ref { row: Some((held, from)), ..a };
        Some((a, b.map(|b| Ref { row: other.map(|(held, _)| (held, to)), ..b })))
    }

    /// A list of cells and ranges, as a sheet's parts name what they cover; none when nothing of it is left.
    pub fn list(self, list: &str, grow: bool) -> Option<String> {
        let left: Vec<String> = list
            .split_whitespace()
            .filter_map(|one| {
                let (a, b) = one.split_once(':').map_or((one, None), |(a, b)| (a, Some(b)));
                let (Some(first), second) = (Ref::read(a), b.map(Ref::read)) else { return Some(one.to_owned()) };
                if second == Some(None) {
                    return Some(one.to_owned());
                }
                let (a, b) = self.refs(first, second.flatten(), grow)?;
                Some(b.map_or_else(|| a.to_string(), |b| format!("{a}:{b}")))
            })
            .collect();
        (!left.is_empty()).then(|| left.join(" "))
    }

    /// `formula`, standing on the sheet `on`, after the rows came or went on `sheet`.
    pub fn formula(self, formula: &str, on: &str, sheet: &str) -> String {
        rewrite(formula, &mut |at, a, b| {
            let (at, away) = at.unwrap_or((on, false));
            if away || !same(at, sheet) {
                return None;
            }
            Some(match self.refs(a, b, true) {
                Some((a, None)) => a.to_string(),
                Some((a, Some(b))) => format!("{a}:{b}"),
                None => "#REF!".to_owned(),
            })
        })
    }
}

/// Whether two sheets' names are one: a workbook has each once, whatever its case.
pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `formula` as it reads `columns` to the right and `rows` down of where it stands, what no `$` holds moving along.
pub fn taken_to(formula: &str, columns: i64, rows: i64) -> String {
    rewrite(formula, &mut |_, a, b| {
        let moved = a.moved(columns, rows).and_then(|a| match b {
            Some(b) => Some(format!("{a}:{}", b.moved(columns, rows)?)),
            None => Some(a.to_string()),
        });
        Some(moved.unwrap_or_else(|| "#REF!".to_owned()))
    })
}

/// What a reference becomes, from its sheet when it names one, its cell and, of a range, its last cell; `None` leaves
/// it as written. The sheet comes with whether it is away: another workbook's, or several at once.
type Change<'a> = dyn FnMut(Option<(&str, bool)>, Ref, Option<Ref>) -> Option<String> + 'a;

/// Goes over what a formula names: `f` is given the sheet written before a cell or range, if any, and gives what
/// stands in its place, or none to leave it.
fn rewrite(formula: &str, f: &mut Change<'_>) -> String {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '\\' | '?');
    let mut out = String::with_capacity(formula.len());
    let mut rest = formula;
    // The sheet named just before, and whether it is away.
    let mut sheet: Option<(String, bool)> = None;
    let mut foreign = false;
    while let Some(c) = rest.chars().next() {
        let taken = match c {
            '"' => quoted(rest, '"'),
            '\'' => {
                let len = quoted(rest, '\'');
                if rest.get(len..).is_some_and(|r| r.starts_with('!')) {
                    let name = rest.get(1..len - 1).unwrap_or_default().replace("''", "'");
                    // `'Jan:Mar'!A1` is on several sheets, `'[1]Jan'!A1` in another workbook.
                    let away = name.contains([':', '[', ']']);
                    sheet = Some((name, away));
                    out.push_str(rest.get(..=len).unwrap_or_default());
                    rest = rest.get(len + 1..).unwrap_or_default();
                    continue;
                }
                len
            }
            '[' => {
                let len = bracketed(rest);
                out.push_str(rest.get(..len).unwrap_or_default());
                rest = rest.get(len..).unwrap_or_default();
                foreign = true;
                continue;
            }
            // An error value, `#REF!` or `#N/A`.
            '#' => 1 + rest.chars().skip(1).take_while(|c| c.is_ascii_uppercase() || matches!(c, '/' | '0' | '!' | '?')).count(),
            c if word(c) => {
                let len: usize = rest.chars().take_while(|c| word(*c)).map(char::len_utf8).sum();
                let (first, after) = rest.split_at(len);
                if after.starts_with('!') {
                    sheet = Some((first.to_owned(), foreign));
                    foreign = false;
                    out.push_str(first);
                    out.push('!');
                    rest = after.get(1..).unwrap_or_default();
                    continue;
                }
                // `Jan:Mar!B2` is on several sheets; after a sheet, `Jan!B2:Jan!B9`, the second is that of the range's end.
                if sheet.is_none()
                    && let Some(tail) = after.strip_prefix(':')
                    && let last = tail.chars().take_while(|c| word(*c)).map(char::len_utf8).sum::<usize>()
                    && last > 0
                    && tail.get(last..).is_some_and(|r| r.starts_with('!'))
                {
                    let whole = len + 1 + last;
                    sheet = Some((rest.get(..whole).unwrap_or_default().to_owned(), true));
                    foreign = false;
                    out.push_str(rest.get(..=whole).unwrap_or_default());
                    rest = rest.get(whole + 1..).unwrap_or_default();
                    continue;
                }
                let (len, a, b) = named(first, after, &word);
                if let Some(a) = a
                    && let Some(new) = f(sheet.as_ref().map(|(s, away)| (s.as_str(), *away)), a, b)
                {
                    out.push_str(&new);
                    rest = rest.get(len..).unwrap_or_default();
                    sheet = None;
                    foreign = false;
                    continue;
                }
                len
            }
            c => c.len_utf8(),
        };
        out.push_str(rest.get(..taken).unwrap_or(rest));
        rest = rest.get(taken..).unwrap_or_default();
        sheet = None;
        foreign = false;
    }
    out
}

/// What the word `first`, with `after` following it, names: how long it is written, and the cell or range it is.
fn named(first: &str, after: &str, word: &dyn Fn(char) -> bool) -> (usize, Option<Ref>, Option<Ref>) {
    let alone = Ref::read(first).filter(|_| !after.starts_with('('));
    if let Some(tail) = after.strip_prefix(':') {
        let len: usize = tail.chars().take_while(|c| word(*c)).map(char::len_utf8).sum();
        let (second, next) = tail.split_at(len);
        let whole = first.len() + 1 + len;
        // `Jan!B2:Jan!B9`: the name after the colon is the sheet of the range's end, read next.
        if let (Some(a), Some(b)) = (alone, Ref::read(second).filter(|_| !next.starts_with(['(', '!'])))
            && a.col.is_some() == b.col.is_some() && a.row.is_some() == b.row.is_some() {
                return (whole, Some(a), Some(b));
            }
    }
    // A column or a row is one only in a range: alone, `A` is a name and `3` a number.
    (first.len(), alone.filter(|a| a.cell()), None)
}

/// `formula` after columns of the table `table` took other names: `renamed` holds each old name with the new one.
pub fn columns_renamed(formula: &str, table: &str, renamed: &[(String, String)]) -> String {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?');
    let mut out = String::with_capacity(formula.len());
    let mut rest = formula;
    while let Some(c) = rest.chars().next() {
        let taken = match c {
            '"' | '\'' => quoted(rest, c),
            '[' => bracketed(rest),
            c if word(c) => {
                let len: usize = rest.chars().take_while(|c| word(*c)).map(char::len_utf8).sum();
                let (name, after) = rest.split_at(len);
                // One after a `!` is another workbook's table.
                if after.starts_with('[') && same(name, table) && !out.ends_with('!') {
                    let end = bracketed(after);
                    out.push_str(name);
                    out.push_str(&columns_in(after.get(..end).unwrap_or(after), renamed));
                    rest = after.get(end..).unwrap_or_default();
                    continue;
                }
                len
            }
            c => c.len_utf8(),
        };
        out.push_str(rest.get(..taken).unwrap_or(rest));
        rest = rest.get(taken..).unwrap_or_default();
    }
    out
}

/// What stands in brackets after a table's name, `[Tutar]` or `[[#This Row],[Tutar]]`, with the columns' new names.
fn columns_in(part: &str, renamed: &[(String, String)]) -> String {
    let Some(inner) = part.strip_prefix('[').and_then(|p| p.strip_suffix(']')) else { return part.to_owned() };
    // `@` before a column stands for this row.
    let (at, name) = inner.strip_prefix('@').map_or(("", inner), |name| ("@", name));
    if !name.trim_start().starts_with('[') {
        let new = renamed.iter().find(|(old, _)| same(old, &unheld(name))).map_or_else(|| name.to_owned(), |(_, new)| held(new));
        return format!("[{at}{new}]");
    }
    let mut out = format!("[{at}");
    let mut rest = name;
    while let Some(c) = rest.chars().next() {
        let len = if c == '[' { bracketed(rest) } else { c.len_utf8() };
        let one = rest.get(..len).unwrap_or(rest);
        if c == '[' { out.push_str(&columns_in(one, renamed)) } else { out.push_str(one) }
        rest = rest.get(len..).unwrap_or_default();
    }
    out.push(']');
    out
}

/// A column's name as a formula writes it: a mark that means something there has a `'` before it.
fn held(name: &str) -> String {
    name.chars().flat_map(|c| matches!(c, '[' | ']' | '#' | '\'' | '@').then_some('\'').into_iter().chain([c])).collect()
}

fn unheld(name: &str) -> String {
    let mut chars = name.chars();
    std::iter::from_fn(|| chars.next().map(|c| if c == '\'' { chars.next().unwrap_or(c) } else { c })).collect()
}

/// How long the part in brackets at the start of `s` is, with those inside it; a `'` holds the mark after it.
fn bracketed(s: &str) -> usize {
    let mut depth = 0;
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\'' => drop(chars.next()),
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i + c.len_utf8();
        }
    }
    s.len()
}

/// How long the text in quotes at the start of `s` is; a quote written twice is one inside it.
fn quoted(s: &str, quote: char) -> usize {
    let mut chars = s.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c == quote {
            if chars.peek().is_some_and(|(_, n)| *n == quote) {
                chars.next();
            } else {
                return i + 1;
            }
        }
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_taken_elsewhere_moves_what_is_not_held() {
        for (from, to) in [
            ("B2*$C$1+C$2", "C5*$C$1+D$2"),
            ("SUM(A1:B2)&\"A1\"", "SUM(B4:C5)&\"A1\""),
            ("LOG10(A1)+Sheet1!A1+'It''s A1'!$B2", "LOG10(B4)+Sheet1!B4+'It''s A1'!$B5"),
            ("SUM(A:A)+SUM($2:3)", "SUM(B:B)+SUM($2:6)"),
            ("[1]Fiyat!B9*C9+Ocak:Mart!B2+'[1]Ocak'!$B$2", "[1]Fiyat!C12*D12+Ocak:Mart!C5+'[1]Ocak'!$B$2"),
            ("Tablo1[[#This Row],[A1]]+1.5E3+TRUE+rate_1", "Tablo1[[#This Row],[A1]]+1.5E3+TRUE+rate_1"),
        ] {
            assert_eq!(taken_to(from, 1, 3), to);
        }
        assert_eq!(taken_to("A1+B2", 0, -1), "#REF!+B1");
    }

    #[test]
    fn rows_added_move_what_is_below_and_grow_the_list_they_are_added_to() {
        let rows = Rows::Added { after: 9, count: 2 };
        let of = |f: &str| rows.formula(f, "Ocak", "Ocak");
        assert_eq!(of("SUM(B2:B9)+B10-B9+$B$12"), "SUM(B2:B11)+B12-B9+$B$14");
        assert_eq!(of("SUM(B9:B2)+SUM(B9:B9)+SUM(5:20)"), "SUM(B11:B2)+SUM(B9:B9)+SUM(5:22)");
        assert_eq!(of("Şubat!B10+ocak!B10+'Ocak'!B10"), "Şubat!B10+ocak!B12+'Ocak'!B12");
        assert_eq!(of("[1]Ocak!B10+'[1]Ocak'!B10+Ocak:Mart!B10+#REF!"), "[1]Ocak!B10+'[1]Ocak'!B10+Ocak:Mart!B10+#REF!");
        assert_eq!(rows.formula("Ocak!B10+B10", "Şubat", "Ocak"), "Ocak!B12+B10");
        assert_eq!(rows.formula("SUM(Ocak:Mart!B10)+SUM(Mart!B10:Mart!B12)", "Özet", "Mart"), "SUM(Ocak:Mart!B10)+SUM(Mart!B12:Mart!B14)");
        assert_eq!(rows.list("A2:C9 D10", true).as_deref(), Some("A2:C11 D12"));
    }

    #[test]
    fn a_columns_new_name_is_taken_up_where_its_table_names_it() {
        let renamed = [("Tutar".to_owned(), "Adet".to_owned()), ("Adet".to_owned(), "Not [#]".to_owned())];
        for (from, to) in [
            ("SUM(Satış[Tutar])", "SUM(Satış[Adet])"),
            ("satış[[#This Row],[adet]]*Satış[@Tutar]", "satış[[#This Row],[Not '['#']]]*Satış[@Adet]"),
            ("SUM(Satış[[#All],[Tutar]:[Kalem]])&\"Satış[Tutar]\"", "SUM(Satış[[#All],[Adet]:[Kalem]])&\"Satış[Tutar]\""),
            ("Diğer[Tutar]+[1]!Satış[Tutar]+Satış", "Diğer[Tutar]+[1]!Satış[Tutar]+Satış"),
        ] {
            assert_eq!(columns_renamed(from, "Satış", &renamed), to);
        }
    }

    #[test]
    fn rows_gone_shrink_ranges_and_break_what_named_them_alone() {
        let rows = Rows::Gone { from: 4, to: 5 };
        assert_eq!(rows.formula("SUM(B2:B9)+B5+B8+SUM(B4:B5)", "s", "s"), "SUM(B2:B7)+#REF!+B6+SUM(#REF!)");
        assert_eq!((rows.list("A4:B5", false), rows.list("A3:B4 C1", false).as_deref()), (None, Some("A3:B3 C1")));
        assert_eq!((rows.row(3), rows.row(4), rows.row(6)), (Some(3), None, Some(4)));
    }
}
