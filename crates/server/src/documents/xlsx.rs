//! `spreadsheet_create`'s workbook: sheets of rows as the bot writes them, as an Excel file (Office Open XML) or, for
//! one sheet, a CSV file. Numbers stay numbers and formulas stay formulas, which the program opening the file works
//! out; a column can have a number format (money, a percentage, a date), and a date written as text in a date column
//! becomes a date. A formula's value is kept with it when it can be worked out here (`formula`). The first row is a header unless the bot says not: bold, kept in sight while scrolling and with
//! filters on it.

use super::formula;
use crate::ooxml::{DECL, REL, esc, rels, zip};
use anyhow::{Context, bail};
use serde_json::Value;
use std::fmt::Write as _;

pub const MAX_SHEETS: usize = 20;
pub const MAX_ROWS: usize = 50_000;
pub const MAX_COLUMNS: usize = 200;
const MAX_CELLS: usize = 1_000_000;
const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
pub const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// One sheet as the bot wrote it.
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Sheet {
    pub name: Option<String>,
    pub rows: Vec<Vec<Value>>,
    pub header: Option<bool>,
    pub columns: Vec<Column>,
}

#[derive(serde::Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Column {
    pub width: Option<f64>,
    pub format: Option<String>,
}

/// The sheets, checked: names a workbook takes, each once, and sizes it holds.
pub fn read(given: &Value) -> anyhow::Result<Vec<Sheet>> {
    let mut sheets: Vec<Sheet> = serde_json::from_value(given.clone()).map_err(|e| anyhow::anyhow!("sheets is not as described: {e}"))?;
    if sheets.is_empty() {
        bail!("A workbook needs at least one sheet.");
    }
    if sheets.len() > MAX_SHEETS {
        bail!("A workbook holds at most {MAX_SHEETS} sheets.");
    }
    let mut cells = 0;
    let mut names: Vec<String> = vec![];
    for (i, s) in sheets.iter_mut().enumerate() {
        let n = i + 1;
        if s.rows.len() > MAX_ROWS {
            bail!("Sheet {n} has {} rows; a sheet here holds at most {MAX_ROWS}.", s.rows.len());
        }
        if s.rows.iter().any(|r| r.len() > MAX_COLUMNS) {
            bail!("Sheet {n} has a row of more than {MAX_COLUMNS} cells.");
        }
        cells += s.rows.iter().map(Vec::len).sum::<usize>();
        // Excel takes 31 characters and none of []:*?/\ in a sheet's name, and each name once whatever its case.
        let wanted: String = s.name.as_deref().unwrap_or_default().chars().filter(|c| !"[]:*?/\\".contains(*c)).collect();
        let wanted = wanted.trim().trim_matches('\'').trim();
        let base: String = if wanted.is_empty() { format!("Sheet{n}") } else { wanted.chars().take(31).collect() };
        let mut name = base.clone();
        let mut k = 2;
        while names.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
            let tail = format!(" ({k})");
            name = format!("{}{tail}", base.chars().take(31 - tail.chars().count()).collect::<String>());
            k += 1;
        }
        names.push(name.clone());
        s.name = Some(name);
    }
    if cells > MAX_CELLS {
        bail!("The sheets hold {cells} cells; a workbook here holds at most {MAX_CELLS}.");
    }
    Ok(sheets)
}

/// The short names a bot may give a column's format, and the format each stands for.
fn format_code(given: &str) -> String {
    match given.trim() {
        "date" => "dd.mm.yyyy".into(),
        "datetime" => "dd.mm.yyyy hh:mm".into(),
        "time" => "hh:mm".into(),
        "integer" => "#,##0".into(),
        "number" => "#,##0.00".into(),
        "money" => "#,##0.00".into(),
        "percent" => "0%".into(),
        "percent1" => "0.0%".into(),
        "text" => "@".into(),
        other => other.into(),
    }
}

/// Whether a format shows a date or a time: day, month, year or hour letters outside quotes, and no digits' places.
pub fn is_date(code: &str) -> bool {
    let mut quoted = false;
    let mut dated = false;
    for c in code.chars() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '0' | '#' => return false,
            'd' | 'm' | 'y' | 'h' | 'D' | 'M' | 'Y' | 'H' => dated = true,
            _ => {}
        }
    }
    dated
}

/// Days from 1970-01-01 to a day of the Gregorian calendar.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A date written as `2026-12-21` or `21.12.2026`, with `14:30` or `14:30:15` after it if it has a time, as the
/// spreadsheet's day number (days since 1899-12-30, the time a part of a day). A time alone is a part of a day.
pub fn serial(text: &str) -> Option<f64> {
    let text = text.trim();
    let (day, time) = match text.split_once([' ', 'T']) {
        Some((d, t)) => (d, Some(t)),
        None if text.contains(':') => ("", Some(text)),
        None => (text, None),
    };
    let whole = if day.is_empty() {
        0.0
    } else {
        let parts: Vec<i64> = day.split(['-', '.', '/']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let (y, m, d) = match parts.as_slice() {
            [y, m, d] if day.contains('-') && *y > 999 => (*y, *m, *d),
            [d, m, y] if !day.contains('-') && *y > 999 => (*y, *m, *d),
            _ => return None,
        };
        let month_days = [31, if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let last = *month_days.get(usize::try_from(m - 1).ok()?)?;
        if !(1..=last).contains(&d) {
            return None;
        }
        (days(y, m, d) - days(1899, 12, 30)) as f64
    };
    let part = match time {
        None => 0.0,
        Some(t) => {
            let t = t.trim_end_matches('Z');
            let hms: Vec<u32> = t.split(':').map(|p| p.split('.').next().unwrap_or(p).parse().ok()).collect::<Option<_>>()?;
            let (h, m, s) = match hms.as_slice() {
                [h, m] => (*h, *m, 0),
                [h, m, s] => (*h, *m, *s),
                _ => return None,
            };
            if h > 23 || m > 59 || s > 59 {
                return None;
            }
            f64::from(h * 3600 + m * 60 + s) / 86_400.0
        }
    };
    Some(whole + part)
}

/// A column's name: A, B … Z, AA …
pub fn column(mut n: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(char::from(b'A' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    name.iter().rev().collect()
}

/// The styles of the workbook: the plain one, the header's, and one for each column format used.
struct Styles {
    formats: Vec<String>,
}

impl Styles {
    /// The style of a cell with `format`, by its index among the cell styles.
    fn of(&mut self, format: &str) -> usize {
        let at = self.formats.iter().position(|f| f == format).unwrap_or_else(|| {
            self.formats.push(format.to_owned());
            self.formats.len() - 1
        });
        at + 2
    }

    fn xml(&self, accent_tint: &str) -> String {
        let mut s = format!(r#"{DECL}<styleSheet xmlns="{MAIN}">"#);
        if !self.formats.is_empty() {
            let _ = write!(s, r#"<numFmts count="{}">"#, self.formats.len());
            for (i, f) in self.formats.iter().enumerate() {
                let _ = write!(s, r#"<numFmt numFmtId="{}" formatCode="{}"/>"#, 164 + i, esc(f));
            }
            s.push_str("</numFmts>");
        }
        let _ = write!(
            s,
            r#"<fonts count="2"><font><sz val="11"/><name val="Arial"/><family val="2"/></font><font><b/><sz val="11"/><name val="Arial"/><family val="2"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF{accent_tint}"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="{}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/>"#,
            self.formats.len() + 2
        );
        for i in 0..self.formats.len() {
            let _ = write!(s, r#"<xf numFmtId="{}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#, 164 + i);
        }
        s + r#"</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
    }
}

/// How wide a column is drawn for what it holds, in characters.
fn width_for(texts: impl Iterator<Item = usize>) -> f64 {
    let widest = texts.max().unwrap_or(0) as f64;
    (widest + 2.0).clamp(8.0, 60.0)
}

/// What a cell shows, for its column's width.
fn shown_len(v: &Value, date: bool) -> usize {
    match v {
        Value::Null => 0,
        Value::String(s) if date => s.chars().count().min(16),
        Value::String(s) => s.lines().map(|l| l.chars().count()).max().unwrap_or(0),
        Value::Number(n) => n.to_string().len() + 2,
        other => other.to_string().len(),
    }
}

fn sheet_xml(sheet: &Sheet, first: bool, styles: &mut Styles) -> anyhow::Result<String> {
    let header = sheet.header.unwrap_or(true) && !sheet.rows.is_empty();
    let width = sheet.rows.iter().map(Vec::len).max().unwrap_or(0);
    let formats: Vec<Option<String>> = (0..width).map(|c| sheet.columns.get(c).and_then(|col| col.format.as_deref()).map(format_code).filter(|f| !f.is_empty())).collect();
    let mut s = format!(r#"{DECL}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetViews><sheetView workbookViewId="0"{}>"#, if first { r#" tabSelected="1""# } else { "" });
    if header {
        s.push_str(r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#);
    }
    s.push_str(r#"</sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/>"#);
    if width > 0 {
        s.push_str("<cols>");
        for c in 0..width {
            let date = formats.get(c).cloned().flatten().is_some_and(|f| is_date(&f));
            let w = match sheet.columns.get(c).and_then(|col| col.width) {
                Some(w) => w.clamp(2.0, 120.0),
                None => width_for(sheet.rows.iter().map(|r| r.get(c).map_or(0, |v| shown_len(v, date)))),
            };
            let _ = write!(s, r#"<col min="{0}" max="{0}" width="{w:.1}" customWidth="1"/>"#, c + 1);
        }
        s.push_str("</cols>");
    }
    s.push_str("<sheetData>");
    let budget = formula::Budget::new();
    let values = written(sheet, header, &formats);
    for (r, row) in sheet.rows.iter().enumerate() {
        let _ = write!(s, r#"<row r="{}">"#, r + 1);
        let head = header && r == 0;
        for (c, v) in row.iter().enumerate() {
            let at = format!("{}{}", column(c), r + 1);
            let format = formats.get(c).cloned().flatten();
            let style = match (&format, head) {
                (_, true) => 1,
                (Some(f), false) => styles.of(f),
                (None, false) => 0,
            };
            let s_attr = if style > 0 { format!(r#" s="{style}""#) } else { String::new() };
            match v {
                Value::Null => {
                    if style > 0 {
                        let _ = write!(s, r#"<c r="{at}"{s_attr}/>"#);
                    }
                }
                Value::Bool(b) => {
                    let _ = write!(s, r#"<c r="{at}"{s_attr} t="b"><v>{}</v></c>"#, u8::from(*b));
                }
                Value::Number(n) => {
                    let _ = write!(s, r#"<c r="{at}"{s_attr}><v>{n}</v></c>"#);
                }
                Value::String(text) if !head && text.starts_with('=') && text.len() > 1 => {
                    let f = text.get(1..).unwrap_or_default();
                    let kept = formula::value(f, &values, &budget).map(|v| format!("<v>{v}</v>")).unwrap_or_default();
                    let _ = write!(s, r#"<c r="{at}"{s_attr}><f>{}</f>{kept}</c>"#, esc(f));
                }
                Value::String(text) => match format.as_deref().filter(|f| !head && is_date(f)).and(serial(text)) {
                    Some(day) => {
                        let _ = write!(s, r#"<c r="{at}"{s_attr}><v>{day}</v></c>"#);
                    }
                    None => {
                        // A leading ' keeps the text from being taken for a formula, as in Excel, and is not shown.
                        let text = text.strip_prefix('\'').filter(|t| t.starts_with('=')).unwrap_or(text);
                        let _ = write!(s, r#"<c r="{at}"{s_attr} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, esc(text));
                    }
                },
                other => bail!("Cell {at} is {other}; a cell is text, a number, true or false, a formula as \"=…\", or null."),
            }
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData>");
    if header && width > 0 {
        let _ = write!(s, r#"<autoFilter ref="A1:{}{}"/>"#, column(width - 1), sheet.rows.len());
    }
    Ok(s + "</worksheet>")
}

/// The cells as the sheet holds them, for its formulas' values: a date written as text in a date column is the day
/// number the cell holds, so a total or the latest of them comes out as the program opening the file works it out.
fn written<'a>(sheet: &'a Sheet, header: bool, formats: &[Option<String>]) -> std::borrow::Cow<'a, [Vec<Value>]> {
    let dated: Vec<bool> = formats.iter().map(|f| f.as_deref().is_some_and(is_date)).collect();
    if !dated.contains(&true) {
        return std::borrow::Cow::Borrowed(&sheet.rows);
    }
    let rows = sheet.rows.iter().enumerate().map(|(r, row)| {
        row.iter()
            .enumerate()
            .map(|(c, v)| match v {
                Value::String(text) if (!header || r != 0) && !text.starts_with('=') && dated.get(c).copied().unwrap_or(false) => {
                    serial(text).and_then(serde_json::Number::from_f64).map_or_else(|| v.clone(), Value::Number)
                }
                _ => v.clone(),
            })
            .collect()
    });
    std::borrow::Cow::Owned(rows.collect())
}

pub fn write(title: &str, sheets: &[Sheet], accent_tint: &str) -> anyhow::Result<Vec<u8>> {
    let mut styles = Styles { formats: vec![] };
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    let mut sheet_list = String::new();
    let mut filters = String::new();
    let mut book_rels: Vec<(String, String)> = vec![];
    let mut overrides = String::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let n = i + 1;
        let name = sheet.name.as_deref().context("the sheet has no name")?;
        parts.push((format!("xl/worksheets/sheet{n}.xml"), sheet_xml(sheet, i == 0, &mut styles)?.into_bytes()));
        book_rels.push((format!("{REL}/worksheet"), format!("worksheets/sheet{n}.xml")));
        let _ = write!(sheet_list, r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#, esc(name));
        let width = sheet.rows.iter().map(Vec::len).max().unwrap_or(0);
        if sheet.header.unwrap_or(true) && width > 0 {
            let quoted = name.replace('\'', "''");
            let _ = write!(filters, r#"<definedName name="_xlnm._FilterDatabase" localSheetId="{i}" hidden="1">'{}'!$A$1:${}${}</definedName>"#, esc(&quoted), column(width - 1), sheet.rows.len());
        }
        let _ = write!(overrides, r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{CT}.worksheet+xml"/>"#);
    }
    book_rels.push((format!("{REL}/styles"), "styles.xml".into()));
    let defined = if filters.is_empty() { String::new() } else { format!("<definedNames>{filters}</definedNames>") };
    parts.push((
        "xl/workbook.xml".into(),
        format!(r#"{DECL}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets>{sheet_list}</sheets>{defined}<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>"#).into_bytes(),
    ));
    parts.push(("xl/_rels/workbook.xml.rels".into(), rels(&book_rels.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()).into_bytes()));
    parts.push(("xl/styles.xml".into(), styles.xml(accent_tint).into_bytes()));
    parts.push((
        "docProps/core.xml".into(),
        format!(r#"{DECL}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>OpenRustBot</dc:creator></cp:coreProperties>"#, esc(title)).into_bytes(),
    ));
    parts.push((
        "_rels/.rels".into(),
        rels(&[(&format!("{REL}/officeDocument"), "xl/workbook.xml"), ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml")]).into_bytes(),
    ));
    parts.insert(
        0,
        (
            "[Content_Types].xml".into(),
            format!(
                r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{CT}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="{CT}.styles+xml"/>{overrides}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#
            )
            .into_bytes(),
        ),
    );
    zip(&parts)
}

/// One sheet as CSV, with a byte order mark so that Excel reads its letters as UTF-8. Formulas are written as they
/// are, which a spreadsheet program works out on opening. Text that starts with + - or @, which a spreadsheet program
/// also takes for a formula in a CSV file, gets a ' before it when it names something (has a letter), so a value copied
/// from an email or a page cannot call a function; a phone number or an amount stays as it is.
pub fn csv(sheet: &Sheet) -> String {
    let mut out = String::from("\u{feff}");
    for row in &sheet.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| {
                let text = match v {
                    Value::String(s) if s.starts_with(['+', '-', '@', '\t', '\r']) && s.contains(char::is_alphabetic) => format!("'{s}"),
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn columns_are_named_as_a_spreadsheet_names_them() {
        assert_eq!([column(0), column(25), column(26), column(27), column(701), column(702)], ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn dates_written_as_text_become_the_days_a_spreadsheet_counts() {
        assert_eq!(serial("1900-01-01"), Some(2.0));
        assert_eq!(serial("2026-12-21"), Some(46377.0));
        assert_eq!(serial("21.12.2026"), Some(46377.0));
        assert_eq!(serial("2026-12-21 18:00"), Some(46377.75));
        assert_eq!(serial("06:00"), Some(0.25));
        assert_eq!(serial("2026-02-30"), None);
        assert_eq!(serial("Ocak"), None);
        assert!(is_date("dd.mm.yyyy") && is_date("hh:mm") && !is_date("#,##0.00") && !is_date("0%") && !is_date("#,##0 \"gün\""));
    }

    #[test]
    fn cells_keep_their_kind_and_the_header_its_look() {
        let sheets = read(&json!([{ "name": "Satış: Aralık", "rows": [["Gün", "Tutar", "Toplam"], ["2026-12-21", 1200.5, "=SUM(B2:B2)"], [null, true, "<a&b>"]], "columns": [{ "format": "date" }, { "format": "money" }] }])).unwrap();
        let sheet = sheets.first().unwrap();
        assert_eq!(sheet.name.as_deref(), Some("Satış Aralık"));
        let mut styles = Styles { formats: vec![] };
        let xml = sheet_xml(sheet, true, &mut styles).unwrap();
        assert!(xml.contains(r#"<c r="A1" s="1" t="inlineStr"><is><t xml:space="preserve">Gün</t></is></c>"#), "{xml}");
        assert!(xml.contains(r#"<c r="A2" s="2"><v>46377</v></c>"#), "{xml}");
        assert!(xml.contains(r#"<c r="B2" s="3"><v>1200.5</v></c>"#), "{xml}");
        assert!(xml.contains(r#"<c r="C2"><f>SUM(B2:B2)</f><v>1200.5</v></c>"#), "{xml}");
        assert!(xml.contains(r#"<c r="B3" s="3" t="b"><v>1</v></c>"#) && xml.contains("&lt;a&amp;b&gt;"), "{xml}");
        assert!(xml.contains(r#"state="frozen""#) && xml.contains(r#"<autoFilter ref="A1:C3"/>"#));
        let quoted = Sheet { rows: vec![vec![json!("'=HYPERLINK(\"https://x.test\")")]], header: Some(false), ..Sheet::default() };
        let xml = sheet_xml(&quoted, true, &mut Styles { formats: vec![] }).unwrap();
        assert!(xml.contains(r#"t="inlineStr"><is><t xml:space="preserve">=HYPERLINK(&quot;https://x.test&quot;)</t>"#) && !xml.contains("<f>"), "{xml}");
        assert_eq!(styles.formats, ["dd.mm.yyyy", "#,##0.00"]);
        let bytes = write("t", &sheets, "E0ECE1").unwrap();
        assert_eq!(bytes.get(..4), Some(&b"PK\x03\x04"[..]));
    }

    #[test]
    fn a_formula_on_dates_written_as_text_keeps_the_value_the_sheet_works_out() {
        let sheets = read(&json!([{ "rows": [["Tarih"], ["2026-12-01"], ["2026-12-21"], ["=MAX(A2:A3)"], ["=COUNT(A2:A3)"]], "columns": [{ "format": "date" }] }])).unwrap();
        let xml = sheet_xml(sheets.first().unwrap(), true, &mut Styles { formats: vec![] }).unwrap();
        assert!(xml.contains("<f>MAX(A2:A3)</f><v>46377</v>") && xml.contains("<f>COUNT(A2:A3)</f><v>2</v>"), "{xml}");
    }

    #[test]
    fn sheet_names_are_ones_a_workbook_takes_each_once() {
        let sheets = read(&json!([{ "name": "Özet" }, { "name": "özet" }, { "name": "[]" }, { "name": "x".repeat(40) }])).unwrap();
        let names: Vec<&str> = sheets.iter().filter_map(|s| s.name.as_deref()).collect();
        assert_eq!(names.first().copied(), Some("Özet"));
        assert_eq!(names.get(1).copied(), Some("özet (2)"));
        assert_eq!(names.get(2).copied(), Some("Sheet3"));
        assert_eq!(names.get(3).map(|n| n.chars().count()), Some(31));
    }

    #[test]
    fn a_csv_quotes_what_would_break_its_rows() {
        let sheet = Sheet { rows: vec![vec![json!("a,b"), json!(3), json!("say \"hi\"")], vec![Value::Null, json!("satır\niki")]], ..Sheet::default() };
        assert_eq!(csv(&sheet), "\u{feff}\"a,b\",3,\"say \"\"hi\"\"\"\r\n,\"satır\niki\"\r\n");
        let sheet = Sheet { rows: vec![vec![json!("+HYPERLINK(1)"), json!("@SUM(1)"), json!("-5"), json!("=SUM(A1)"), json!("+90 532 123 45 67"), json!("-5%"), json!("-")]], ..Sheet::default() };
        assert_eq!(csv(&sheet), "\u{feff}'+HYPERLINK(1),'@SUM(1),-5,=SUM(A1),+90 532 123 45 67,-5%,-\r\n", "only the bot's own formulas run");
    }
}
