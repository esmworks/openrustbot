//! The text of a page that is a picture of its letters, as a scanned PDF's pages are, read by the system's own text
//! recognition: on macOS, Vision's. Elsewhere such a page has no text to select.
//!
//! Vision keeps what it recognizes with, some 140 MB, for as long as its process runs, and the page drawn large enough
//! to read is some 16 MB more. So a page is drawn and recognized by this program started again for it alone
//! (`--recognize-page <page>`, the PDF on its input, the page's text on its output), and what that took goes when it
//! ends.

use crate::office_text::{Letter, Line, PageText};

/// The argument that starts this program to recognize one page and end.
pub const RECOGNIZE_PAGE: &str = "--recognize-page";

/// The pixels a page is drawn to for recognizing: about as many as a scanner's 300 dots an inch give an A4 page's
/// width.
#[cfg(target_os = "macos")]
const SIDE: f32 = 2400.0;

/// Recognizes the letters of page `page` of the PDF `pdf`.
#[cfg(target_os = "macos")]
pub fn read_pdf_page(pdf: &[u8], page: usize) -> PageText {
    // A test's program is its harness, which can't be started for a page: it recognizes in its own process.
    if cfg!(test) {
        return recognize(pdf, page).unwrap_or_default();
    }
    apart(pdf, page).unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
pub fn read_pdf_page(_pdf: &[u8], _page: usize) -> PageText {
    PageText::default()
}

/// Draws a PDF's page and recognizes its letters, here.
#[cfg(target_os = "macos")]
fn recognize(pdf: &[u8], page: usize) -> Option<PageText> {
    let pdf = hayro::hayro_syntax::Pdf::new(pdf.to_vec()).ok()?;
    let page = pdf.pages().get(page)?;
    let (pw, ph) = page.render_dimensions();
    let (w, h, rgba) = crate::office_pages::render_pdf_page(page, (SIDE / pw.max(ph).max(1.0)).clamp(1.0, 4.0));
    let png = png_of(&rgba, w, h)?;
    drop(rgba);
    objc2::rc::autoreleasepool(|_| vision::read(&png, pw, ph))
}

/// How long a page may take to be recognized: the first one after the system starts its recognizer takes some half a
/// minute, the others a fraction of a second.
#[cfg(target_os = "macos")]
const TAKES: std::time::Duration = std::time::Duration::from_secs(120);

/// Recognizes a page in this program started for it, ended if it takes longer than [`TAKES`]: a page that never ends
/// would hold back every other page waiting.
#[cfg(target_os = "macos")]
fn apart(pdf: &[u8], page: usize) -> Option<PageText> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe().ok()?)
        .args([RECOGNIZE_PAGE, &page.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let end = std::time::Instant::now() + TAKES;
    std::thread::scope(|threads| {
        // Written and read on threads of their own, so a child that stops reading or writing is still ended in time;
        // ending it closes both pipes, which ends both threads.
        threads.spawn(move || stdin.map(|mut i| i.write_all(pdf)));
        let read = threads.spawn(move || {
            let mut words = String::new();
            stdout.map(|mut o| o.read_to_string(&mut words)).and(Some(words))
        });
        let done = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        let words = read.join().ok().flatten()?;
        done.then(|| decode(&words))
    })
}

/// This program started with [`RECOGNIZE_PAGE`]: recognizes the page of the PDF on its input and writes its text out.
pub fn serve(args: &[String]) {
    use std::io::{Read, Write};
    let page = args.first().and_then(|a| a.parse::<usize>().ok()).unwrap_or(0);
    let mut pdf = Vec::new();
    if std::io::stdin().read_to_end(&mut pdf).is_err() {
        return;
    }
    #[cfg(target_os = "macos")]
    let text = recognize(&pdf, page).unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    let text = {
        let _ = page;
        PageText::default()
    };
    let _ = std::io::stdout().write_all(encode(&text).as_bytes());
}

#[cfg(target_os = "macos")]
fn png_of(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

/// A page's text in lines of tab-parted fields: `L`, a line's top and bottom, then each of its letters' ends and text.
fn encode(text: &PageText) -> String {
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    for line in &text.lines {
        out.push_str(&format!("L\t{}\t{}\n", line.top, line.bottom));
        for l in &line.letters {
            out.push_str(&format!("{}\t{}\t{}\n", l.x0, l.x1, clean(&l.text)));
        }
    }
    out
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decode(words: &str) -> PageText {
    let mut lines: Vec<Line> = Vec::new();
    for row in words.lines() {
        let mut fields = row.splitn(3, '\t');
        let (a, b, c) = (fields.next().unwrap_or_default(), fields.next().unwrap_or_default(), fields.next().unwrap_or_default());
        let num = |f: &str| f.parse::<f32>().ok();
        if a == "L" {
            if let (Some(top), Some(bottom)) = (num(b), num(c)) {
                lines.push(Line { top, bottom, letters: Vec::new() });
            }
        } else if let (Some(x0), Some(x1), Some(line)) = (num(a), num(b), lines.last_mut()) {
            line.letters.push(Letter { text: c.to_owned(), x0, x1 });
        }
    }
    lines.retain(|l| !l.letters.is_empty());
    PageText { lines }
}

/// A word Vision found, as letters spread evenly over its box: its box fits the word, not each letter.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn spread(word: &str, x0: f32, x1: f32) -> impl Iterator<Item = Letter> + '_ {
    let n = word.chars().count().max(1) as f32;
    word.chars().enumerate().map(move |(i, c)| Letter {
        text: c.to_string(),
        x0: x0 + (x1 - x0) * i as f32 / n,
        x1: x0 + (x1 - x0) * (i + 1) as f32 / n,
    })
}

#[cfg(target_os = "macos")]
mod vision {
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    use crate::office_text::{Letter, Line, PageText};

    /// The languages read: Turkish and English, of those this system's recognition knows.
    const WANTED: [&str; 2] = ["tr", "en"];

    pub fn read(png: &[u8], pw: f32, ph: f32) -> Option<PageText> {
        let data = NSData::with_bytes(png);
        let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &NSDictionary::new());
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        // SAFETY: asks the request which languages it reads, a question with no further conditions.
        if let Ok(known) = unsafe { request.supportedRecognitionLanguagesAndReturnError() } {
            let wanted: Vec<_> = WANTED
                .iter()
                .filter_map(|w| known.iter().find(|l| l.to_string().starts_with(w)))
                .collect();
            if !wanted.is_empty() {
                request.setRecognitionLanguages(&NSArray::from_retained_slice(&wanted));
            }
        }
        let asked: &VNRequest = &request;
        handler.performRequests_error(&NSArray::from_slice(&[asked])).ok()?;
        let mut lines = Vec::new();
        for seen in request.results()?.iter() {
            let Some(best) = seen.topCandidates(1).firstObject() else { continue };
            let words = best.string().to_string();
            // SAFETY: the box of a recognized text area, a plain read of its result.
            let area = unsafe { seen.boundingBox() };
            // Vision's boxes are shares of the picture from its bottom left.
            let (top, bottom) = ((1.0 - (area.origin.y + area.size.height)) as f32 * ph, (1.0 - area.origin.y) as f32 * ph);
            let mut letters: Vec<Letter> = Vec::new();
            let mut at16 = 0;
            for (i, word) in words.split(' ').enumerate() {
                let len16 = word.encode_utf16().count();
                let range = NSRange::new(at16, len16);
                at16 += len16 + 1;
                if word.is_empty() {
                    continue;
                }
                // SAFETY: the range lies within the candidate's own string, counted in its UTF-16 units.
                let Ok(boxed) = (unsafe { best.boundingBoxForRange_error(range) }) else { continue };
                // SAFETY: as above, a plain read of the box found.
                let b = unsafe { boxed.boundingBox() };
                let (x0, x1) = (b.origin.x as f32 * pw, (b.origin.x + b.size.width) as f32 * pw);
                if let Some(last) = letters.last().map(|l| l.x1).filter(|_| i > 0) {
                    letters.push(Letter { text: " ".into(), x0: last, x1: x0.max(last) });
                }
                letters.extend(super::spread(word, x0, x1));
            }
            if !letters.is_empty() {
                lines.push(Line { top, bottom, letters });
            }
        }
        lines.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.letters.first().map_or(0.0, |l| l.x0).total_cmp(&b.letters.first().map_or(0.0, |l| l.x0))));
        Some(PageText { lines })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pages_text_comes_back_from_the_program_that_recognized_it_as_it_went() {
        use crate::office_text::{Letter, Line, PageText};
        let letter = |text: &str, x0: f32| Letter { text: text.into(), x0, x1: x0 + 5.5 };
        let text = PageText {
            lines: vec![
                Line { top: 10.0, bottom: 22.5, letters: vec![letter("İ", 1.0), letter(" ", 6.5), letter("ğ", 12.0)] },
                Line { top: 30.0, bottom: 42.0, letters: vec![letter("1", 3.0)] },
            ],
        };
        assert_eq!(super::decode(&super::encode(&text)), text);
        assert_eq!(super::decode("L\t1\t2\nbroken\n"), PageText::default(), "a line without letters is left out");
    }

    #[test]
    fn a_words_letters_share_its_box_evenly() {
        let xs: Vec<(f32, f32)> = super::spread("şeker", 10.0, 60.0).map(|l| (l.x0, l.x1)).collect();
        assert_eq!(xs, vec![(10.0, 20.0), (20.0, 30.0), (30.0, 40.0), (40.0, 50.0), (50.0, 60.0)]);
    }
}
