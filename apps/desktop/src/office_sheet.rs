//! A workbook's sheets as a workbook's program shows them: a grid with its column letters and row numbers, a cell
//! picked with its name and what was typed in it above, where it can be changed (`edit`), and a tab for each sheet
//! below.
//!
//! A sheet takes the app's look: its cells keep their own fills, turned to their dark shade on a dark look, and any text
//! that would not read on its cell takes the look's own. Each row is built once for each sheet shown; a press on a cell
//! builds again only the rows it leaves and comes to, and moves the frame laid over it.

use std::sync::Arc;

use rune::{El, TextEdit, TextStyle, col, row, text, text_input};
use session_view::palette::Pal;

use crate::Host;
use crate::office_view::{Drawn, cut_note};
use crate::text::t;

pub(crate) mod edit;
mod written;

/// The most columns and cells of a sheet drawn; a sheet keeps at least `ROWS_LEAST` rows within the cells.
const COLS_MAX: u32 = 60;
const CELLS_MAX: u32 = 20_000;
const ROWS_LEAST: u32 = 50;
/// The heading row's height and the row numbers' width.
const HEAD_H: f32 = 22.0;
const NUMBERS_W: f32 = 44.0;
/// The fewest rows a sheet's place shows, empty ones after its own, as a workbook's program fills its window.
const ROWS_SHOWN: u32 = 80;
/// The strip at a heading's edge that is dragged to size its column or row, and the least and most a column and a row
/// may be sized to.
const GRIP: f32 = 6.0;
const COL_LEAST: f32 = 16.0;
const COL_MOST: f32 = 800.0;
const ROW_LEAST: f32 = 12.0;
const ROW_MOST: f32 = 400.0;
/// The room left and right of a cell's text, and the space a line of it takes for each pixel of its size.
const CELL_PAD: f32 = 4.0;
const LINE: f32 = 1.3;
/// The share of its size a character's width comes to, on average, to tell how many lines wrapped text takes.
const CHAR_W: f32 = 0.56;

/// A workbook shown: its sheets, the one shown, whether the list of them all is open, the cell picked, by its place
/// among the rows and columns shown, and how many times a column was dragged wider or narrower.
#[derive(Clone, Default)]
pub struct Book {
    sheets: Arc<Vec<Sheet>>,
    at: usize,
    listed: bool,
    picked: Option<(usize, usize)>,
    widened: u32,
    /// Whether its cells can be changed here, how its numbers and days are written, what is in the box the picked cell is typed in,
    /// and the changes on their way.
    can: bool,
    written: written::Written,
    typed: TextEdit,
    edits: edit::Shared,
}

impl Book {
    pub fn count(&self) -> usize {
        self.sheets.len()
    }
}

/// A sheet's cells as they show, its hidden rows and columns left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    name: String,
    /// Each column's letters and width.
    cols: Vec<(String, f32)>,
    rows: Vec<Row>,
    cut: bool,
    /// Where the empty cells that fill the rest of the place start, and how large they are.
    next_col: u32,
    next_row: u32,
    col_w: f32,
    row_h: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    number: u32,
    h: f32,
    /// Whether the file left the row's height to its text, so it grows and shrinks with its columns.
    fits: bool,
    cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Cell {
    /// The value as its format shows it, and what was typed: a formula, or the value as it would be typed.
    words: String,
    typed: String,
    bold: bool,
    italic: bool,
    size: f32,
    color: Option<[u8; 3]>,
    fill: Option<[u8; 3]>,
    align: Align,
    high: High,
    wrap: bool,
    /// What its format makes of a number typed in it.
    kind: written::Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Where a cell's text sits from top to bottom; a sheet's default is the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum High {
    Top,
    Middle,
    #[default]
    Bottom,
}

impl Cell {
    /// The text's size on screen.
    fn px(&self) -> f32 {
        13.0 * (self.size / 11.0).clamp(0.6, 2.4)
    }

    /// The height its text takes in a column `w` wide: one line, or as many as its words wrap to.
    fn needs(&self, w: f32) -> f32 {
        let px = self.px();
        let lines = if self.wrap { wrapped_lines(&self.words, (w - 2.0 * CELL_PAD).max(px), px * CHAR_W) } else { 1 };
        lines as f32 * px * LINE + 4.0
    }
}

/// How many lines words take in a line `room` wide, a character being `char_w` wide: whole words to a line, a word
/// longer than the line broken where it fills it, and each line the text begins itself.
fn wrapped_lines(words: &str, room: f32, char_w: f32) -> usize {
    let per = ((room / char_w).floor() as usize).max(1);
    words
        .split('\n')
        .map(|line| {
            let mut lines = 1;
            let mut taken = 0;
            for word in line.split_whitespace() {
                let n = word.chars().count();
                let need = if taken == 0 { n } else { taken + 1 + n };
                if need <= per {
                    taken = need;
                } else if taken == 0 {
                    lines += (n - 1) / per;
                    taken = (n - 1) % per + 1;
                } else {
                    lines += 1 + (n.max(1) - 1) / per;
                    taken = (n.max(1) - 1) % per + 1;
                }
            }
            lines
        })
        .sum::<usize>()
        .max(1)
}

/// Column letters as a sheet names them: A to Z, then AA.
fn letters(mut col: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push(char::from(b'A' + (col % 26) as u8));
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.iter().rev().collect()
}

/// A workbook's sheets that show, read from the file's bytes; `ext` says which kind of workbook.
pub fn read(bytes: &[u8], ext: &str) -> anyhow::Result<Book> {
    read_with(bytes, ext, false)
}

/// [`read`], with every formula worked out `again` rather than shown as the file's program left it: after a change
/// made here the file holds only what the server could work out.
fn read_with(bytes: &[u8], ext: &str, again: bool) -> anyhow::Result<Book> {
    let read = match ext {
        "xls" => gridcraft_xlsx::read_xls(bytes),
        "ods" => gridcraft_xlsx::read_ods(bytes),
        _ => gridcraft_xlsx::read_xlsx(bytes),
    };
    let (mut book, _) = read.map_err(|e| anyhow::anyhow!("{e}"))?;
    if again {
        gridcraft_calc::Calc::new().recalc_all_with_saved_unavailable(&mut book);
    }
    let written = written::Written::new(book.date_system, crate::text::current().id());
    let sheets = sheets(&book, written);
    let picked = sheets.first().filter(|s| !s.rows.is_empty() && !s.cols.is_empty()).map(|_| (0, 0));
    let mut shown = Book { sheets: Arc::new(sheets), can: edit::can(ext), written, ..Default::default() };
    shown.pick(picked);
    Ok(shown)
}

fn sheets(book: &gridcraft_model::Workbook, written: written::Written) -> Vec<Sheet> {
    use gridcraft_model::{HAlign, PatternType, VAlign, Visibility};
    let shown = |line: Option<&gridcraft_model::LineInfo>| !line.is_some_and(|l| l.hidden);
    book.sheets
        .iter()
        .filter(|sheet| sheet.visibility == Visibility::Visible)
        .map(|sheet| {
            let Some(used) = sheet.used_range() else {
                return Sheet { name: sheet.name.clone(), col_w: sheet.default_col_width, row_h: sheet.default_row_height, ..Default::default() };
            };
            let last_col = used.end.col.min(COLS_MAX - 1);
            let cols: Vec<(u32, f32)> = (0..=last_col)
                .filter(|c| shown(sheet.cols.get(c)))
                .map(|c| (c, sheet.cols.get(&c).and_then(|l| l.size).unwrap_or(sheet.default_col_width)))
                .collect();
            let rows_max = (CELLS_MAX / (last_col + 1)).max(ROWS_LEAST);
            let last_row = used.end.row.min(rows_max - 1);
            let rows = (0..=last_row)
                .filter(|r| shown(sheet.rows.get(r)))
                .map(|r| {
                    let cells: Vec<Cell> = cols
                        .iter()
                        .map(|&(c, _)| {
                            let at = gridcraft_core::CellRef::new(r, c);
                            let style = book.styles.get(sheet.style_id(at));
                            let code = style.num_fmt.as_str();
                            // A code past the format's limit shows as General, as the sheet itself shows it.
                            let format = if code.len() > 4 * gridcraft_numfmt::MAX_FORMAT_CODE_CHARS {
                                gridcraft_numfmt::NumberFormat::parse("General")
                            } else {
                                gridcraft_numfmt::NumberFormat::parse_cached(code)
                            };
                            let shown = gridcraft_numfmt::format_value_in(&sheet.value(at), &format, book.date_system, book.region);
                            let fill = match style.fill.pattern {
                                PatternType::None => None,
                                _ => style.fill.fg.resolve(&book.theme),
                            };
                            let kind = written::Kind::of(&format);
                            let typed = match sheet.cell(at) {
                                Some(gridcraft_model::Cell { value: gridcraft_core::Value::Number(n), formula: None, py: None, .. }) => {
                                    written.number(*n, kind, &format)
                                }
                                _ => sheet.input_text(at),
                            };
                            Cell {
                                align: match style.align.h {
                                    HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => Align::Center,
                                    HAlign::Right => Align::Right,
                                    HAlign::General if shown.numeric => Align::Right,
                                    _ => Align::Left,
                                },
                                high: match style.align.v {
                                    VAlign::Top => High::Top,
                                    VAlign::Center | VAlign::Justify | VAlign::Distributed => High::Middle,
                                    VAlign::Bottom => High::Bottom,
                                },
                                wrap: style.align.wrap,
                                kind,
                                words: shown.text,
                                typed,
                                bold: style.font.bold,
                                italic: style.font.italic,
                                size: style.font.size,
                                color: shown.color.and_then(|c| c.rgb()).or_else(|| style.font.color.resolve(&book.theme)),
                                fill,
                            }
                        })
                        .collect();
                    // A row the file sized keeps its size; another grows to its wrapped text, as the sheet's program
                    // fits it.
                    let (h, fits) = match sheet.rows.get(&r).and_then(|l| l.size) {
                        Some(h) => (h, false),
                        None => (fitted_h(&cells, cols.iter().map(|c| c.1), sheet.default_row_height), true),
                    };
                    Row { number: r + 1, h, fits, cells }
                })
                .collect();
            Sheet {
                name: sheet.name.clone(),
                cols: cols.iter().map(|&(c, w)| (letters(c), w)).collect(),
                rows,
                cut: used.end.col > last_col || used.end.row > last_row,
                next_col: last_col + 1,
                next_row: last_row + 1,
                col_w: sheet.default_col_width,
                row_h: sheet.default_row_height,
            }
        })
        .collect()
}

fn rgb([r, g, b]: [u8; 3]) -> rune::Color {
    rune::Color::srgb_u8(r, g, b)
}

/// A fill's shade on a dark look, as a dark theme turns a page's colours: its lightness turned over and kept low, its
/// colour kept as far as it was strong, so a pale heading turns a grey a little above the cells and a strong fill a
/// deep shade of itself.
fn dark_shade([r, g, b]: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    let sat = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let hue = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let (l, sat) = (0.13 + (1.0 - l) * 0.3, sat * (0.6 * (1.0 - l) / 0.25).min(0.6));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * sat;
    let x = c * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hue as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let byte = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b)]
}

/// Light as the eye takes it, from linear channels.
fn light(c: rune::Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// Whether text of one colour reads on the other: a contrast of 3 to 1, as large text needs.
fn reads_on(ink: rune::Color, ground: rune::Color) -> bool {
    let (a, b) = (light(ink) + 0.05, light(ground) + 0.05);
    a.max(b) / a.min(b) >= 3.0
}

/// The colours a sheet is drawn in, from the app's look.
struct Look {
    ground: rune::Color,
    line: rune::Color,
    head: rune::Color,
    head_ink: rune::Color,
    /// A heading of the picked cell's column or row, and its letters.
    lit: rune::Color,
    lit_ink: rune::Color,
    ink: rune::Color,
    dark: bool,
}

impl Look {
    fn of(p: &Pal) -> Look {
        if p.dark {
            // A workbook's program on a dark look: cells a shade above the window, the letters and numbers around them
            // darker, and the lines between barely there.
            Look {
                ground: rgb([26, 26, 26]),
                line: rgb([40, 40, 40]),
                head: rgb([12, 12, 12]),
                head_ink: p.muted,
                lit: rgb([12, 12, 12]).mix(p.accent, 0.05),
                lit_ink: p.text,
                ink: p.text,
                dark: true,
            }
        } else {
            Look {
                ground: rune::Color::WHITE,
                line: rgb([222, 224, 228]),
                head: rgb([244, 245, 247]),
                head_ink: rgb([96, 100, 108]),
                lit: rgb([244, 245, 247]).mix(p.accent, 0.18),
                lit_ink: rgb([33, 33, 33]),
                ink: rgb([33, 33, 33]),
                dark: false,
            }
        }
    }

    /// A cell's ground and its text's colour: its own fill, in its dark shade on a dark look, and its own
    /// text colour where that reads, else whichever of dark or light ink does.
    fn cell(&self, cell: &Cell) -> (rune::Color, rune::Color) {
        let ground = match cell.fill {
            Some(fill) if self.dark => rgb(dark_shade(fill)),
            Some(fill) => rgb(fill),
            None => self.ground,
        };
        let ink = match cell.color.map(rgb) {
            Some(own) if reads_on(own, ground) => own,
            _ if reads_on(self.ink, ground) => self.ink,
            _ if light(ground) > 0.18 => rgb([33, 33, 33]),
            _ => rune::Color::WHITE,
        };
        (ground, ink)
    }
}

/// The height a row's cells take in columns of the widths given, at least the sheet's own.
fn fitted_h(cells: &[Cell], widths: impl Iterator<Item = f32>, least: f32) -> f32 {
    cells.iter().zip(widths).map(|(cell, w)| cell.needs(w)).fold(least, f32::max)
}

/// The width a column takes for its longest text, as a double click on its edge fits it.
fn fitted_w(sheet: &Sheet, col: usize) -> f32 {
    let longest = sheet
        .rows
        .iter()
        .filter_map(|r| r.cells.get(col))
        .map(|cell| cell.words.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * cell.px() * CHAR_W * 1.08)
        .fold(0.0, f32::max);
    (longest + 2.0 * CELL_PAD + 4.0).clamp(sheet.col_w.max(COL_LEAST), COL_MOST)
}

/// The sheet shown, to be changed: copied first if anything else holds it.
fn sheet_mut(book: &mut Book) -> Option<&mut Sheet> {
    let at = book.at;
    Arc::make_mut(&mut book.sheets).get_mut(at)
}

/// Sizes column `col` of the sheet shown, `w` wide, or to its longest text; rows that fit their text follow it.
fn size_col(s: &mut Host, col: usize, w: Option<f32>) {
    let Some(book) = book_mut(s) else { return };
    let Some(sheet) = sheet_mut(book) else { return };
    let w = w.unwrap_or_else(|| fitted_w(sheet, col)).clamp(COL_LEAST, COL_MOST).round();
    let Some(place) = sheet.cols.get_mut(col) else { return };
    if place.1 == w {
        return;
    }
    place.1 = w;
    let (widths, least) = (sheet.cols.iter().map(|c| c.1).collect::<Vec<_>>(), sheet.row_h);
    for row in sheet.rows.iter_mut().filter(|r| r.fits) {
        row.h = fitted_h(&row.cells, widths.iter().copied(), least);
    }
    book.widened += 1;
    s.version += 1;
}

/// Sizes row `row` of the sheet shown, `h` high, or to its text.
fn size_row(s: &mut Host, row: usize, h: Option<f32>) {
    let Some(book) = book_mut(s) else { return };
    let Some(sheet) = sheet_mut(book) else { return };
    let (widths, least) = (sheet.cols.iter().map(|c| c.1).collect::<Vec<_>>(), sheet.row_h);
    let Some(place) = sheet.rows.get_mut(row) else { return };
    place.h = h.unwrap_or_else(|| fitted_h(&place.cells, widths.into_iter(), least)).clamp(ROW_LEAST, ROW_MOST).round();
    place.fits = h.is_none();
    s.version += 1;
}

/// The size of column `col`, or of row `row`, of the sheet shown.
fn col_w(s: &mut Host, col: usize) -> f32 {
    book_mut(s).and_then(|b| b.sheets.get(b.at)).and_then(|sh| sh.cols.get(col)).map_or(64.0, |c| c.1)
}

fn row_h(s: &mut Host, row: usize) -> f32 {
    book_mut(s).and_then(|b| b.sheets.get(b.at)).and_then(|sh| sh.rows.get(row)).map_or(20.0, |r| r.h)
}

/// The strip along a heading's edge, the right one of a column's or the bottom of a row's, that is dragged to size it
/// and pressed twice to fit it to its text.
fn grip(key: String, across: bool, at: usize) -> El {
    let strip = rune::el().key(key).a11y_hidden();
    let strip = if across {
        strip.pin(None, Some(0.0), Some(0.0), Some(0.0)).w(GRIP).cursor(rune::Cursor::ResizeColumn)
    } else {
        strip.pin(Some(0.0), None, Some(0.0), Some(0.0)).h(GRIP).cursor(rune::Cursor::ResizeRow)
    };
    strip
        .on_drag(move |s: &mut Host, d: &mut rune::Drag, tx: &mut rune::Tx| {
            tx.instant();
            match d.phase {
                rune::Phase::Down => d.data = if across { col_w(s, at) } else { row_h(s, at) },
                rune::Phase::Move if across => size_col(s, at, Some(d.data + d.dx)),
                rune::Phase::Move => size_row(s, at, Some(d.data + d.dy)),
                rune::Phase::Up if d.cancelled() && across => size_col(s, at, Some(d.data)),
                rune::Phase::Up if d.cancelled() => size_row(s, at, Some(d.data)),
                rune::Phase::Up => {}
            }
        })
        .on_double_press(move |s: &mut Host, tx: &mut rune::Tx| {
            tx.instant();
            if across { size_col(s, at, None) } else { size_row(s, at, None) }
        })
}

fn book_mut(s: &mut Host) -> Option<&mut Book> {
    match s.preview.as_mut().and_then(|f| f.drawn.as_mut()) {
        Some(Drawn::Sheets(book)) => Some(book),
        _ => None,
    }
}

fn show_sheet(s: &mut Host, i: usize) {
    edit::keep(s);
    if let Some(book) = book_mut(s) {
        book.at = i;
        book.listed = false;
        let first = book.sheets.get(i).filter(|s| !s.rows.is_empty() && !s.cols.is_empty()).map(|_| (0, 0));
        book.pick(first);
        s.version += 1;
    }
}

fn pick(s: &mut Host, row: usize, col: usize) {
    edit::keep(s);
    if let Some(book) = book_mut(s) {
        book.pick(Some((row, col)));
        s.version += 1;
    }
}

/// The cell `(row, col)` a key moves to on a sheet `rows` by `cols`, staying on it.
fn moved(at: (usize, usize), key: &rune::Key, rows: usize, cols: usize) -> Option<(usize, usize)> {
    let (r, c) = at;
    let to = match key {
        rune::Key::Left => (r, c.saturating_sub(1)),
        rune::Key::Right => (r, c + 1),
        rune::Key::Up => (r.saturating_sub(1), c),
        rune::Key::Down => (r + 1, c),
        _ => return None,
    };
    Some((to.0.min(rows.saturating_sub(1)), to.1.min(cols.saturating_sub(1))))
}

fn sheet_key(s: &mut Host, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    let Some(book) = book_mut(s) else { return false };
    let Some((r, c)) = book.picked else { return false };
    let Some(sheet) = book.sheets.get(book.at) else { return false };
    if ev.mods.cmd && ev.key == rune::Key::Command('c') && tx.text_selection().is_none() {
        tx.copy(sheet.rows.get(r).and_then(|row| row.cells.get(c)).map(|cell| cell.words.clone()).unwrap_or_default());
        return true;
    }
    // As in a workbook's program: typing writes over the cell, Return or F2 goes into it, Delete empties it.
    if !ev.mods.cmd && !ev.mods.ctrl {
        match &ev.key {
            rune::Key::Text(words) => return edit::start(s, Some(words), tx),
            rune::Key::Enter | rune::Key::Function(2) => return edit::start(s, None, tx),
            rune::Key::Delete | rune::Key::Backspace if book.can => {
                book.typed = TextEdit::new("");
                edit::keep(s);
                return true;
            }
            _ => {}
        }
    }
    if ev.mods.cmd || ev.mods.shift {
        return false;
    }
    let Some(to) = moved((r, c), &ev.key, sheet.rows.len(), sheet.cols.len()) else { return false };
    book.pick(Some(to));
    s.version += 1;
    tx.instant();
    tx.scroll_into_view("office-grid-picked");
    true
}

/// The sheet shown, with the cell picked above it and the sheets' tabs below, in a place `width` wide.
pub fn view(p: &Pal, book: &Book, width: f32) -> El {
    let Some(sheet) = book.sheets.get(book.at) else { return rune::el() };
    let picked = book.picked.and_then(|(r, c)| Some((r, c, sheet.rows.get(r)?, sheet.cols.get(c)?)));
    let bar = (book.sheets.len() > 1).then(|| sheet_bar(p, book));
    col()
        .key("office-sheets")
        // A column's place and the drag that sizes it are counted from the left.
        .dir(rune::Direction::Ltr)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(picked_bar(p, book, picked.map(|(_, c, r, (letters, _))| (format!("{letters}{}", r.number), r.cells.get(c).map_or("", |cell| cell.typed.as_str())))))
        .child(grid(p, book, sheet, picked.map(|(r, c, _, _)| (r, c)), width))
        .children(bar)
}

/// The cell picked, by its name, and what was typed in it, above the grid as a workbook's program shows them.
/// In a workbook that can be changed, the words are a box to type in.
fn picked_bar(p: &Pal, book: &Book, picked: Option<(String, &str)>) -> El {
    let words = if book.can && picked.is_some() { typed_box(p, book) } else { typed_words(p, picked.as_ref().map_or("", |(_, typed)| typed)) };
    let (name, _) = picked.unwrap_or_default();
    row()
        .key("office-picked")
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
        .child(
            row()
                .key("office-picked-name")
                .w(72.0)
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(p.layer2)
                .label(t!("preview_cell"))
                .child(text(name).font(TextStyle::new(12.5, 500.0)).color(p.text).truncate()),
        )
        .child(text("fx").font(TextStyle::new(13.0, 500.0).italic()).color(p.muted))
        .child(words)
}

fn typed_words(p: &Pal, typed: &str) -> El {
    text(typed.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0)
}

/// The box the picked cell is typed in.
fn typed_box(p: &Pal, book: &Book) -> El {
    let input = text_input(&book.typed, TextStyle::new(13.0, 400.0))
        .key(edit::INPUT)
        .label(t!("preview_cell"))
        .color(p.text)
        .single_line()
        .on_edit_opt(|s: &mut Host| book_mut(s).map(|b| &mut b.typed))
        .on_input_key(|s: &mut Host, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
            if ev.key != rune::Key::Escape {
                return false;
            }
            edit::leave(s);
            tx.focus("office-grid", false);
            tx.instant();
            true
        })
        // A press elsewhere keeps what was typed, as in a workbook's program.
        .on_focus_change(|s: &mut Host, focused: bool, _: &mut rune::Tx| {
            if !focused {
                edit::keep(s);
            }
        })
        .on_submit(|s: &mut Host, tx: &mut rune::Tx| {
            edit::keep(s);
            if let Some(book) = book_mut(s)
                && let Some((r, c)) = book.picked
            {
                let rows = book.sheets.get(book.at).map_or(0, |sheet| sheet.rows.len());
                book.pick(Some(((r + 1).min(rows.saturating_sub(1)), c)));
                s.version += 1;
            }
            tx.focus("office-grid", false);
            tx.scroll_into_view("office-grid-picked");
            tx.instant();
        });
    row().key("office-picked-value").min_w(0.0).shrink().grow(1.0).clip_rounded(0.0).child(input.grow(1.0).shrink().min_w(0.0))
}

/// Columns after the sheet's own, empty, to fill the place's `width`.
fn filling_cols(sheet: &Sheet, width: f32) -> Vec<(String, f32)> {
    let mut used = NUMBERS_W + sheet.cols.iter().map(|(_, w)| w).sum::<f32>();
    let w = sheet.col_w.max(24.0);
    let mut out = Vec::new();
    let mut col = sheet.next_col;
    while used < width && out.len() < 64 {
        out.push((letters(col), w));
        used += w;
        col += 1;
    }
    out
}

/// Where the cell at `row`, `col` lies among the cells, from the grid's corner.
fn cell_rect(sheet: &Sheet, row: usize, col: usize) -> [f32; 4] {
    let x = NUMBERS_W + sheet.cols.iter().take(col).map(|(_, w)| w).sum::<f32>();
    let y = HEAD_H + sheet.rows.iter().take(row).map(|r| r.h).sum::<f32>();
    let w = sheet.cols.get(col).map_or(0.0, |c| c.1);
    let h = sheet.rows.get(row).map_or(0.0, |r| r.h);
    [x, y, w, h]
}

fn grid(p: &Pal, book: &Book, sheet: &Sheet, picked: Option<(usize, usize)>, width: f32) -> El {
    let look = Look::of(p);
    let more_cols = filling_cols(sheet, width);
    let frame = picked.map(|(r, c)| {
        let [x, y, w, h] = cell_rect(sheet, r, c);
        rune::el().key("office-grid-picked").pin(Some(x - 1.0), Some(y - 1.0), None, None).w(w + 1.0).h(h + 1.0).border(2.0, p.accent).a11y_hidden()
    });
    col()
        .key("office-grid")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        // A press on a cell takes the keys: the arrows move to the next cell, ⌘C copies the one picked.
        .focusable(true)
        .no_focus_ring()
        .on_key(sheet_key)
        .fill(look.ground)
        .child(
            col()
                .key("office-grid-rows")
                .child(cells(&look, (Arc::as_ptr(&book.sheets) as usize, book.at, book.widened), sheet, &more_cols, picked))
                .children(frame)
                .children(sheet.cut.then(|| row().padding(10.0).child(cut_note(p)))),
        )
}

/// A heading cell: a column's letters, or a row's number, lit for the picked cell's.
fn head(look: &Look, key: String, w: f32, words: String, lit: bool) -> El {
    row()
        .key(key)
        .w(w)
        .h(HEAD_H)
        .center_y()
        .justify_center()
        .fill(if lit { look.lit } else { look.head })
        .border_sides([0.0, 1.0, 1.0, 0.0], look.line)
        .child(text(words).font(TextStyle::new(11.5, if lit { 600.0 } else { 500.0 })).color(if lit { look.lit_ink } else { look.head_ink }))
}

/// The grid's cells under their headings. Each row is kept built for its sheet and look until the picked cell comes to
/// it or leaves it, or it or a column is sized, so a press builds two rows again rather than the whole sheet.
fn cells(look: &Look, shown: (usize, usize, u32), sheet: &Sheet, more_cols: &[(String, f32)], picked: Option<(usize, usize)>) -> El {
    let line = look.line;
    let empty = |key: String, w: f32, h: f32| rune::el().key(key).w(w).h(h).border_sides([0.0, 1.0, 1.0, 0.0], line);
    let (picked_row, picked_col) = (picked.map(|p| p.0), picked.map(|p| p.1));
    let heading = row()
        .key("office-grid-head")
        .sticky_top(0.0)
        .child(head(look, "office-grid-corner".into(), NUMBERS_W, String::new(), false).sticky_left(0.0))
        .children(
            sheet.cols.iter().chain(more_cols).enumerate().map(|(i, (name, w))| {
                let heading = head(look, format!("office-grid-col-{i}"), *w, name.clone(), picked_col == Some(i));
                if i < sheet.cols.len() { heading.child(grip(format!("office-grid-col-grip-{i}"), true, i)) } else { heading }
            }),
        );
    let own = sheet.cols.len();
    let version = (shown, look.dark, more_cols.len());
    let rows = sheet.rows.iter().enumerate().map(|(ri, r)| {
        let key = format!("office-grid-row-{}", r.number);
        let lit = picked_row == Some(ri);
        rune::memo(key.clone(), (version, lit, r.h.to_bits()), || {
            let number = head(look, format!("office-grid-n-{}", r.number), NUMBERS_W, r.number.to_string(), lit)
                .h(r.h)
                .child(grip(format!("office-grid-row-grip-{}", r.number), false, ri));
            row()
                .key(key)
                .child(number.sticky_left(0.0))
                .children(r.cells.iter().zip(&sheet.cols).enumerate().map(|(ci, (cell, (_, w)))| cell_place(look, cell, *w, r.h, ri, ci)))
                .children(more_cols.iter().enumerate().map(|(i, (_, w))| empty(format!("office-grid-c-{}", own + i), *w, r.h)))
        })
    });
    // A sheet cut short ends at its note; another goes on in empty rows, as far as a window shows.
    let count = u32::try_from(sheet.rows.len()).unwrap_or(u32::MAX);
    let empty_rows = if sheet.cut { 0 } else { ROWS_SHOWN.saturating_sub(count) };
    let more_rows = rune::memo("office-grid-more", version, || {
        col().key("office-grid-more").children((0..empty_rows).map(|k| {
            let number = sheet.next_row + k + 1;
            let h = sheet.row_h.max(16.0);
            row()
                .key(format!("office-grid-row-{number}"))
                .child(head(look, format!("office-grid-n-{number}"), NUMBERS_W, number.to_string(), false).h(h).sticky_left(0.0))
                .children(sheet.cols.iter().chain(more_cols).enumerate().map(|(i, (_, w))| empty(format!("office-grid-c-{i}"), *w, h)))
        }))
    });
    col().key("office-grid-body").child(heading).children(rows).child(more_rows)
}

/// One of the sheet's own cells, `w` wide and `h` high, at row `ri` and column `ci`.
fn cell_place(look: &Look, cell: &Cell, w: f32, h: f32, ri: usize, ci: usize) -> El {
    let mut font = TextStyle::new(cell.px(), if cell.bold { 700.0 } else { 400.0 });
    if cell.italic {
        font = font.italic();
    }
    let (ground, ink) = look.cell(cell);
    let words = text(cell.words.clone()).font(font).color(ink).shrink().min_w(0.0);
    let words = if cell.wrap {
        words.wrap().grow(1.0).align(match cell.align {
            Align::Left => rune::Align::Start,
            Align::Center => rune::Align::Center,
            Align::Right => rune::Align::End,
        })
    } else {
        words.truncate()
    };
    let place = row()
        .key(format!("office-grid-c-{ci}"))
        .w(w)
        .h(h)
        .px(CELL_PAD)
        .py(2.0)
        .fill(ground)
        .border_sides([0.0, 1.0, 1.0, 0.0], look.line)
        .on_press(move |s: &mut Host, tx: &mut rune::Tx| {
            tx.focus("office-grid", false);
            pick(s, ri, ci);
        })
        .on_double_press(move |s: &mut Host, tx: &mut rune::Tx| {
            pick(s, ri, ci);
            edit::start(s, None, tx);
        })
        .child(words);
    // The lines a wrapped cell's height was worked out for are a guess: any more stay inside it.
    let place = if cell.wrap { place.clip_rounded(0.0) } else { place };
    let place = match cell.high {
        High::Top => place.items_start(),
        High::Middle => place.center_y(),
        High::Bottom => place.items_end(),
    };
    match cell.align {
        Align::Left => place,
        Align::Center => place.justify_center(),
        Align::Right => place.justify_end(),
    }
}

/// Every sheet under the grid, as a workbook's program shows them: a list of them all, with the shown one ticked,
/// for a workbook of many, and a tab for each, the shown one raised.
fn sheet_bar(p: &Pal, book: &Book) -> El {
    let names: Vec<String> = book.sheets.iter().map(|sheet| sheet.name.clone()).collect();
    // Named for what it lists, not for the sheet shown: the raised tab says that.
    let list = rune_kit::Select::new("office-sheet-list", &names)
        .label(t!("preview_sheets"))
        .placeholder(t!("preview_sheets"))
        .appearance(rune_kit::SelectAppearance::Inline)
        .open(book.listed)
        .on_toggle(|s: &mut Host| {
            if let Some(book) = book_mut(s) {
                book.listed = !book.listed;
                s.version += 1;
            }
        })
        .on_close(|s: &mut Host| {
            if let Some(book) = book_mut(s) {
                book.listed = false;
                s.version += 1;
            }
        })
        .on_choose(move |s: &mut Host, chosen: &str, _tx: &mut rune::Tx| {
            if let Some(i) = names.iter().position(|name| name == chosen) {
                show_sheet(s, i);
            }
        });
    let at = book.at;
    let tabs = row().key("office-sheet-tabs").grow(1.0).min_w(0.0).scroll_x().gap(2.0).center_y().children(book.sheets.iter().enumerate().map(|(i, sheet)| {
        let on = i == at;
        let tab = row()
            .key(format!("office-sheet-tab-{i}"))
            .role("tab")
            .label(sheet.name.clone())
            .px(12.0)
            .h(28.0)
            .center_y()
            .radius(7.0)
            .child(
                text(sheet.name.clone())
                    .font(TextStyle::new(12.5, if on { 600.0 } else { 450.0 }))
                    .color(if on { p.text } else { p.muted })
                    .truncate()
                    .max_w(220.0),
            )
            .on_press(move |s: &mut Host| show_sheet(s, i));
        if on { tab.fill(p.layer3).border(1.0, p.border) } else { tab.hover(crate::shell::soft(p)) }
    }));
    row()
        .key("office-sheet-bar")
        .w_full()
        .h(40.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted)
        .fill(p.layer1)
        .child(crate::bot_form::mounted(p, list).shrink().max_w(240.0))
        .child(rune::el().key("office-sheet-rule").w(1.0).h(20.0).fill(p.border_muted))
        .child(tabs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_lettered_as_a_sheet_letters_them() {
        assert_eq!([letters(0), letters(25), letters(26), letters(27), letters(701), letters(702)], ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn a_cells_text_takes_a_colour_that_reads_on_its_ground() {
        let dark = Look {
            ground: rgb([20, 20, 20]),
            line: rgb([60, 60, 60]),
            head: rgb([30, 30, 30]),
            head_ink: rgb([150, 150, 150]),
            lit: rgb([30, 60, 40]),
            lit_ink: rgb([230, 230, 230]),
            ink: rgb([230, 230, 230]),
            dark: true,
        };
        let black = Cell { color: Some([0, 0, 0]), ..Default::default() };
        assert_eq!(dark.cell(&black).1, rgb([230, 230, 230]), "black text on a dark ground takes the look's ink");
        let red = Cell { color: Some([255, 80, 80]), ..Default::default() };
        assert_eq!(dark.cell(&red).1, rgb([255, 80, 80]), "a colour that reads keeps itself");
        let light = Look { ground: rune::Color::WHITE, dark: false, ..dark };
        let yellow_fill = Cell { fill: Some([255, 230, 0]), ..Default::default() };
        assert_eq!(light.cell(&yellow_fill), (rgb([255, 230, 0]), rgb([33, 33, 33])), "light ink on a light fill turns dark");
    }

    #[test]
    fn a_pale_fill_turns_grey_and_a_strong_one_a_deep_shade_on_a_dark_look() {
        let [r, g, b] = dark_shade([232, 238, 247]);
        assert!((34..45).contains(&r) && b.abs_diff(r) < 6, "a pale heading turns a grey a little above the cells: {r} {g} {b}");
        let [r, g, b] = dark_shade([255, 255, 255]);
        assert!(r == g && g == b && r < 40, "white turns a dark grey: {r}");
        let [r, g, _] = dark_shade([255, 199, 206]);
        assert!(r > g && r < 90, "a pale red stays a red, deep: {r} {g}");
    }

    #[test]
    fn a_column_fitted_to_its_text_takes_its_longest_and_stays_within_bounds() {
        let cell = |words: &str| Cell { words: words.into(), size: 11.0, ..Default::default() };
        let row = |words: &str| Row { number: 1, h: 20.0, fits: true, cells: vec![cell(words)] };
        let sheet = Sheet { cols: vec![("A".into(), 64.0)], rows: vec![row("kısa"), row("100x12 1/2 EVAPORATÖR 35X35")], col_w: 64.0, ..Default::default() };
        let w = fitted_w(&sheet, 0);
        assert!(w > 200.0 && w < 260.0, "the longest text sets the width: {w}");
        let short = Sheet { rows: vec![row("a")], ..sheet.clone() };
        assert_eq!(fitted_w(&short, 0), 64.0, "never narrower than the sheet's own width");
        let long = Sheet { rows: vec![row(&"x".repeat(500))], ..sheet };
        assert_eq!(fitted_w(&long, 0), COL_MOST);
    }

    #[test]
    fn empty_columns_fill_the_place_after_the_sheets_own() {
        let sheet = Sheet { cols: vec![("A".into(), 100.0), ("B".into(), 100.0)], next_col: 2, col_w: 64.0, ..Default::default() };
        let more = filling_cols(&sheet, NUMBERS_W + 200.0 + 130.0);
        assert_eq!(more, vec![("C".to_owned(), 64.0), ("D".to_owned(), 64.0), ("E".to_owned(), 64.0)]);
    }

    #[test]
    fn wrapped_text_takes_the_lines_its_words_fill() {
        assert_eq!(wrapped_lines("Stok 01.01.2026", 100.0, 10.0), 2, "two words, each on a line of ten characters");
        assert_eq!(wrapped_lines("Son kayıttaki stok (27.08.2026)", 100.0, 10.0), 5);
        assert_eq!(wrapped_lines("short", 100.0, 10.0), 1);
        assert_eq!(wrapped_lines("a\nb", 100.0, 10.0), 2, "each line begun in the text");
        assert_eq!(wrapped_lines("abcdefghijklmnopqrstuvwxy", 100.0, 10.0), 3, "a word longer than the line is broken");
    }

    #[test]
    fn the_arrows_move_the_picked_cell_and_stop_at_the_sheets_edges() {
        use rune::Key;
        assert_eq!(moved((2, 3), &Key::Right, 10, 5), Some((2, 4)));
        assert_eq!(moved((2, 4), &Key::Right, 10, 5), Some((2, 4)), "the last column stays");
        assert_eq!(moved((0, 0), &Key::Up, 10, 5), Some((0, 0)));
        assert_eq!(moved((9, 1), &Key::Down, 10, 5), Some((9, 1)));
        assert_eq!(moved((4, 1), &Key::Left, 10, 5), Some((4, 0)));
        assert_eq!(moved((4, 1), &Key::Enter, 10, 5), None);
    }

    #[test]
    fn the_cell_picked_is_framed_where_it_lies() {
        let row = |number, h| Row { number, h, fits: false, cells: vec![] };
        let sheet = Sheet { cols: vec![("A".into(), 100.0), ("B".into(), 60.0)], rows: vec![row(1, 40.0), row(2, 20.0)], ..Default::default() };
        assert_eq!(cell_rect(&sheet, 1, 1), [NUMBERS_W + 100.0, HEAD_H + 40.0, 60.0, 20.0]);
    }
}
