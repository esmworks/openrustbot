//! `slides_create`: a deck of slides from what the bot writes, as a PowerPoint file shown in the chat. Each slide
//! takes one of four layouts (title, section, content, picture), drawn on a 16:9 page in a light or dark theme with
//! one accent colour, so a bot gets a clean deck without placing anything itself. Pictures come from the bot's
//! folders; speaker notes go with each slide.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use pptx::{Area, Deck, HEIGHT, Paragraph, Shape, Slide, WIDTH};
use serde_json::{Value, json};

mod pptx;

pub const NAME: &str = "slides_create";

const MARGIN: f64 = 0.6;
const MAX_SLIDES: usize = 40;
const MAX_BULLETS: usize = 12;
/// A picture larger than this would make the deck heavy to send.
const MAX_PICTURE: u64 = 10 << 20;
/// On every system that opens a deck (Linux has a metric twin of it), so the text keeps its size and look.
const FONT: &str = "Arial";
/// Leaf green.
const ACCENT: &str = "2E7D32";

struct Theme {
    background: &'static str,
    text: &'static str,
    muted: &'static str,
}

const LIGHT: Theme = Theme { background: "FFFFFF", text: "1F2328", muted: "59636E" };
const DARK: Theme = Theme { background: "1B1B1B", text: "F2F2F2", muted: "A8A8A8" };

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Make a deck of slides as a PowerPoint file (.pptx) and \
                      show it to the person in the chat; a copy is kept in your folder. Give each slide a \
                      layout: \"title\" (the first slide, by default), \"section\" (a divider), \"content\" (a title \
                      with text and/or bullets, and a picture beside them) or \"image\" (a title and a large picture). \
                      Keep a slide to a few short bullets; put what you would say in its notes. Pictures are PNG, JPEG \
                      or GIF files in your folders.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "The deck's title, also its file name." },
                "theme": { "type": "string", "enum": ["light", "dark"], "description": "Light by default." },
                "accent": { "type": "string", "description": "The accent colour as six hex digits, e.g. \"2E7D32\"." },
                "slides": {
                    "type": "array",
                    "maxItems": MAX_SLIDES,
                    "items": {
                        "type": "object",
                        "properties": {
                            "layout": { "type": "string", "enum": ["title", "section", "content", "image"] },
                            "title": { "type": "string" },
                            "subtitle": { "type": "string", "description": "Under the title of a title or section slide." },
                            "text": { "type": "string", "description": "A paragraph above the bullets." },
                            "bullets": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_BULLETS },
                            "image": { "type": "string", "description": "A picture's path in your folders." },
                            "notes": { "type": "string", "description": "Speaker notes." }
                        }
                    }
                }
            },
            "required": ["title", "slides"]
        }),
    }
}

/// One slide as the bot wrote it.
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Given {
    layout: Option<String>,
    title: Option<String>,
    subtitle: Option<String>,
    text: Option<String>,
    bullets: Vec<String>,
    image: Option<String>,
    notes: Option<String>,
}

/// A picture read from the bot's folder, with its size in pixels.
#[derive(Debug)]
pub(crate) struct Picture {
    pub data: Vec<u8>,
    pub ext: &'static str,
    pub width: f64,
    pub height: f64,
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let title = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).context("title is needed")?;
    let given: Vec<Given> = serde_json::from_value(args.get("slides").cloned().context("slides is needed")?).map_err(|e| anyhow::anyhow!("slides is not as described: {e}"))?;
    if given.is_empty() {
        bail!("A deck needs at least one slide.");
    }
    if given.len() > MAX_SLIDES {
        bail!("A deck holds at most {MAX_SLIDES} slides; this one has {}.", given.len());
    }
    let theme = match args.get("theme").and_then(Value::as_str) {
        None | Some("light") => &LIGHT,
        Some("dark") => &DARK,
        Some(other) => bail!("theme is \"light\" or \"dark\", not \"{other}\""),
    };
    let accent = match args.get("accent").and_then(Value::as_str).map(|a| a.trim().trim_start_matches('#')) {
        None | Some("") => ACCENT.to_owned(),
        Some(a) if a.len() == 6 && a.chars().all(|c| c.is_ascii_hexdigit()) => a.to_ascii_uppercase(),
        Some(a) => bail!("accent is six hex digits, not \"{a}\""),
    };
    let mut slides = Vec::with_capacity(given.len());
    for (i, s) in given.iter().enumerate() {
        if s.bullets.len() > MAX_BULLETS {
            bail!("Slide {} has {} bullets; at most {MAX_BULLETS} fit on a slide.", i + 1, s.bullets.len());
        }
        let picture = match &s.image {
            Some(path) => Some(picture(app, caller, path).await.with_context(|| format!("slide {}", i + 1))?),
            None => None,
        };
        slides.push(draw(i, s, picture, theme, &accent)?);
    }
    let deck = Deck { title: title.to_owned(), font: FONT, slides };
    let bytes = pptx::write(&deck)?;
    let name = format!("{}.pptx", file_stem(title, "slides"));
    let (shown, path) = crate::made_files::hand_over(app, caller, &name, "application/vnd.openxmlformats-officedocument.presentationml.presentation", bytes.into()).await?;
    Ok(crate::made_files::handed(&format!("the deck of {} slides", deck.slides.len()), shown, &path))
}

/// A title as a file name: what a file system takes, and not too long; `fallback` when nothing of it is left.
pub(crate) fn file_stem(title: &str, fallback: &str) -> String {
    let clean: String = title.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { ' ' }).collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let stem: String = words.join(" ").chars().take(80).collect();
    if stem.is_empty() { fallback.to_owned() } else { stem }
}

pub(crate) async fn picture(app: &App, caller: &Caller, written: &str) -> anyhow::Result<Picture> {
    // Read from what was opened: the file cannot be swapped for another or grow between the check and the read.
    let (_, file) = crate::project_dir::agent_open(app, caller, written).await?;
    let (data, more) = crate::project_dir::read_up_to(file, MAX_PICTURE).await?;
    if more {
        bail!("the picture {written} is larger than {} MB", MAX_PICTURE >> 20);
    }
    let (ext, (width, height)) = picture_size(&data).with_context(|| format!("{written} is not a PNG, JPEG or GIF picture"))?;
    Ok(Picture { data, ext, width: f64::from(width), height: f64::from(height) })
}

/// A picture's type and size in pixels, read from its header.
fn picture_size(data: &[u8]) -> Option<(&'static str, (u32, u32))> {
    let be16 = |i: usize| data.get(i..i + 2).and_then(|b| b.try_into().ok()).map(u16::from_be_bytes);
    if data.starts_with(b"\x89PNG") {
        let be32 = |i: usize| data.get(i..i + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
        return Some(("png", (be32(16)?, be32(20)?))).filter(|(_, (w, h))| *w > 0 && *h > 0);
    }
    if data.starts_with(b"GIF8") {
        let le16 = |i: usize| data.get(i..i + 2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes);
        return Some(("gif", (u32::from(le16(6)?), u32::from(le16(8)?)))).filter(|(_, (w, h))| *w > 0 && *h > 0);
    }
    if data.starts_with(&[0xff, 0xd8]) {
        // The frame header (SOF0 to SOF15, but not DHT, JPG or DAC) holds the size.
        let mut i = 2;
        while i + 9 < data.len() {
            if data.get(i) != Some(&0xff) {
                return None;
            }
            let marker = *data.get(i + 1)?;
            if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                return Some(("jpeg", (u32::from(be16(i + 7)?), u32::from(be16(i + 5)?)))).filter(|(_, (w, h))| *w > 0 && *h > 0);
            }
            i += 2 + usize::from(be16(i + 2)?);
        }
    }
    None
}

/// The largest text size, from `start` down to `least` points, at which `paragraphs` (each with its space after, in
/// points) fit an area `w` by `h` inches. A reader shrinks text to its box only once the file is edited, so the size
/// is chosen here; the width of a character is taken as about half its size, which Arial keeps to.
fn fitting_size(paragraphs: &[(&str, u32, bool)], w: f64, h: f64, start: u32, least: u32) -> u32 {
    let mut size = start;
    while size > least {
        let pt = f64::from(size);
        let per_line = ((w * 72.0) / (pt * 0.5)).max(1.0);
        let mut height = 0.0;
        for (text, after, bullet) in paragraphs {
            let usable = if *bullet { per_line - 3.0 } else { per_line }.max(1.0);
            let lines: f64 = text.lines().map(|l| (l.chars().count() as f64 / usable).ceil().max(1.0)).sum::<f64>().max(1.0);
            height += lines * pt * 1.2 + f64::from(*after);
        }
        if height / 72.0 <= h {
            break;
        }
        size -= 1;
    }
    size
}

/// The largest box of the picture's shape that fits in the area, centred in it.
fn fit(p: &Picture, area: Area) -> Area {
    let scale = (area.w / p.width).min(area.h / p.height);
    let (w, h) = (p.width * scale, p.height * scale);
    Area { x: area.x + (area.w - w) / 2.0, y: area.y + (area.h - h) / 2.0, w, h }
}

fn draw(i: usize, s: &Given, picture: Option<Picture>, theme: &Theme, accent: &str) -> anyhow::Result<Slide> {
    let has_words = !s.bullets.is_empty() || s.text.as_deref().is_some_and(|t| !t.trim().is_empty());
    let layout = match s.layout.as_deref() {
        Some(l @ ("title" | "section" | "content" | "image")) => l,
        Some(other) => bail!("Slide {}: layout is title, section, content or image, not \"{other}\".", i + 1),
        None if i == 0 => "title",
        None if picture.is_some() && !has_words => "image",
        None => "content",
    };
    let para = |text: &str, size: u32, bold: bool, color: &str| Paragraph { text: text.to_owned(), size, bold, color: color.to_owned(), bullet: false, after: 0 };
    let title = s.title.as_deref().unwrap_or_default();
    let wide = WIDTH - 2.0 * MARGIN;
    let mut shapes = vec![];
    if matches!(layout, "title" | "section") {
        let top = if layout == "title" { HEIGHT * 0.32 } else { HEIGHT * 0.38 };
        shapes.push(Shape::Fill { at: Area { x: MARGIN, y: top - 0.35, w: 1.2, h: 0.08 }, color: accent.to_owned() });
        let start = if layout == "title" { 44 } else { 36 };
        let size = fitting_size(&[(title, 0, false)], wide, 1.6, start, 24);
        shapes.push(Shape::Text { at: Area { x: MARGIN, y: top, w: wide, h: 1.6 }, paragraphs: vec![para(title, size, true, theme.text)] });
        if let Some(sub) = s.subtitle.as_deref().filter(|t| !t.trim().is_empty()) {
            let size = fitting_size(&[(sub, 0, false)], wide, 1.2, 20, 12);
            shapes.push(Shape::Text { at: Area { x: MARGIN, y: top + 1.7, w: wide, h: 1.2 }, paragraphs: vec![para(sub, size, false, theme.muted)] });
        }
    } else {
        let size = fitting_size(&[(title, 0, false)], wide, 0.9, 30, 18);
        shapes.push(Shape::Text { at: Area { x: MARGIN, y: MARGIN, w: wide, h: 0.9 }, paragraphs: vec![para(title, size, true, theme.text)] });
        let body = Area { x: MARGIN, y: MARGIN + 1.2, w: wide, h: HEIGHT - MARGIN * 2.0 - 1.2 };
        let words_at = if picture.is_some() && has_words && layout == "content" { Area { w: body.w * 0.55, ..body } } else { body };
        if let Some(p) = &picture {
            let at = if layout == "content" && has_words { Area { x: body.x + body.w * 0.6, w: body.w * 0.4, ..body } } else { body };
            shapes.push(Shape::Picture { at: fit(p, at), data: p.data.clone(), ext: p.ext });
        }
        if layout == "content" && has_words {
            let text = s.text.as_deref().filter(|t| !t.trim().is_empty());
            let mut measured: Vec<(&str, u32, bool)> = text.map(|t| (t, 10, false)).into_iter().collect();
            measured.extend(s.bullets.iter().map(|b| (b.as_str(), 8, true)));
            let size = fitting_size(&measured, words_at.w, words_at.h, 20, 12);
            let mut paragraphs = vec![];
            if let Some(t) = text {
                paragraphs.push(Paragraph { after: 10, ..para(t, size, false, theme.text) });
            }
            paragraphs.extend(s.bullets.iter().map(|b| Paragraph { bullet: true, after: 8, ..para(b, size, false, theme.text) }));
            shapes.push(Shape::Text { at: words_at, paragraphs });
        }
    }
    Ok(Slide { background: theme.background.to_owned(), shapes, notes: s.notes.clone().filter(|n| !n.trim().is_empty()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pictures_size_is_read_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(picture_size(&png), Some(("png", (640, 480))));
        let gif = b"GIF89a\x20\x00\x10\x00".to_vec();
        assert_eq!(picture_size(&gif), Some(("gif", (32, 16))));
        // SOI, an APP0 of 16 bytes, then SOF0 with height 300 and width 400.
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
        jpg.extend_from_slice(&[0; 14]);
        jpg.extend_from_slice(&[0xff, 0xc0, 0, 17, 8, 0x01, 0x2c, 0x01, 0x90, 3]);
        assert_eq!(picture_size(&jpg), Some(("jpeg", (400, 300))));
        assert_eq!(picture_size(b"<svg/>"), None);
    }

    #[test]
    fn a_picture_fits_its_area_keeping_its_shape() {
        let p = Picture { data: vec![], ext: "png", width: 200.0, height: 100.0 };
        let a = fit(&p, Area { x: 0.0, y: 0.0, w: 4.0, h: 4.0 });
        assert!((a.w - 4.0).abs() < 1e-9 && (a.h - 2.0).abs() < 1e-9 && (a.y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_layout_follows_what_the_slide_has_when_none_is_named() {
        let words = Given { title: Some("A".into()), bullets: vec!["b".into()], ..Given::default() };
        assert_eq!(draw(0, &words, None, &LIGHT, ACCENT).unwrap().shapes.len(), 2, "the first slide is a title: a bar and its title");
        assert_eq!(draw(1, &words, None, &LIGHT, ACCENT).unwrap().shapes.len(), 2, "a content slide: a title and its bullets");
        assert!(draw(1, &Given { layout: Some("grid".into()), ..Given::default() }, None, &LIGHT, ACCENT).is_err());
    }

    #[test]
    fn long_words_are_set_smaller_so_they_stay_on_the_slide() {
        assert_eq!(fitting_size(&[("Short", 0, false)], 12.0, 0.9, 30, 18), 30);
        let long = "word ".repeat(60);
        assert!(fitting_size(&[(long.as_str(), 0, false)], 12.0, 0.9, 30, 18) < 30);
        let many: Vec<(&str, u32, bool)> = (0..12).map(|_| (long.as_str(), 8, true)).collect();
        assert_eq!(fitting_size(&many, 6.0, 4.0, 20, 12), 12, "never below the least size");
    }

    #[test]
    fn the_file_is_named_after_the_title() {
        assert_eq!(file_stem("Q4 / Satış: Özet?", "slides"), "Q4 Satış Özet");
        assert_eq!(file_stem("///", "slides"), "slides");
    }
}
