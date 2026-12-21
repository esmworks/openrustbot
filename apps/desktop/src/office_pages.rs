//! A document's pages drawn as paper: a Word document laid out as Word prints it, or a PDF. A page is drawn when it
//! comes in sight, a few at a time on threads of their own, and only the pages in sight and beside them are kept: a
//! long document drawn whole would hold hundreds of megabytes of pixels.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rune::{El, SurfaceFit, col};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::Loaded;
use crate::office_text::{Caret, PageText, Step};
use crate::text::t;

/// The most pages laid out in the place; a longer document says it goes on.
const PAGES_MAX: usize = 500;
/// Room around and between the pages shown at a size of their own; fitted to the place, they fill it from edge to
/// edge with a thin seam between.
const GAP: f32 = 16.0;
const SEAM: f32 = 6.0;
/// Pages drawn at once, and the most the pages drawn may hold: those in sight are always kept, the nearest beside
/// them while they fit, so scrolling back shows them at once.
const DRAWING_MAX: usize = 3;
const KEPT_BYTES: usize = 80 * 1024 * 1024;
/// The longest side a page is drawn to, in pixels: some 60 MB for an A4 page, shown at three times its size.
const SIDE_MAX: f32 = 4000.0;
/// Fewer letters than this on a page that draws a picture, and its letters are taken to be in the picture.
const SCANNED_LETTERS: usize = 40;
/// The sizes the pages are shown at: the place's width, or a share of their printed size.
const PERCENTS: [u16; 7] = [50, 75, 100, 125, 150, 200, 300];

/// What draws a document's pages: each page's size in points, known at once, and the page drawn, and its text read,
/// when asked. A page read with no text, that draws a picture, may be a picture of its letters: those are recognized
/// apart, as that takes longer than drawing it.
pub struct Book {
    sizes: Vec<(f32, f32)>,
    cut: bool,
    draw: Box<dyn Fn(usize, f32) -> Option<rune::Pixels> + Send + Sync>,
    read: Box<dyn Fn(usize) -> (PageText, bool) + Send + Sync>,
    recognize: Box<dyn Fn(usize) -> PageText + Send + Sync>,
}

#[cfg(test)]
impl Book {
    pub fn read_page(&self, i: usize) -> PageText {
        let (text, pictured) = (self.read)(i);
        if pictured { (self.recognize)(i) } else { text }
    }
}

impl std::fmt::Debug for Book {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Book({} pages)", self.sizes.len())
    }
}

/// A Word document, laid out into its pages.
pub fn word(bytes: &[u8]) -> anyhow::Result<Book> {
    anyhow::ensure!(!wordcraft_docx::is_encrypted(bytes), "the document is locked with a password");
    let doc = wordcraft_docx::read(bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
    let options = wordcraft_layout::LayoutOptions { output_page_refs: true, ..Default::default() };
    let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &options);
    anyhow::ensure!(!laid.pages.is_empty(), "the document has no pages");
    // Headers and footers at full strength, as printed; an editor dims them.
    let mut look = wordcraft_render::RenderOptions::default();
    look.display.dim_header = false;
    let sizes = laid.pages.iter().take(PAGES_MAX).map(|page| (page.w, page.h)).collect();
    let cut = laid.pages.len() > PAGES_MAX;
    let (doc, laid) = (Arc::new(doc), Arc::new(laid));
    let (read_doc, read_laid) = (doc.clone(), laid.clone());
    Ok(Book {
        sizes,
        cut,
        draw: Box::new(move |i, scale| {
            let page = laid.pages.get(i)?;
            let drawn = wordcraft_render::render_page(&doc, page, scale, &look);
            Some(rune::Pixels::from_rgba(drawn.width, drawn.height, drawn.to_straight()))
        }),
        read: Box::new(move |i| (read_laid.pages.get(i).map(|page| crate::office_text::word_page(&read_doc, page)).unwrap_or_default(), false)),
        recognize: Box::new(|_| PageText::default()),
    })
}

/// A PDF; one locked with a password, or that can't be read, is left to the system's viewer.
pub fn pdf(bytes: Vec<u8>) -> anyhow::Result<Book> {
    use hayro::hayro_syntax::Pdf;
    let pdf = Pdf::new(bytes).map_err(|e| anyhow::anyhow!("the PDF can't be read: {e:?}"))?;
    let all = pdf.pages().len();
    anyhow::ensure!(all > 0, "the PDF has no pages");
    let sizes = pdf.pages().iter().take(PAGES_MAX).map(|page| page.render_dimensions()).collect();
    let pdf = Arc::new(pdf);
    let (read_pdf, scanned_pdf) = (pdf.clone(), pdf.clone());
    Ok(Book {
        sizes,
        cut: all > PAGES_MAX,
        draw: Box::new(move |i, scale| {
            let (w, h, rgba) = render_pdf_page(pdf.pages().get(i)?, scale);
            Some(rune::Pixels::from_rgba(w, h, rgba))
        }),
        read: Box::new(move |i| {
            let (text, pictured) = read_pdf.pages().get(i).map(crate::office_text::pdf_page).unwrap_or_default();
            // A scanner may stamp a page's number or a line of its own in text over the picture; the page's letters are
            // still in the picture, and recognized whole, that stamp with them.
            let scanned = pictured && text.lines.iter().map(|l| l.letters.len()).sum::<usize>() < SCANNED_LETTERS;
            (text, scanned)
        }),
        recognize: Box::new(move |i| crate::office_ocr::read_pdf_page(scanned_pdf.data().as_ref(), i)),
    })
}

/// A PDF's page drawn at `scale` pixels a point on white: its width, height and pixels.
pub(crate) fn render_pdf_page(page: &hayro::hayro_syntax::page::Page<'_>, scale: f32) -> (u32, u32, Vec<u8>) {
    let look = hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
    let settings = hayro::hayro_interpret::InterpreterSettings::default();
    let drawn = hayro::render(page, &hayro::RenderCache::new(), &settings, &hayro::RenderSettings::default(), &look);
    // On a white ground every pixel is whole, so its premultiplied colour is its colour.
    (u32::from(drawn.width()), u32::from(drawn.height()), drawn.data_as_u8_slice().to_vec())
}

/// How large the pages are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// As wide as the place.
    Fit,
    /// A share of the printed size, a point being a 72nd of an inch.
    Percent(u16),
}

impl Zoom {
    fn label(self) -> String {
        match self {
            Zoom::Fit => t!("preview_fit").to_owned(),
            Zoom::Percent(n) => t!("preview_percent", n = n),
        }
    }
}

/// A document shown: its pages, those drawn and being drawn, those in sight, the text of those drawn, what of it is
/// selected, and the size they are shown at.
#[derive(Clone)]
pub struct Pages {
    book: Arc<Book>,
    drawn: BTreeMap<usize, (f32, rune::Pixels)>,
    drawing: BTreeSet<usize>,
    seen: BTreeSet<usize>,
    texts: BTreeMap<usize, Arc<PageText>>,
    /// Where a selection was begun, and where it runs to.
    picked: Option<(Caret, Caret)>,
    /// What the press that began it took: a place, a word or a line.
    began: (Caret, Caret),
    /// A selection's text read in full off the window's thread, for the clipboard at the next frame.
    to_copy: Option<String>,
    /// Pages that are pictures of their letters, waiting to be recognized, and the one being recognized: one at a time,
    /// those in sight first, as each takes a program of its own.
    to_recognize: BTreeSet<usize>,
    recognizing: Option<usize>,
    pub zoom: Zoom,
    pub zoom_open: bool,
}

impl Pages {
    pub fn new(book: Book) -> Pages {
        Pages {
            book: Arc::new(book),
            drawn: BTreeMap::new(),
            drawing: BTreeSet::new(),
            seen: BTreeSet::new(),
            texts: BTreeMap::new(),
            picked: None,
            began: Default::default(),
            to_copy: None,
            to_recognize: BTreeSet::new(),
            recognizing: None,
            // A headless check may show them at a share of their printed size: `--zoom <percent>`.
            zoom: crate::arg("--zoom").and_then(|n| n.parse().ok()).map_or(Zoom::Fit, Zoom::Percent),
            zoom_open: false,
        }
    }

    fn gap(&self) -> f32 {
        if self.zoom == Zoom::Fit { SEAM } else { GAP }
    }

    /// A point given on page `i`, in its place on screen, as the page it is on and where on it, in that page's points:
    /// a drag running past a page's edge goes on into the next one.
    fn point_on(&self, i: usize, x: f32, y: f32, room: f32) -> (usize, f32, f32) {
        let shown_h = |k: usize| {
            let (w, h) = self.book.sizes.get(k).copied().unwrap_or((1.0, 1.0));
            self.shown_w(k, room) * h / w.max(1.0)
        };
        let (mut k, mut y) = (i, y);
        while y < 0.0 && k > 0 {
            k -= 1;
            y += shown_h(k) + self.gap();
        }
        while y > shown_h(k) && k + 1 < self.book.sizes.len() {
            y -= shown_h(k) + self.gap();
            k += 1;
        }
        let x = x + (self.shown_w(i, room) - self.shown_w(k, room)) / 2.0;
        let points = self.book.sizes.get(k).map_or(1.0, |s| s.0.max(1.0)) / self.shown_w(k, room).max(1.0);
        (k, x * points, y * points)
    }

    /// For a headless check, `--select <words>` selects the first place on the pages read where a line has them.
    fn select_asked(&mut self) {
        let Some(words) = crate::arg("--select").filter(|_| self.picked.is_none()) else { return };
        for (&page, text) in &self.texts {
            for (line, l) in text.lines.iter().enumerate() {
                for at in 0..l.letters.len() {
                    let (mut taken, mut end) = (String::new(), at);
                    for letter in l.letters.get(at..).unwrap_or_default() {
                        if taken.len() >= words.len() {
                            break;
                        }
                        taken.push_str(&letter.text);
                        end += 1;
                    }
                    if taken == words {
                        self.picked = Some((Caret { page, line, at }, Caret { page, line, at: end }));
                        return;
                    }
                }
            }
        }
    }

    /// The text selected, its lines one under another.
    fn selected(&self) -> Option<String> {
        let (a, b) = self.picked?;
        Some(crate::office_text::selected(&self.texts, a, b)).filter(|t| !t.is_empty())
    }

    /// The room left around the pages.
    fn margin(&self) -> f32 {
        if self.zoom == Zoom::Fit { 0.0 } else { GAP }
    }

    /// Page `i`'s width on screen, in a place `room` wide.
    fn shown_w(&self, i: usize, room: f32) -> f32 {
        let w = self.book.sizes.get(i).map_or(1.0, |s| s.0.max(1.0));
        match self.zoom {
            Zoom::Fit => room.max(120.0),
            Zoom::Percent(n) => w * 96.0 / 72.0 * f32::from(n) / 100.0,
        }
    }

    /// How sharp page `i` is drawn: two pixels for each point it shows at, for a sharp screen, in quarter steps so a
    /// place widened a little doesn't draw it again.
    fn scale_for(&self, i: usize, room: f32) -> f32 {
        let (w, h) = self.book.sizes.get(i).copied().unwrap_or((1.0, 1.0));
        let wanted = (self.shown_w(i, room) / w.max(1.0) * 2.0 * 4.0).ceil() / 4.0;
        wanted.clamp(1.0, SIDE_MAX / w.max(h).max(1.0))
    }

    /// The pages in sight that want drawing, first those not drawn at all, up to what may be drawn at once.
    fn wanted(&self, room: f32) -> Vec<(usize, f32)> {
        let free = DRAWING_MAX.saturating_sub(self.drawing.len());
        let mut want: Vec<(usize, f32, bool)> = self
            .seen
            .iter()
            .filter(|i| !self.drawing.contains(i))
            .filter_map(|&i| {
                let scale = self.scale_for(i, room);
                match self.drawn.get(&i) {
                    Some((had, _)) if *had >= scale - 0.01 => None,
                    had => Some((i, scale, had.is_some())),
                }
            })
            .collect();
        want.sort_by_key(|(i, _, had)| (*had, *i));
        want.into_iter().take(free).map(|(i, scale, _)| (i, scale)).collect()
    }

    pub fn any_drawn(&self) -> bool {
        !self.drawn.is_empty()
    }

    /// The bytes page `i` holds drawn at `scale`.
    fn bytes(&self, i: usize, scale: f32) -> usize {
        let (w, h) = self.book.sizes.get(i).copied().unwrap_or((1.0, 1.0));
        ((w * scale).ceil() * (h * scale).ceil()) as usize * 4
    }

    /// Lets go of the drawn pages farthest from those in sight, past what may be kept.
    fn forget_far(&mut self) {
        let (first, last) = (self.seen.first().copied().unwrap_or(0), self.seen.last().copied().unwrap_or(0));
        let away = |i: usize| if i < first { first - i } else { i.saturating_sub(last) };
        let mut near: Vec<(usize, usize)> = self.drawn.iter().map(|(&i, (scale, _))| (i, self.bytes(i, *scale))).collect();
        near.sort_by_key(|&(i, _)| (!self.seen.contains(&i), away(i), i));
        let mut held = 0;
        let kept: BTreeSet<usize> = near
            .into_iter()
            .take_while(|&(i, bytes)| {
                held += bytes;
                self.seen.contains(&i) || held <= KEPT_BYTES
            })
            .map(|(i, _)| i)
            .collect();
        self.drawn.retain(|i, _| kept.contains(i));
        // The text of a page let go goes with it, unless a selection takes it.
        let (from, to) = self.picked.map_or((usize::MAX, 0), |(a, b)| (a.page.min(b.page), a.page.max(b.page)));
        self.texts.retain(|i, _| kept.contains(i) || (from..=to).contains(i));
        self.to_recognize.retain(|i| self.texts.contains_key(i));
    }
}

impl Host {
    fn pages_mut(&mut self) -> Option<&mut Pages> {
        match self.preview.as_mut().and_then(|f| f.drawn.as_mut()) {
            Some(crate::office_view::Drawn::Pages(pages)) => Some(pages),
            _ => None,
        }
    }

    /// The width the pages are laid in: the file's place, less the room around them.
    fn pages_room(&self) -> f32 {
        let margin = match &self.preview.as_ref().and_then(|f| f.drawn.as_ref()) {
            Some(crate::office_view::Drawn::Pages(pages)) => pages.margin(),
            _ => GAP,
        };
        crate::file_preview::place_w(self) - 2.0 * margin
    }

    /// Recognizes the letters of a page that is a picture of them, off the window's thread, once it is shown.
    fn recognize_next(&mut self) {
        let Some(pages) = self.pages_mut().filter(|p| p.recognizing.is_none()) else { return };
        let Some(page) = pages.to_recognize.iter().copied().find(|i| pages.seen.contains(i)) else { return };
        pages.to_recognize.remove(&page);
        pages.recognizing = Some(page);
        let book = pages.book.clone();
        self.job(async move {
            let from = book.clone();
            let text = tokio::task::spawn_blocking(move || (from.recognize)(page)).await.unwrap_or_default();
            Ok(Loaded::FilePreview(crate::file_preview::Arrived::Recognized { book, page, text }))
        });
    }

    /// A page's letters recognized, kept if its document is still shown.
    pub(crate) fn page_recognized(&mut self, book: &Arc<Book>, page: usize, text: PageText) {
        let Some(pages) = self.pages_mut().filter(|p| Arc::ptr_eq(&p.book, book)) else { return };
        pages.recognizing = None;
        if let Some(kept) = pages.texts.get_mut(&page) {
            *kept = Arc::new(text);
            pages.select_asked();
        }
        self.version += 1;
        self.recognize_next();
    }

    /// Draws the pages in sight that want it, off the window's thread.
    fn draw_seen(&mut self) {
        let room = self.pages_room();
        let Some(pages) = self.pages_mut() else { return };
        let wanted = pages.wanted(room);
        let book = pages.book.clone();
        for (i, scale) in wanted {
            let mut read = false;
            if let Some(pages) = self.pages_mut() {
                pages.drawing.insert(i);
                read = !pages.texts.contains_key(&i);
            }
            let book = book.clone();
            self.job(async move {
                let from = book.clone();
                let done = tokio::task::spawn_blocking(move || ((from.draw)(i, scale), read.then(|| (from.read)(i)))).await.ok();
                let (pixels, text) = done.unwrap_or_default();
                Ok(Loaded::FilePreview(crate::file_preview::Arrived::Page { book, page: i, scale, pixels, text }))
            });
        }
    }

    fn page_seen(&mut self, i: usize, on: bool) {
        let Some(pages) = self.pages_mut() else { return };
        if on {
            pages.seen.insert(i);
        } else {
            pages.seen.remove(&i);
        }
        self.draw_seen();
        self.recognize_next();
    }

    /// A page drawn, kept if its document is still shown.
    pub(crate) fn page_drawn(&mut self, book: &Arc<Book>, page: usize, scale: f32, pixels: Option<rune::Pixels>, text: Option<(PageText, bool)>) {
        let Some(pages) = self.pages_mut().filter(|p| Arc::ptr_eq(&p.book, book)) else { return };
        pages.drawing.remove(&page);
        if let Some((text, scanned)) = text {
            pages.texts.insert(page, Arc::new(text));
            pages.select_asked();
            if scanned {
                pages.to_recognize.insert(page);
                self.recognize_next();
            }
        }
        let Some(pages) = self.pages_mut() else { return };
        // One that could not be drawn stays blank paper rather than being asked for again and again.
        let pixels = pixels.unwrap_or_else(|| rune::Pixels::from_rgba(1, 1, vec![255; 4]));
        pages.drawn.insert(page, (scale, pixels));
        pages.forget_far();
        self.version += 1;
        self.draw_seen();
    }

    /// A press or drag on page `i` selects its text: from where it began to where it is, by words after a double press
    /// and by lines after a triple one.
    fn select_on(&mut self, i: usize, d: &rune::Drag) {
        let room = self.pages_room();
        let Some(pages) = self.pages_mut() else { return };
        let (page, x, y) = pages.point_on(i, d.x, d.y, room);
        let Some(text) = pages.texts.get(&page).cloned() else { return };
        let at = crate::office_text::caret_at(&text, page, x, y);
        let words = |c| match d.clicks {
            2 => crate::office_text::word_at(&text, c),
            n if n >= 3 => crate::office_text::line_at(&text, c),
            _ => (c, c),
        };
        match d.phase {
            rune::Phase::Down => {
                pages.began = words(at);
                pages.picked = Some(pages.began);
            }
            rune::Phase::Move => {
                // By words or lines, the selection keeps the whole of the one it began in, and takes whole ones on.
                let ((first, last), (start, end)) = (pages.began, words(at));
                pages.picked = Some(if at < first { (last, start) } else { (first, end) });
            }
            rune::Phase::Up => {}
        }
        self.version += 1;
    }

    /// The pages' keys while they have focus: ⌘A selects the whole document, ⇧ and an arrow moves the selection's end
    /// a letter or a line, Escape lets it go, and ⌘C copies it.
    fn pages_key(&mut self, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
        use rune::Key;
        let Some(pages) = self.pages_mut() else { return false };
        let way = match ev.key {
            Key::Left => Some(Step::Left),
            Key::Right => Some(Step::Right),
            Key::Up => Some(Step::Up),
            Key::Down => Some(Step::Down),
            _ => None,
        };
        match (&ev.key, way, pages.picked) {
            (Key::Command('a'), ..) if ev.mods.cmd => {
                let last = pages.book.sizes.len().saturating_sub(1);
                pages.picked = Some((Caret::default(), crate::office_text::end_of(last)));
            }
            // Text selected in the chat since is the one copied.
            (Key::Command('c'), ..) if ev.mods.cmd => return tx.text_selection().is_none() && self.copy_pages(tx),
            (_, Some(way), Some((from, to))) if ev.mods.shift && !ev.mods.cmd => {
                pages.picked = Some((from, crate::office_text::step(&pages.texts, to, way)));
            }
            (Key::Escape, _, Some(_)) => pages.picked = None,
            _ => return false,
        }
        self.version += 1;
        tx.instant();
        true
    }

    /// Copies the text selected: at once when its pages' text is read, else read off the window's thread first, the
    /// pages not drawn read only for it.
    fn copy_pages(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(pages) = self.pages_mut() else { return false };
        let Some((a, b)) = pages.picked else { return false };
        let (from, to) = (a.page.min(b.page), a.page.max(b.page).min(pages.book.sizes.len().saturating_sub(1)));
        if (from..=to).all(|i| pages.texts.contains_key(&i)) {
            if let Some(words) = pages.selected() {
                tx.copy(words);
            }
            return true;
        }
        let (book, mut texts) = (pages.book.clone(), pages.texts.clone());
        self.job(async move {
            let from_book = book.clone();
            let words = tokio::task::spawn_blocking(move || {
                for i in from..=to {
                    texts.entry(i).or_insert_with(|| Arc::new((from_book.read)(i).0));
                }
                crate::office_text::selected(&texts, a, b)
            })
            .await
            .unwrap_or_default();
            Ok(Loaded::FilePreview(crate::file_preview::Arrived::Copy { book, words }))
        });
        true
    }

    /// A selection's text read in full, kept for the clipboard if its document is still shown.
    pub(crate) fn copy_read(&mut self, book: &Arc<Book>, words: String) {
        if let Some(pages) = self.pages_mut().filter(|p| Arc::ptr_eq(&p.book, book)) {
            pages.to_copy = Some(words).filter(|w| !w.is_empty());
        }
    }

    fn set_zoom(&mut self, zoom: Zoom) {
        let Some(pages) = self.pages_mut() else { return };
        pages.zoom = zoom;
        pages.zoom_open = false;
        self.version += 1;
        self.draw_seen();
    }
}

/// A selection's text read in full, for the clipboard.
pub fn to_copy(s: &mut Host) -> Option<String> {
    s.pages_mut()?.to_copy.take()
}

/// Whether a headless check's `--select` has its selection.
pub fn selection_shown(s: &Host) -> bool {
    crate::arg("--select").is_none()
        || matches!(s.preview.as_ref().and_then(|f| f.drawn.as_ref()), Some(crate::office_view::Drawn::Pages(p)) if p.picked.is_some())
}

/// The size the pages are shown at, for the file's bar.
pub fn zoom_tool(p: &Pal, pages: &Pages) -> El {
    let choices: Vec<Zoom> = std::iter::once(Zoom::Fit).chain(PERCENTS.iter().map(|&n| Zoom::Percent(n))).collect();
    let labels: Vec<String> = choices.iter().map(|z| z.label()).collect();
    let current = pages.zoom.label();
    let select = rune_kit::Select::new("office-zoom", &labels)
        .label(t!("preview_zoom"))
        .current(Some(current.as_str()))
        .appearance(rune_kit::SelectAppearance::Inline)
        .open(pages.zoom_open)
        .on_toggle(|s: &mut Host| {
            if let Some(pages) = s.pages_mut() {
                pages.zoom_open = !pages.zoom_open;
                s.version += 1;
            }
        })
        .on_close(|s: &mut Host| {
            if let Some(pages) = s.pages_mut() {
                pages.zoom_open = false;
                s.version += 1;
            }
        })
        .on_choose(move |s: &mut Host, chosen: &str, _tx: &mut rune::Tx| {
            if let Some(&zoom) = labels.iter().position(|l| l == chosen).and_then(|i| choices.get(i)) {
                s.set_zoom(zoom);
            }
        });
    crate::bot_form::mounted(p, select)
}

/// The pages, one under another on a grey ground as a document's program shows them, in a place `width` wide.
pub fn view(p: &Pal, pages: &Pages, width: f32) -> El {
    let margin = pages.margin();
    let room = width - 2.0 * margin;
    let paper = rune::Color::WHITE;
    // The system's accent, as other selected text is shown, but seen through: it lies over the drawn letters.
    let mark = rune::system_accent().accent(p.dark).alpha(0.3);
    // Keyed by the document, so another one's pages come on screen anew and say so.
    let key = format!("office-pages-{:x}", Arc::as_ptr(&pages.book) as usize);
    col()
        .key(key.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        // A drag selecting text past the place's edge scrolls on, and a press inside takes the keys.
        .scroll_drag_auto_scroll(rune::DragAutoScroll::default().edge_zone(32.0).on_pointer_drag(true))
        .focusable(true)
        .no_focus_ring()
        .on_key(|s: &mut Host, ev: &rune::KeyEvent, tx: &mut rune::Tx| s.pages_key(ev, tx))
        .fill(p.layer2)
        .child(
            col()
                .key("office-pages-list")
                .min_w(width)
                .padding(margin)
                .gap(pages.gap())
                .items_center()
                .children(pages.book.sizes.iter().enumerate().map(|(i, &(w, h))| {
                    let shown = pages.shown_w(i, room);
                    let mut page = rune::el()
                        .key(format!("office-page-{i}"))
                        .w(shown)
                        .h(shown * h / w.max(1.0))
                        .fill(paper)
                        .shadow(1.0, 6.0, rune::Color::BLACK.alpha(if p.dark { 0.5 } else { 0.12 }))
                        .on_visible(move |s: &mut Host, on, _tx: &mut rune::Tx| s.page_seen(i, on));
                    if let Some((_, pixels)) = pages.drawn.get(&i) {
                        page = page.pixels_fit(pixels, SurfaceFit::Fill);
                    }
                    let Some(text) = pages.texts.get(&i).filter(|t| !t.lines.is_empty()) else { return page };
                    let k = shown / w.max(1.0);
                    let boxes = pages.picked.map(|(a, b)| crate::office_text::boxes(text, i, a, b)).unwrap_or_default();
                    let key = key.clone();
                    page.cursor(rune::Cursor::Text)
                        .on_drag(move |s: &mut Host, d: &mut rune::Drag, tx: &mut rune::Tx| {
                            tx.instant();
                            // Text selected elsewhere goes, so one selection is shown and copied, and the keys are
                            // the pages'.
                            if d.phase == rune::Phase::Down {
                                tx.clear_text_selection();
                                tx.focus(key.clone(), false);
                            }
                            s.select_on(i, d);
                        })
                        .children(boxes.into_iter().map(|[l, t, r, b]| {
                            rune::el().pin(Some(l * k), Some(t * k), None, None).w((r - l) * k).h((b - t) * k).fill(mark).a11y_hidden()
                        }))
                }))
                .children(pages.book.cut.then(|| crate::office_view::cut_note(p))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(pages: usize) -> Pages {
        Pages::new(Book { sizes: vec![(600.0, 800.0); pages], cut: false, draw: Box::new(|_, _| None),
            read: Box::new(|_| (PageText::default(), false)),
            recognize: Box::new(|_| PageText::default()),
        })
    }

    #[test]
    fn a_drag_past_a_page_edge_goes_on_into_the_next_page() {
        let mut pages = book(3);
        // Fit in a place 300 wide: each page shows 300 by 400, half its points, with a seam between.
        assert_eq!(pages.point_on(1, 150.0, 200.0, 300.0), (1, 300.0, 400.0));
        assert_eq!(pages.point_on(1, 150.0, 410.0, 300.0), (2, 300.0, 8.0), "below the page, on the next");
        assert_eq!(pages.point_on(1, 150.0, -6.0 - 100.0, 300.0), (0, 300.0, 600.0), "above, on the one before");
        assert_eq!(pages.point_on(2, 0.0, 900.0, 300.0), (2, 0.0, 1800.0), "past the last page, still on it");
        pages.zoom = Zoom::Percent(100);
        assert_eq!(pages.point_on(0, 0.0, 0.0, 300.0).0, 0);
    }

    #[test]
    fn only_pages_in_sight_are_drawn_a_few_at_a_time_and_the_farthest_let_go() {
        let mut pages = book(40);
        pages.seen.extend(10..16);
        let wanted = pages.wanted(600.0);
        assert_eq!(wanted.iter().map(|w| w.0).collect::<Vec<_>>(), vec![10, 11, 12]);
        for i in 0..40 {
            pages.drawn.insert(i, (2.0, rune::Pixels::from_rgba(1, 1, vec![255; 4])));
        }
        // A page of 600 by 800 points at two pixels a point holds some 7.7 MB: ten of them fit in what is kept.
        pages.forget_far();
        assert_eq!(pages.drawn.keys().copied().collect::<Vec<_>>(), (8..18).collect::<Vec<_>>());
        pages.drawn.clear();
        pages.drawn.insert(13, (2.0, rune::Pixels::from_rgba(1, 1, vec![255; 4])));
        assert_eq!(pages.wanted(600.0).iter().map(|w| w.0).collect::<Vec<_>>(), vec![10, 11, 12]);
    }

    #[test]
    fn pages_in_sight_stay_however_large_they_are_drawn() {
        let mut pages = book(10);
        pages.zoom = Zoom::Percent(300);
        pages.seen.extend(2..4);
        for i in 0..6 {
            pages.drawn.insert(i, (5.0, rune::Pixels::from_rgba(1, 1, vec![255; 4])));
        }
        pages.forget_far();
        assert_eq!(pages.drawn.keys().copied().collect::<Vec<_>>(), vec![2, 3], "two pages at 48 MB each fill what is kept");
    }

    #[test]
    fn a_page_shown_larger_is_drawn_sharper_within_the_largest_side() {
        let mut pages = book(1);
        assert_eq!(pages.scale_for(0, 600.0), 2.0);
        pages.zoom = Zoom::Percent(300);
        assert_eq!(pages.scale_for(0, 600.0), SIDE_MAX / 800.0);
        pages.zoom = Zoom::Percent(50);
        assert_eq!(pages.scale_for(0, 600.0), 1.5);
    }
}
