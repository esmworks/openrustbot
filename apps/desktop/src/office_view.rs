//! A Word document or a workbook a bot sent, drawn here as the file itself: a document's pages laid out and drawn as
//! Word prints them, a workbook's sheets as a grid with its column letters, row numbers and sheet tabs. Both are read
//! on a thread of their own; a file that can't be read is left to Quick Look, as before.
//!
//! A document's pages are paper, white whatever the app's look, as printed. A sheet takes the app's look, as a
//! workbook's program does: its cells keep their own fills, toned down on a dark look, and any text that would not
//! read on its cell takes the look's own.

use std::path::Path;
use std::sync::Arc;

use rune::{El, SurfaceFit, TextStyle, col, row, text};
use session_view::palette::Pal;

use crate::Host;
use crate::text::t;

/// The most of a file read: an office file a bot made is far smaller.
const FILE_MAX: u64 = 50 * 1024 * 1024;
/// The most pages drawn, and how sharp: pixels for each point of the page, enough for a page at its own size on a
/// sharp screen.
const PAGES_MAX: usize = 60;
const PAGE_SCALE: f32 = 2.0;
/// Room around and between the pages.
const PAGE_GAP: f32 = 16.0;
/// The most columns and cells of a sheet drawn; a sheet keeps at least `ROWS_LEAST` rows within the cells.
const COLS_MAX: u32 = 60;
const CELLS_MAX: u32 = 20_000;
const ROWS_LEAST: u32 = 50;
/// The heading row's height and the row numbers' width.
const HEAD_H: f32 = 22.0;
const NUMBERS_W: f32 = 44.0;

/// The kinds drawn here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Office {
    Document,
    Workbook,
}

/// Which kind a file's name says it is, if one drawn here.
pub fn office(name: &str) -> Option<Office> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "docx" => Some(Office::Document),
        "xlsx" | "xlsm" | "xls" | "ods" => Some(Office::Workbook),
        _ => None,
    }
}

/// A file read and drawn, ready to show.
#[derive(Clone)]
pub enum Drawn {
    Pages { pages: Arc<Vec<Page>>, cut: bool },
    /// A workbook's sheets, the one shown, and whether the list of them all is open.
    Sheets { sheets: Arc<Vec<Sheet>>, at: usize, listed: bool },
}

impl std::fmt::Debug for Drawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Drawn::Pages { pages, cut } => write!(f, "Pages({}, cut: {cut})", pages.len()),
            Drawn::Sheets { sheets, at, .. } => write!(f, "Sheets({}, at: {at})", sheets.len()),
        }
    }
}

/// A page drawn, with its size in points.
#[derive(Clone)]
pub struct Page {
    w: f32,
    h: f32,
    pixels: rune::Pixels,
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
    words: String,
    bold: bool,
    italic: bool,
    size: f32,
    color: Option<[u8; 3]>,
    fill: Option<[u8; 3]>,
    align: Align,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Reads and draws a file; slow, so off the window's thread.
pub fn draw(at: &Path, kind: Office) -> anyhow::Result<Drawn> {
    let size = std::fs::metadata(at)?.len();
    anyhow::ensure!(size <= FILE_MAX, "the file is too large to draw here");
    let bytes = std::fs::read(at)?;
    match kind {
        Office::Document => document(&bytes),
        Office::Workbook => {
            let ext = at.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let read = match ext.as_str() {
                "xls" => gridcraft_xlsx::read_xls(&bytes),
                "ods" => gridcraft_xlsx::read_ods(&bytes),
                _ => gridcraft_xlsx::read_xlsx(&bytes),
            };
            let (book, _) = read.map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(Drawn::Sheets { sheets: Arc::new(sheets(&book)), at: 0, listed: false })
        }
    }
}

fn document(bytes: &[u8]) -> anyhow::Result<Drawn> {
    anyhow::ensure!(!wordcraft_docx::is_encrypted(bytes), "the document is locked with a password");
    let doc = wordcraft_docx::read(bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
    let options = wordcraft_layout::LayoutOptions { output_page_refs: true, ..Default::default() };
    let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &options);
    // Headers and footers at full strength, as printed; an editor dims them.
    let mut look = wordcraft_render::RenderOptions::default();
    look.display.dim_header = false;
    let pages = laid
        .pages
        .iter()
        .take(PAGES_MAX)
        .map(|page| {
            let drawn = wordcraft_render::render_page(&doc, page, PAGE_SCALE, &look);
            Page { w: page.w, h: page.h, pixels: rune::Pixels::from_rgba(drawn.width, drawn.height, drawn.to_straight()) }
        })
        .collect::<Vec<_>>();
    anyhow::ensure!(!pages.is_empty(), "the document has no pages");
    Ok(Drawn::Pages { pages: Arc::new(pages), cut: laid.pages.len() > PAGES_MAX })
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

fn sheets(book: &gridcraft_model::Workbook) -> Vec<Sheet> {
    use gridcraft_model::{HAlign, PatternType, Visibility};
    let shown = |line: Option<&gridcraft_model::LineInfo>| !line.is_some_and(|l| l.hidden);
    book.sheets
        .iter()
        .filter(|sheet| sheet.visibility == Visibility::Visible)
        .map(|sheet| {
            let Some(used) = sheet.used_range() else {
                return Sheet { name: sheet.name.clone(), col_w: sheet.default_col_width, row_h: sheet.default_row_height, ..Default::default() };
            };
            let last_col = used.end.col.min(COLS_MAX - 1);
            let cols: Vec<u32> = (0..=last_col).filter(|c| shown(sheet.cols.get(c))).collect();
            let rows_max = (CELLS_MAX / (last_col + 1)).max(ROWS_LEAST);
            let last_row = used.end.row.min(rows_max - 1);
            let rows = (0..=last_row)
                .filter(|r| shown(sheet.rows.get(r)))
                .map(|r| Row {
                    number: r + 1,
                    h: sheet.rows.get(&r).and_then(|l| l.size).unwrap_or(sheet.default_row_height),
                    cells: cols
                        .iter()
                        .map(|&c| {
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
                                words: shown.text,
                                bold: style.font.bold,
                                italic: style.font.italic,
                                size: style.font.size,
                                color: shown.color.and_then(|c| c.rgb()).or_else(|| style.font.color.resolve(&book.theme)),
                                fill,
                            }
                        })
                        .collect(),
                })
                .collect();
            Sheet {
                name: sheet.name.clone(),
                cols: cols
                    .iter()
                    .map(|&c| (letters(c), sheet.cols.get(&c).and_then(|l| l.size).unwrap_or(sheet.default_col_width)))
                    .collect(),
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

const PAPER: [u8; 3] = [255, 255, 255];
/// The fewest rows a sheet's place shows, empty ones after its own, as a workbook's program fills its window.
const ROWS_SHOWN: u32 = 80;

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
    ink: rune::Color,
    dark: bool,
}

impl Look {
    fn of(p: &Pal) -> Look {
        if p.dark {
            Look { ground: p.layer1, line: p.border_muted, head: p.layer2, head_ink: p.muted, ink: p.text, dark: true }
        } else {
            Look {
                ground: rgb(PAPER),
                line: rgb([222, 224, 228]),
                head: rgb([244, 245, 247]),
                head_ink: rgb([96, 100, 108]),
                ink: rgb([33, 33, 33]),
                dark: false,
            }
        }
    }

    /// A cell's ground and its text's colour: its own fill, toned toward a dark ground so it stays a tint, and its own
    /// text colour where that reads, else whichever of dark or light ink does.
    fn cell(&self, cell: &Cell) -> (rune::Color, rune::Color) {
        let ground = match cell.fill {
            Some(fill) if self.dark => rgb(fill).mix(self.ground, 0.72),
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

/// The file drawn, filling the place under the file's bar that is `width` wide.
pub fn view(p: &Pal, drawn: &Drawn, width: f32) -> El {
    match drawn {
        Drawn::Pages { pages, cut } => pages_view(p, pages, *cut, width),
        Drawn::Sheets { sheets, at, listed } => sheets_view(p, sheets, *at, *listed, width),
    }
}

/// A line under what is drawn when the file has more than is shown.
fn cut_note(p: &Pal) -> El {
    text(t!("preview_cut")).font(TextStyle::new(12.0, 400.0)).color(p.muted).wrap().w_full().align(rune::Align::Center)
}

fn pages_view(p: &Pal, pages: &[Page], cut: bool, width: f32) -> El {
    let room = (width - 2.0 * PAGE_GAP).max(120.0);
    col()
        .key("office-pages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .fill(p.layer2)
        .child(
            col()
                .key("office-pages-list")
                .w_full()
                .padding(PAGE_GAP)
                .gap(PAGE_GAP)
                .items_center()
                .children(pages.iter().enumerate().map(|(i, page)| {
                    // At most its own size, so its text stays as sharp as it was drawn.
                    let w = room.min(page.w);
                    rune::el()
                        .key(format!("office-page-{i}"))
                        .w(w)
                        .h(w * page.h / page.w.max(1.0))
                        .fill(rgb(PAPER))
                        .border(1.0, p.border_muted)
                        .pixels_fit(&page.pixels, SurfaceFit::Fill)
                }))
                .children(cut.then(|| cut_note(p))),
        )
}

/// The workbook's state while it is shown, for the sheet bar's presses to change.
fn sheets_state(s: &mut Host) -> Option<(&mut usize, &mut bool)> {
    match s.preview.as_mut().and_then(|f| f.drawn.as_mut()) {
        Some(Drawn::Sheets { at, listed, .. }) => Some((at, listed)),
        _ => None,
    }
}

fn show_sheet(s: &mut Host, i: usize) {
    if let Some((at, listed)) = sheets_state(s) {
        *at = i;
        *listed = false;
        s.version += 1;
    }
}

fn sheets_view(p: &Pal, sheets: &[Sheet], at: usize, listed: bool, width: f32) -> El {
    let grid = match sheets.get(at) {
        Some(sheet) => sheet_grid(p, sheet, width),
        None => rune::el(),
    };
    let bar = (sheets.len() > 1).then(|| sheet_bar(p, sheets, at, listed));
    col().key("office-sheets").w_full().grow(1.0).min_h(0.0).child(grid).children(bar)
}

/// Every sheet under the grid, as a workbook's program shows them: a list of them all, with the shown one ticked,
/// for a workbook of many, and a tab for each, the shown one raised.
fn sheet_bar(p: &Pal, sheets: &[Sheet], at: usize, listed: bool) -> El {
    let names: Vec<String> = sheets.iter().map(|sheet| sheet.name.clone()).collect();
    // Named for what it lists, not for the sheet shown: the raised tab says that.
    let list = rune_kit::Select::new("office-sheet-list", &names)
        .label(t!("preview_sheets"))
        .placeholder(t!("preview_sheets"))
        .appearance(rune_kit::SelectAppearance::Inline)
        .open(listed)
        .on_toggle(|s: &mut Host| {
            if let Some((_, listed)) = sheets_state(s) {
                *listed = !*listed;
                s.version += 1;
            }
        })
        .on_close(|s: &mut Host| {
            if let Some((_, listed)) = sheets_state(s) {
                *listed = false;
                s.version += 1;
            }
        })
        .on_choose(move |s: &mut Host, chosen: &str, _tx: &mut rune::Tx| {
            if let Some(i) = names.iter().position(|name| name == chosen) {
                show_sheet(s, i);
            }
        });
    let tabs = row().key("office-sheet-tabs").grow(1.0).min_w(0.0).scroll_x().gap(2.0).center_y().children(sheets.iter().enumerate().map(|(i, sheet)| {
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

fn sheet_grid(p: &Pal, sheet: &Sheet, width: f32) -> El {
    let look = Look::of(p);
    let line = look.line;
    let head = |key: String, w: f32, words: String| {
        row()
            .key(key)
            .w(w)
            .h(HEAD_H)
            .center_y()
            .justify_center()
            .fill(look.head)
            .border_sides([0.0, 1.0, 1.0, 0.0], line)
            .child(text(words).font(TextStyle::new(11.5, 500.0)).color(look.head_ink))
    };
    let empty = |key: String, w: f32, h: f32| rune::el().key(key).w(w).h(h).border_sides([0.0, 1.0, 1.0, 0.0], line);
    let more_cols = filling_cols(sheet, width);
    let heading = row()
        .key("office-grid-head")
        .sticky_top(0.0)
        .child(head("office-grid-corner".into(), NUMBERS_W, String::new()).sticky_left(0.0))
        .children(sheet.cols.iter().chain(&more_cols).enumerate().map(|(i, (name, w))| head(format!("office-grid-col-{i}"), *w, name.clone())));
    let own = sheet.cols.len();
    let rows = sheet.rows.iter().map(|r| {
        row()
            .key(format!("office-grid-row-{}", r.number))
            .child(head(format!("office-grid-n-{}", r.number), NUMBERS_W, r.number.to_string()).h(r.h).sticky_left(0.0))
            .children(r.cells.iter().zip(&sheet.cols).enumerate().map(|(i, (cell, (_, w)))| {
                let mut font = TextStyle::new(13.0 * (cell.size / 11.0).clamp(0.6, 2.4), if cell.bold { 700.0 } else { 400.0 });
                if cell.italic {
                    font = font.italic();
                }
                let (ground, ink) = look.cell(cell);
                let place = row()
                    .key(format!("office-grid-c-{i}"))
                    .w(*w)
                    .h(r.h)
                    .px(4.0)
                    .center_y()
                    .fill(ground)
                    .border_sides([0.0, 1.0, 1.0, 0.0], line)
                    .child(text(cell.words.clone()).font(font).color(ink).truncate().shrink().min_w(0.0));
                match cell.align {
                    Align::Left => place,
                    Align::Center => place.justify_center(),
                    Align::Right => place.justify_end(),
                }
            }))
            .children(more_cols.iter().enumerate().map(|(i, (_, w))| empty(format!("office-grid-c-{}", own + i), *w, r.h)))
    });
    // A sheet cut short ends at its note; another goes on in empty rows, as far as a window shows.
    let shown = u32::try_from(sheet.rows.len()).unwrap_or(u32::MAX);
    let empty_rows = if sheet.cut { 0 } else { ROWS_SHOWN.saturating_sub(shown) };
    let more_rows = (0..empty_rows).map(|k| {
        let number = sheet.next_row + k + 1;
        let h = sheet.row_h.max(16.0);
        row()
            .key(format!("office-grid-row-{number}"))
            .child(head(format!("office-grid-n-{number}"), NUMBERS_W, number.to_string()).h(h).sticky_left(0.0))
            .children(sheet.cols.iter().chain(&more_cols).enumerate().map(|(i, (_, w))| empty(format!("office-grid-c-{i}"), *w, h)))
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
                .child(heading)
                .children(rows)
                .children(more_rows)
                .children(sheet.cut.then(|| row().padding(10.0).child(cut_note(p)))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_lettered_as_a_sheet_letters_them() {
        assert_eq!([letters(0), letters(25), letters(26), letters(27), letters(701), letters(702)], ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn only_word_documents_and_workbooks_are_drawn_here() {
        assert_eq!((office("a.DOCX"), office("b.xlsx"), office("c.ods"), office("d.doc"), office("e.pptx")), (Some(Office::Document), Some(Office::Workbook), Some(Office::Workbook), None, None));
    }

    #[test]
    fn a_cells_text_takes_a_colour_that_reads_on_its_ground() {
        let dark = Look { ground: rgb([20, 20, 20]), line: rgb([60, 60, 60]), head: rgb([30, 30, 30]), head_ink: rgb([150, 150, 150]), ink: rgb([230, 230, 230]), dark: true };
        let black = Cell { color: Some([0, 0, 0]), ..Default::default() };
        assert_eq!(dark.cell(&black).1, rgb([230, 230, 230]), "black text on a dark ground takes the look's ink");
        let red = Cell { color: Some([255, 80, 80]), ..Default::default() };
        assert_eq!(dark.cell(&red).1, rgb([255, 80, 80]), "a colour that reads keeps itself");
        let light = Look { ground: rgb(PAPER), dark: false, ..dark };
        let yellow_fill = Cell { fill: Some([255, 230, 0]), ..Default::default() };
        assert_eq!(light.cell(&yellow_fill), (rgb([255, 230, 0]), rgb([33, 33, 33])), "light ink on a light fill turns dark");
    }

    #[test]
    fn empty_columns_fill_the_place_after_the_sheets_own() {
        let sheet = Sheet { cols: vec![("A".into(), 100.0), ("B".into(), 100.0)], next_col: 2, col_w: 64.0, ..Default::default() };
        let more = filling_cols(&sheet, NUMBERS_W + 200.0 + 130.0);
        assert_eq!(more, vec![("C".to_owned(), 64.0), ("D".to_owned(), 64.0), ("E".to_owned(), 64.0)]);
    }
}
