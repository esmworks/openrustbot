//! The text of a document's drawn pages, so it can be selected and copied as a document's program lets it be. A page is
//! drawn as a picture; its text is read beside it, each line with where it lies and where each of its letters begins
//! and ends, in the page's points from its top left. A selection runs from one place between letters to another, and
//! is shown as boxes over the letters it takes, laid exactly where they were drawn.

use std::collections::BTreeMap;
use std::sync::Arc;

/// A page's lines in reading order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub top: f32,
    pub bottom: f32,
    pub letters: Vec<Letter>,
}

/// One letter, or a cluster of them drawn as one, and where it begins and ends across the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letter {
    pub text: String,
    pub x0: f32,
    pub x1: f32,
}

/// A place between letters: on a page, on one of its lines, before its letter `at` (its length past the last).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Caret {
    pub page: usize,
    pub line: usize,
    pub at: usize,
}

impl Line {
    fn left(&self) -> f32 {
        self.letters.first().map_or(0.0, |l| l.x0)
    }

    fn right(&self) -> f32 {
        self.letters.last().map_or(0.0, |l| l.x1)
    }

    /// Where the place before letter `at` lies across the line.
    fn x(&self, at: usize) -> f32 {
        match self.letters.get(at) {
            Some(letter) => letter.x0,
            None => self.right(),
        }
    }
}

/// The place between letters nearest the point `x`, `y` on page `page`: on the line the point is on, or the nearest
/// one, before the first letter whose middle lies past it.
pub fn caret_at(text: &PageText, page: usize, x: f32, y: f32) -> Caret {
    let away = |l: &Line| {
        let down = if y < l.top { l.top - y } else { (y - l.bottom).max(0.0) };
        let across = if x < l.left() { l.left() - x } else { (x - l.right()).max(0.0) };
        // Lines side by side (a table's cells) are told apart across; lines above and below first by height.
        down * 1000.0 + across
    };
    let line = text.lines.iter().enumerate().min_by(|a, b| away(a.1).total_cmp(&away(b.1))).map_or(0, |(i, _)| i);
    let at = text.lines.get(line).map_or(0, |l| l.letters.iter().take_while(|c| (c.x0 + c.x1) / 2.0 < x).count());
    Caret { page, line, at }
}

/// Where a selection of the whole document ends: past the last line of its last page, read or not.
pub fn end_of(page: usize) -> Caret {
    Caret { page, line: usize::MAX, at: usize::MAX }
}

/// Which way a key moves a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

/// The place a key moves `c` to: a letter left or right, on to the line before or after at a line's ends, or the
/// line above or below at about the same place across. A page whose text isn't read stops it.
pub fn step(texts: &BTreeMap<usize, Arc<PageText>>, c: Caret, way: Step) -> Caret {
    let lines = |page: usize| texts.get(&page).map_or(0, |t| t.lines.len());
    let line = |c: Caret| texts.get(&c.page).and_then(|t| t.lines.get(c.line));
    let len = |c: Caret| line(c).map_or(0, |l| l.letters.len());
    // A place past the end, as the whole document's end is, is first the end of its page's last line.
    let c = match texts.get(&c.page) {
        Some(t) if c.line >= t.lines.len() => Caret { line: t.lines.len().saturating_sub(1), at: usize::MAX, ..c },
        _ => c,
    };
    let c = Caret { at: c.at.min(len(c)), ..c };
    let before = |c: Caret| match c.line.checked_sub(1) {
        Some(line) => Some(Caret { line, ..c }),
        None => c.page.checked_sub(1).filter(|&p| lines(p) > 0).map(|page| Caret { page, line: lines(page) - 1, at: 0 }),
    };
    let after = |c: Caret| {
        if c.line + 1 < lines(c.page) {
            Some(Caret { line: c.line + 1, at: 0, ..c })
        } else {
            Some(Caret { page: c.page + 1, line: 0, at: 0 }).filter(|n| lines(n.page) > 0)
        }
    };
    let across = |to: Caret| {
        let x = line(c).map_or(0.0, |l| l.x(c.at));
        let at = line(to).map_or(0, |l| l.letters.iter().take_while(|k| (k.x0 + k.x1) / 2.0 < x).count());
        Caret { at, ..to }
    };
    match way {
        Step::Left if c.at > 0 => Caret { at: c.at - 1, ..c },
        Step::Left => before(c).map_or(c, |b| Caret { at: len(b), ..b }),
        Step::Right if c.at < len(c) => Caret { at: c.at + 1, ..c },
        Step::Right => after(c).unwrap_or(c),
        Step::Up => before(c).map_or(Caret { at: 0, ..c }, across),
        Step::Down => after(c).map_or(Caret { at: len(c), ..c }, across),
    }
}

/// The word around a place: the letters on either side up to a space.
pub fn word_at(text: &PageText, c: Caret) -> (Caret, Caret) {
    let Some(line) = text.lines.get(c.line) else { return (c, c) };
    let blank = |i: usize| line.letters.get(i).is_none_or(|l| l.text.trim().is_empty());
    let mut from = c.at.min(line.letters.len());
    while from > 0 && !blank(from - 1) {
        from -= 1;
    }
    let mut to = c.at;
    while to < line.letters.len() && !blank(to) {
        to += 1;
    }
    (Caret { at: from, ..c }, Caret { at: to, ..c })
}

/// The whole line a place is on.
pub fn line_at(text: &PageText, c: Caret) -> (Caret, Caret) {
    let len = text.lines.get(c.line).map_or(0, |l| l.letters.len());
    (Caret { at: 0, ..c }, Caret { at: len, ..c })
}

/// The boxes, in page points as `[left, top, right, bottom]`, that show the part of a selection on page `page`.
pub fn boxes(text: &PageText, page: usize, a: Caret, b: Caret) -> Vec<[f32; 4]> {
    let (from, to) = if a <= b { (a, b) } else { (b, a) };
    if page < from.page || page > to.page || from == to {
        return Vec::new();
    }
    text.lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let start = if page == from.page && i < from.line { return None } else if page == from.page && i == from.line { from.at } else { 0 };
            let end = if page == to.page && i > to.line { return None } else if page == to.page && i == to.line { to.at } else { line.letters.len() };
            (end > start).then(|| [line.x(start), line.top, line.x(end), line.bottom])
        })
        .collect()
}

/// The text a selection takes, its lines one under another and lines side by side (a table's cells) parted by a tab,
/// so a table pasted into a sheet keeps its columns.
pub fn selected(texts: &BTreeMap<usize, Arc<PageText>>, a: Caret, b: Caret) -> String {
    let (from, to) = if a <= b { (a, b) } else { (b, a) };
    let mut out = String::new();
    let mut last_line: Option<&Line> = None;
    for (&page, text) in texts.range(from.page..=to.page) {
        for (i, line) in text.lines.iter().enumerate() {
            let here = Caret { page, line: i, at: 0 };
            let first = Caret { at: 0, ..from };
            let last = Caret { at: 0, ..to };
            if here < first || here > last {
                continue;
            }
            let start = if here == first { from.at } else { 0 };
            let end = if here == last { to.at } else { line.letters.len() };
            if let Some(before) = last_line.replace(line) {
                out.push(if line.top < before.bottom - 1.0 && line.bottom > before.top + 1.0 { '\t' } else { '\n' });
            }
            let taken = line.letters.get(start..end.max(start)).unwrap_or_default();
            let words: Vec<&str> = taken.iter().map(|l| l.text.as_str()).collect();
            // A PDF's and a recognized page's letters lie left to right and are put in reading order here; a Word
            // page's are in the order they were typed already.
            if taken.windows(2).all(|w| w.first().map(|a| a.x0) <= w.get(1).map(|b| b.x0)) {
                out.extend(read_order(words));
            } else {
                out.extend(words);
            }
        }
    }
    out
}

/// Whether a letter is of a script written from right to left: Hebrew, Arabic and those after them. Arabic's own
/// digits are numbers, written from left to right as any others.
fn right_to_left(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF) && !matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9))
}

/// Whether a letter reads one way or the other on its own: a letter or a digit, not a space or a sign between words.
fn strong(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// A line's letters, given as they lie from left to right, in the order they are read. A line mostly of a script
/// written from right to left is read from its right end, but the words of another script and the numbers in it from
/// their left, as they are written. A line mostly of the others, with words of a right to left script in it, the same
/// way round.
fn read_order(letters: Vec<&str>) -> Vec<&str> {
    let rtl = letters.iter().filter(|l| right_to_left(l)).count();
    if rtl == 0 {
        return letters;
    }
    // Letters decide a line's way, not the numbers in it.
    let base_rtl = rtl * 2 > letters.iter().filter(|l| l.contains(char::is_alphabetic)).count();
    // The runs turned against the line's way: letters of the other way, and what lies between two of them.
    let other = |l: &str| if base_rtl { strong(l) && !right_to_left(l) } else { right_to_left(l) };
    let mut out = letters;
    let mut i = 0;
    while i < out.len() {
        if !out.get(i).is_some_and(|l| other(l)) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        let mut last = i;
        while end < out.len() {
            let l = out.get(end).copied().unwrap_or_default();
            if other(l) {
                last = end;
            } else if strong(l) {
                break;
            }
            end += 1;
        }
        if let Some(run) = out.get_mut(i..=last) {
            run.reverse();
        }
        i = last + 1;
    }
    if base_rtl {
        out.reverse();
    }
    out
}

/// A letter as a PDF draws it: its text, where it begins and ends across, its baseline and its size.
struct Drawn {
    text: String,
    x0: f32,
    x1: f32,
    base: f32,
    size: f32,
}

/// Letters into lines: those on one baseline make a line, read from left to right, a space put where a gap between two
/// is as wide as one, since a PDF often moves to the next word rather than drawing a space.
fn into_lines(mut drawn: Vec<Drawn>) -> PageText {
    drawn.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut rows: Vec<Vec<Drawn>> = Vec::new();
    for d in drawn {
        match rows.last_mut() {
            Some(row) if row.first().is_some_and(|f| (d.base - f.base).abs() < f.size.min(d.size) * 0.5) => row.push(d),
            _ => rows.push(vec![d]),
        }
    }
    let lines = rows
        .into_iter()
        .filter_map(|mut row| {
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            let (base, size) = (row.first()?.base, row.iter().map(|d| d.size).fold(0.0, f32::max));
            let mut letters: Vec<Letter> = Vec::with_capacity(row.len());
            for d in row {
                if let Some(last) = letters.last()
                    && d.x0 - last.x1 > d.size * 0.2
                    && !last.text.ends_with(char::is_whitespace)
                    && !d.text.starts_with(char::is_whitespace)
                {
                    // A wide gap parts a table's columns.
                    let gap = if d.x0 - last.x1 > d.size * 1.5 { "\t" } else { " " };
                    letters.push(Letter { text: gap.into(), x0: last.x1, x1: d.x0 });
                }
                letters.push(Letter { text: d.text, x0: d.x0, x1: d.x1 });
            }
            Some(Line { top: base - size * 0.85, bottom: base + size * 0.25, letters })
        })
        .collect();
    PageText { lines }
}

/// The text of a PDF's page, with the letters a scanned page keeps unseen over its picture, and whether it draws a
/// picture: a page with no text that does may be a picture of its letters.
pub fn pdf_page(page: &hayro::hayro_syntax::page::Page<'_>) -> (PageText, bool) {
    use hayro::hayro_interpret::{Context, InterpreterCache, InterpreterSettings, TransformExt, interpret_page};
    let (w, h) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        hayro::kurbo::Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut reader = Reader::default();
    interpret_page(page, &mut context, &mut reader);
    (into_lines(reader.letters), reader.pictures)
}

/// What reads a PDF's page: it keeps where each letter is drawn and whether a picture is, and draws nothing.
#[derive(Default)]
struct Reader {
    letters: Vec<Drawn>,
    pictures: bool,
}

impl<'a> hayro::hayro_interpret::Device<'a> for Reader {
    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &hayro::hayro_interpret::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hayro::hayro_interpret::SoftMask<'a>>, _: hayro::hayro_interpret::BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: hayro::hayro_interpret::Image<'a, '_>, _: hayro::hayro_interpret::ImageDrawProps<'a>) {
        self.pictures = true;
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(
        &mut self,
        run: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>,
        props: hayro::hayro_interpret::DrawProps<'a>,
        _: &hayro::hayro_interpret::DrawMode,
    ) {
        use hayro::hayro_interpret::font::Glyph;
        use hayro::hayro_interpret::hayro_cmap::BfString;
        use hayro::kurbo::Point;
        for glyph in run.glyphs() {
            let Some(text) = glyph.as_unicode() else { continue };
            let text = match text {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            // An outline's glyph space is a thousand units to the letter's size.
            let advance = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width(),
                Glyph::Type3(_) => None,
            }
            .unwrap_or(500.0);
            let place = props.transform * glyph.transform();
            let (start, end, up) = (place * Point::ZERO, place * Point::new(f64::from(advance), 0.0), place * Point::new(0.0, 1000.0));
            // Only letters set upright are read; a turned line has no place across the page.
            if (end.y - start.y).abs() > (end.x - start.x).abs() * 0.2 {
                continue;
            }
            let size = (up - start).hypot() as f32;
            if size <= 0.0 || !size.is_finite() {
                continue;
            }
            self.letters.push(Drawn { text, x0: start.x.min(end.x) as f32, x1: start.x.max(end.x) as f32, base: start.y as f32, size });
        }
    }
}

/// The text of a Word document's page: its body, header and footer, line by line as they were laid out.
pub fn word_page(doc: &wordcraft_doc::Document, page: &wordcraft_layout::Page) -> PageText {
    use wordcraft_doc::StoryRef;
    // The header first and the footer last, as they lie on the page: a selection runs in the lines' order.
    let stories = [page.header_story.map(StoryRef::Part), Some(StoryRef::Body), page.footer_story.map(StoryRef::Part)];
    let mut lines = Vec::new();
    for story in stories.into_iter().flatten() {
        for hit in wordcraft_layout::hit::page_lines(page, story) {
            let (Some(para), Some(line)) = (doc.para(story, hit.path), hit.para.lines.get(hit.li)) else { continue };
            let letters: Vec<Letter> = (line.c0..line.c1)
                .filter_map(|k| {
                    let cluster = hit.para.clusters.get(k)?;
                    let text: String = para.text.get(cluster.start..cluster.end)?.chars().filter(|&c| c != wordcraft_doc::para::OBJ).collect();
                    if text.is_empty() {
                        return None;
                    }
                    let (x0, x1) = (hit.para.x_of(hit.li, cluster.start)?, hit.para.x_of(hit.li, cluster.end)?);
                    Some(Letter { text, x0: hit.x + x0.min(x1), x1: hit.x + x0.max(x1) })
                })
                .collect();
            if !letters.is_empty() {
                lines.push(Line { top: hit.top, bottom: hit.bottom, letters });
            }
        }
    }
    PageText { lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(top: f32, words: &str, left: f32) -> Line {
        let letters = words.chars().enumerate().map(|(i, c)| Letter { text: c.to_string(), x0: left + i as f32 * 10.0, x1: left + (i + 1) as f32 * 10.0 }).collect();
        Line { top, bottom: top + 12.0, letters }
    }

    fn page() -> PageText {
        PageText { lines: vec![line(10.0, "Aralik Raporu", 50.0), line(30.0, "Bu ay arttı", 50.0)] }
    }

    #[test]
    fn a_point_finds_the_place_between_letters_nearest_it() {
        let text = page();
        assert_eq!(caret_at(&text, 0, 74.0, 15.0), Caret { page: 0, line: 0, at: 2 }, "past the middle of the second letter");
        assert_eq!(caret_at(&text, 0, 10.0, 35.0), Caret { page: 0, line: 1, at: 0 }, "left of a line, at its start");
        assert_eq!(caret_at(&text, 0, 900.0, 500.0), Caret { page: 0, line: 1, at: 11 }, "below all, at the last line's end");
        let cells = PageText { lines: vec![line(10.0, "Ay", 50.0), line(10.0, "Tutar", 300.0)] };
        assert_eq!(caret_at(&cells, 0, 305.0, 15.0).line, 1, "of two lines side by side, the one across from the point");
    }

    #[test]
    fn a_selection_shows_as_boxes_over_its_letters_and_copies_its_text() {
        let text = page();
        let (a, b) = (Caret { page: 0, line: 0, at: 7 }, Caret { page: 0, line: 1, at: 2 });
        assert_eq!(boxes(&text, 0, b, a), vec![[120.0, 10.0, 180.0, 22.0], [50.0, 30.0, 70.0, 42.0]], "either way round");
        let texts = BTreeMap::from([(0, Arc::new(text.clone())), (1, Arc::new(page()))]);
        assert_eq!(selected(&texts, a, b), "Raporu\nBu");
        let across = selected(&texts, Caret { page: 0, line: 1, at: 3 }, Caret { page: 1, line: 0, at: 6 });
        assert_eq!(across, "ay arttı\nAralik", "a selection runs on from one page to the next");
        let cells = BTreeMap::from([(0, Arc::new(PageText { lines: vec![line(10.0, "Ay", 50.0), line(10.0, "Tutar", 300.0), line(30.0, "Kasım", 50.0)] }))]);
        assert_eq!(selected(&cells, Caret::default(), Caret { line: 2, at: 5, ..Caret::default() }), "Ay\tTutar\nKasım");
        assert!(boxes(&text, 2, a, b).is_empty());
    }

    #[test]
    fn keys_move_a_place_by_letters_and_lines_and_on_across_pages() {
        let texts = BTreeMap::from([(0, Arc::new(page())), (1, Arc::new(page()))]);
        let at = |page, line, at| Caret { page, line, at };
        assert_eq!(step(&texts, at(0, 0, 3), Step::Right), at(0, 0, 4));
        assert_eq!(step(&texts, at(0, 0, 13), Step::Right), at(0, 1, 0), "past a line's end, the next line's start");
        assert_eq!(step(&texts, at(0, 1, 0), Step::Left), at(0, 0, 13));
        assert_eq!(step(&texts, at(0, 0, 4), Step::Down), at(0, 1, 4), "below, at the same place across");
        assert_eq!(step(&texts, at(0, 1, 4), Step::Down), at(1, 0, 4), "on into the next page");
        assert_eq!(step(&texts, at(1, 0, 2), Step::Up), at(0, 1, 2));
        assert_eq!(step(&texts, at(1, 1, 4), Step::Down), at(1, 1, 11), "below the last line, its end");
        assert_eq!(step(&texts, end_of(1), Step::Left), at(1, 1, 10), "from the document's end, a letter back");
    }

    #[test]
    fn the_whole_document_selected_shows_and_copies_every_line() {
        let texts = BTreeMap::from([(0, Arc::new(page())), (1, Arc::new(page()))]);
        let (a, b) = (Caret::default(), end_of(1));
        assert_eq!(selected(&texts, a, b), "Aralik Raporu\nBu ay arttı\nAralik Raporu\nBu ay arttı");
        assert_eq!(boxes(&page(), 1, a, b).len(), 2);
    }

    #[test]
    fn a_right_to_left_line_is_copied_in_the_order_it_is_read() {
        let order = |shown: &str| read_order(shown.split('|').collect()).concat();
        // שלום ("shalom") drawn left to right is םולש; the number in it keeps its own way.
        assert_eq!(order("ם|ו|ל|ש| |1|2|3"), "123 שלום");
        assert_eq!(order("ا|ب| |A|B| |ج"), "ج AB با");
        assert_eq!(order("a|b| |ב|א| |c"), "ab אב c", "a left to right line keeps its way round its Hebrew word");
        assert_eq!(order("A|r|a|l|ı|k"), "Aralık");
        assert_eq!(order("١|٢| |ب|ا"), "اب ١٢", "Arabic's digits keep their way");
        let typed = |words: &str, left: f32, step: f32| Line {
            top: 0.0,
            bottom: 12.0,
            letters: words.chars().enumerate().map(|(i, c)| Letter { text: c.to_string(), x0: left + i as f32 * step, x1: left + i as f32 * step + 10.0 }).collect(),
        };
        let texts = BTreeMap::from([(0, Arc::new(PageText { lines: vec![typed("שלום", 40.0, -10.0)] }))]);
        assert_eq!(selected(&texts, Caret::default(), Caret { at: 4, ..Caret::default() }), "שלום", "a Word line, in the order it was typed, stays so");
    }

    #[test]
    fn a_double_press_takes_a_word_and_a_triple_one_the_line() {
        let text = page();
        let c = Caret { page: 0, line: 0, at: 9 };
        assert_eq!(word_at(&text, c), (Caret { at: 7, ..c }, Caret { at: 13, ..c }));
        assert_eq!(line_at(&text, c), (Caret { at: 0, ..c }, Caret { at: 13, ..c }));
    }

    #[test]
    fn letters_drawn_on_one_baseline_make_a_line_with_spaces_where_words_part() {
        let d = |text: &str, x0: f32, base: f32| Drawn { text: text.into(), x0, x1: x0 + 6.0, base, size: 10.0 };
        let text = into_lines(vec![d("b", 6.0, 100.0), d("x", 0.0, 120.0), d("a", 0.0, 100.3), d("c", 20.0, 100.0), d("d", 60.0, 100.0)]);
        let words: Vec<String> = text.lines.iter().map(|l| l.letters.iter().map(|c| c.text.as_str()).collect()).collect();
        assert_eq!(words, vec!["ab c\td", "x"], "a wide gap is a column's edge");
    }
}

/// Reads the files `OFFICE_TEXT_FILES` names (separated by `:`) and prints their first pages' lines, to compare with
/// the drawn pages.
#[cfg(test)]
#[test]
#[ignore]
fn office_text_of_real_files() {
    for path in std::env::var("OFFICE_TEXT_FILES").unwrap_or_default().split(':').filter(|p| !p.is_empty()) {
        let bytes = std::fs::read(path).unwrap_or_default();
        let book = if path.ends_with(".pdf") { crate::office_pages::pdf(bytes) } else { crate::office_pages::word(&bytes) };
        let Ok(book) = book else { continue };
        let began = std::time::Instant::now();
        let text = book.read_page(0);
        println!("== {path} ({:?})", began.elapsed());
        for line in text.lines.iter().take(40) {
            let words: String = line.letters.iter().map(|l| l.text.as_str()).collect();
            let (l, r) = (line.letters.first().map_or(0.0, |c| c.x0), line.letters.last().map_or(0.0, |c| c.x1));
            println!("{:6.1}-{:6.1} x {:6.1}-{:6.1}  {words}", line.top, line.bottom, l, r);
        }
    }
}
