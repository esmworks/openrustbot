//! A workbook's sheets as a workbook's program shows them: a grid with its column letters and row numbers, a cell
//! picked with its name and what was typed in it above, and a tab for each sheet below.
//!
//! A sheet takes the app's look: its cells keep their own fills, turned to their dark shade on a dark look, and any text
//! that would not read on its cell takes the look's own. Each row is built once for each sheet shown; a press on a cell
//! builds again only the rows it leaves and comes to, and moves the frame laid over it.

use std::sync::Arc;

use rune::{El, TextStyle, col, row, text};
use session_view::palette::Pal;

use crate::Host;
use crate::office_view::{Drawn, cut_note};
use crate::text::t;

/// The most columns and cells of a sheet drawn; a sheet keeps at least `ROWS_LEAST` rows within the cells.
const COLS_MAX: u32 = 60;
const CELLS_MAX: u32 = 20_000;
const ROWS_LEAST: u32 = 50;
/// The heading row's height and the row numbers' width.
const HEAD_H: f32 = 22.0;
const NUMBERS_W: f32 = 44.0;
/// The fewest rows a sheet's place shows, empty ones after its own, as a workbook's program fills its window.
const ROWS_SHOWN: u32 = 80;
/// The room left and right of a cell's text, and the space a line of it takes for each pixel of its size.
const CELL_PAD: f32 = 4.0;
const LINE: f32 = 1.3;
/// The share of its size a character's width comes to, on average, to tell how many lines wrapped text takes.
const CHAR_W: f32 = 0.56;

/// A workbook shown: its sheets, the one shown, whether the list of them all is open, and the cell picked, by its
/// place among the rows and columns shown.
#[derive(Clone)]
pub struct Book {
    sheets: Arc<Vec<Sheet>>,
    at: usize,
    listed: bool,
    picked: Option<(usize, usize)>,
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
    cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Cell {
    /// The value as its format shows it, and what was typed: a formula, or the value itself.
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
    let read = match ext {
        "xls" => gridcraft_xlsx::read_xls(bytes),
        "ods" => gridcraft_xlsx::read_ods(bytes),
        _ => gridcraft_xlsx::read_xlsx(bytes),
    };
    let (book, _) = read.map_err(|e| anyhow::anyhow!("{e}"))?;
    let sheets = sheets(&book);
    let picked = sheets.first().filter(|s| !s.rows.is_empty() && !s.cols.is_empty()).map(|_| (0, 0));
    Ok(Book { sheets: Arc::new(sheets), at: 0, listed: false, picked })
}

fn sheets(book: &gridcraft_model::Workbook) -> Vec<Sheet> {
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
                                words: shown.text,
                                typed: sheet.input_text(at),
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
                    let h = match sheet.rows.get(&r).and_then(|l| l.size) {
                        Some(h) => h,
                        None => cells.iter().zip(&cols).map(|(cell, (_, w))| cell.needs(*w)).fold(sheet.default_row_height, f32::max),
                    };
                    Row { number: r + 1, h, cells }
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

fn book_mut(s: &mut Host) -> Option<&mut Book> {
    match s.preview.as_mut().and_then(|f| f.drawn.as_mut()) {
        Some(Drawn::Sheets(book)) => Some(book),
        _ => None,
    }
}

fn show_sheet(s: &mut Host, i: usize) {
    if let Some(book) = book_mut(s) {
        book.at = i;
        book.listed = false;
        book.picked = book.sheets.get(i).filter(|s| !s.rows.is_empty() && !s.cols.is_empty()).map(|_| (0, 0));
        s.version += 1;
    }
}

fn pick(s: &mut Host, row: usize, col: usize) {
    if let Some(book) = book_mut(s) {
        book.picked = Some((row, col));
        s.version += 1;
    }
}

/// The sheet shown, with the cell picked above it and the sheets' tabs below, in a place `width` wide.
pub fn view(p: &Pal, book: &Book, width: f32) -> El {
    let Some(sheet) = book.sheets.get(book.at) else { return rune::el() };
    let picked = book.picked.and_then(|(r, c)| Some((r, c, sheet.rows.get(r)?, sheet.cols.get(c)?)));
    let bar = (book.sheets.len() > 1).then(|| sheet_bar(p, book));
    col()
        .key("office-sheets")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(picked_bar(p, picked.map(|(_, c, r, (letters, _))| (format!("{letters}{}", r.number), r.cells.get(c).map_or("", |cell| cell.typed.as_str())))))
        .child(grid(p, book, sheet, picked.map(|(r, c, _, _)| (r, c)), width))
        .children(bar)
}

/// The cell picked, by its name, and what was typed in it, above the grid as a workbook's program shows them.
fn picked_bar(p: &Pal, picked: Option<(String, &str)>) -> El {
    let (name, typed) = picked.unwrap_or_default();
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
        .child(text(typed.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0).grow(1.0))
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
        .fill(look.ground)
        .child(
            col()
                .key("office-grid-rows")
                .child(cells(&look, (Arc::as_ptr(&book.sheets) as usize, book.at), sheet, &more_cols, picked))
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
/// it or leaves it, so a press builds two rows again rather than the whole sheet.
fn cells(look: &Look, shown: (usize, usize), sheet: &Sheet, more_cols: &[(String, f32)], picked: Option<(usize, usize)>) -> El {
    let line = look.line;
    let empty = |key: String, w: f32, h: f32| rune::el().key(key).w(w).h(h).border_sides([0.0, 1.0, 1.0, 0.0], line);
    let (picked_row, picked_col) = (picked.map(|p| p.0), picked.map(|p| p.1));
    let heading = row()
        .key("office-grid-head")
        .sticky_top(0.0)
        .child(head(look, "office-grid-corner".into(), NUMBERS_W, String::new(), false).sticky_left(0.0))
        .children(
            sheet.cols.iter().chain(more_cols).enumerate().map(|(i, (name, w))| head(look, format!("office-grid-col-{i}"), *w, name.clone(), picked_col == Some(i))),
        );
    let own = sheet.cols.len();
    let version = (shown, look.dark, more_cols.len());
    let rows = sheet.rows.iter().enumerate().map(|(ri, r)| {
        let key = format!("office-grid-row-{}", r.number);
        let lit = picked_row == Some(ri);
        rune::memo(key.clone(), (version, lit), || {
            row()
                .key(key)
                .child(head(look, format!("office-grid-n-{}", r.number), NUMBERS_W, r.number.to_string(), lit).h(r.h).sticky_left(0.0))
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
        .on_press(move |s: &mut Host| pick(s, ri, ci))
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
    fn the_cell_picked_is_framed_where_it_lies() {
        let row = |number, h| Row { number, h, cells: vec![] };
        let sheet = Sheet { cols: vec![("A".into(), 100.0), ("B".into(), 60.0)], rows: vec![row(1, 40.0), row(2, 20.0)], ..Default::default() };
        assert_eq!(cell_rect(&sheet, 1, 1), [NUMBERS_W + 100.0, HEAD_H + 40.0, 60.0, 20.0]);
    }
}
