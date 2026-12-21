//! What a bot writes a document as: blocks in order (headings, paragraphs, lists, tables, pictures, page breaks),
//! drawn alike in every format the document is made in. Text marks **bold**, *italic* and [links](https://…) as a bot
//! writes them in a reply.

use crate::App;
use crate::mcp::Caller;
use crate::slides::Picture;
use anyhow::{Context, bail};
use serde_json::Value;

pub const MAX_BLOCKS: usize = 2000;
pub const MAX_ROWS: usize = 2000;
pub const MAX_COLUMNS: usize = 30;
/// Pictures larger than this make a document heavy to send; all of them together at most four of these.
const MAX_PICTURE: usize = 10 << 20;
const MAX_PICTURES: usize = 40 << 20;

#[derive(Debug)]
pub enum Block {
    Heading { level: u8, text: Vec<Run> },
    Paragraph(Vec<Run>),
    Quote(Vec<Run>),
    List { numbered: bool, items: Vec<Vec<Run>> },
    Table { header: bool, rows: Vec<Vec<Vec<Run>>> },
    /// `width` is the share of the text's width the picture takes, at most its own size.
    Image { picture: Picture, caption: Option<Vec<Run>>, width: f64 },
    PageBreak,
}

/// A piece of text with one look. Its text may hold line ends, each a line break.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<String>,
}

/// One block as the bot wrote it.
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Given {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    level: Option<u8>,
    items: Vec<String>,
    rows: Vec<Vec<Value>>,
    header: Option<bool>,
    path: Option<String>,
    caption: Option<String>,
    width: Option<f64>,
}

/// The blocks the bot wrote, with their pictures read from its folders.
pub async fn read(app: &App, caller: &Caller, given: &Value) -> anyhow::Result<Vec<Block>> {
    let given: Vec<Given> = serde_json::from_value(given.clone()).map_err(|e| anyhow::anyhow!("blocks is not as described: {e}"))?;
    if given.is_empty() {
        bail!("A document needs at least one block.");
    }
    if given.len() > MAX_BLOCKS {
        bail!("A document holds at most {MAX_BLOCKS} blocks; this one has {}.", given.len());
    }
    let mut blocks = Vec::with_capacity(given.len());
    let mut pictures = 0;
    for (i, g) in given.into_iter().enumerate() {
        let n = i + 1;
        let text = || g.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).with_context(|| format!("Block {n} ({}) needs text.", g.kind));
        blocks.push(match g.kind.as_str() {
            "heading" => Block::Heading { level: g.level.unwrap_or(1).clamp(1, 3), text: runs(text()?) },
            "paragraph" => Block::Paragraph(runs(text()?)),
            "quote" => Block::Quote(runs(text()?)),
            kind @ ("bullets" | "numbered") => {
                let items: Vec<Vec<Run>> = g.items.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).map(runs).collect();
                if items.is_empty() {
                    bail!("Block {n} ({kind}) needs items.");
                }
                Block::List { numbered: kind == "numbered", items }
            }
            "table" => {
                if g.rows.is_empty() {
                    bail!("Block {n} (table) needs rows.");
                }
                if g.rows.len() > MAX_ROWS {
                    bail!("Block {n}: a table holds at most {MAX_ROWS} rows; make a spreadsheet for more.");
                }
                let columns = g.rows.iter().map(Vec::len).max().unwrap_or(0);
                if columns == 0 || columns > MAX_COLUMNS {
                    bail!("Block {n}: a table has 1 to {MAX_COLUMNS} columns.");
                }
                // Short rows are filled out, so every row has as many cells as the longest.
                let rows = g.rows.iter().map(|r| (0..columns).map(|c| runs(&cell_text(r.get(c).unwrap_or(&Value::Null)))).collect()).collect();
                Block::Table { header: g.header.unwrap_or(true), rows }
            }
            "image" => {
                let path = g.path.as_deref().map(str::trim).filter(|p| !p.is_empty()).with_context(|| format!("Block {n} (image) needs the picture's path."))?;
                let picture = crate::slides::picture(app, caller, path).await.with_context(|| format!("block {n}"))?;
                if picture.data.len() > MAX_PICTURE {
                    bail!("Block {n}: the picture is larger than {} MB.", MAX_PICTURE >> 20);
                }
                pictures += picture.data.len();
                if pictures > MAX_PICTURES {
                    bail!("The pictures together are larger than {} MB.", MAX_PICTURES >> 20);
                }
                let caption = g.caption.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(runs);
                Block::Image { picture, caption, width: g.width.unwrap_or(1.0).clamp(0.1, 1.0) }
            }
            "page_break" => Block::PageBreak,
            other => bail!("Block {n}: type is heading, paragraph, bullets, numbered, table, image, quote or page_break, not {other:?}."),
        });
    }
    Ok(blocks)
}

/// A cell as text: a number as the bot wrote it, nothing for null.
pub fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_owned(),
        other => other.to_string(),
    }
}

/// The text with its marks read: `**bold**`, `*italic*` and `[words](https://…)`. A mark with no partner, or a
/// star with a space after it as in "5 * 3", is kept as written.
pub fn runs(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let next = Next::of(&chars);
    let at = |i: usize| chars.get(i).copied();
    let mut out: Vec<Run> = vec![];
    let mut words = String::new();
    let (mut bold, mut italic) = (false, false);
    let flush = |out: &mut Vec<Run>, words: &mut String, bold: bool, italic: bool| {
        if !words.is_empty() {
            out.push(Run { text: std::mem::take(words), bold, italic, link: None });
        }
    };
    let mut i = 0;
    while let Some(c) = at(i) {
        if c == '*' && at(i + 1) == Some('*') && (bold || next.at(&next.double_star, i + 2).is_some()) {
            flush(&mut out, &mut words, bold, italic);
            bold = !bold;
            i += 2;
            continue;
        }
        if c == '*' {
            let opens = !italic && at(i + 1).is_some_and(|n| !n.is_whitespace() && n != '*') && next.at(&next.closing_star, i + 2).is_some();
            let closes = italic && i > 0 && at(i - 1).is_some_and(|p| !p.is_whitespace());
            if opens || closes {
                flush(&mut out, &mut words, bold, italic);
                italic = !italic;
                i += 1;
                continue;
            }
        }
        if c == '['
            && let Some(close) = next.at(&next.label_end, i + 1)
            && let Some(end) = next.at(&next.paren, close + 2)
        {
            let label: String = chars.get(i + 1..close).unwrap_or_default().iter().collect();
            let url: String = chars.get(close + 2..end).unwrap_or_default().iter().collect();
            let url = url.trim();
            if !label.trim().is_empty() && ["https://", "http://", "mailto:"].iter().any(|s| url.starts_with(s)) && !url.contains(char::is_whitespace) {
                flush(&mut out, &mut words, bold, italic);
                out.push(Run { text: label, bold, italic, link: Some(url.to_owned()) });
                i = end + 1;
                continue;
            }
        }
        words.push(c);
        i += 1;
    }
    flush(&mut out, &mut words, bold, italic);
    out
}

/// Where each mark next starts from every place in the text, found in one pass from its end, so that reading a long
/// text full of marks takes as long as the text and not its square.
struct Next {
    /// `**`.
    double_star: Vec<Option<usize>>,
    /// A star that can end italic text: one with a word, not a space or another star, before it.
    closing_star: Vec<Option<usize>>,
    /// `](`.
    label_end: Vec<Option<usize>>,
    /// `)`.
    paren: Vec<Option<usize>>,
}

impl Next {
    fn of(chars: &[char]) -> Next {
        let n = chars.len();
        let mut next = Next { double_star: vec![None; n + 1], closing_star: vec![None; n + 1], label_end: vec![None; n + 1], paren: vec![None; n + 1] };
        for i in (0..n).rev() {
            let (c, after) = (chars.get(i).copied(), chars.get(i + 1).copied());
            let before = i.checked_sub(1).and_then(|b| chars.get(b));
            let here = |hit: bool, list: &[Option<usize>]| if hit { Some(i) } else { list.get(i + 1).copied().flatten() };
            let set = |list: &mut Vec<Option<usize>>, v: Option<usize>| {
                if let Some(slot) = list.get_mut(i) {
                    *slot = v;
                }
            };
            let v = here(c == Some('*') && after == Some('*'), &next.double_star);
            set(&mut next.double_star, v);
            let v = here(c == Some('*') && before.is_some_and(|p| !p.is_whitespace() && *p != '*'), &next.closing_star);
            set(&mut next.closing_star, v);
            let v = here(c == Some(']') && after == Some('('), &next.label_end);
            set(&mut next.label_end, v);
            let v = here(c == Some(')'), &next.paren);
            set(&mut next.paren, v);
        }
        next
    }

    /// The first place at or after `from` in `list`.
    fn at(&self, list: &[Option<usize>], from: usize) -> Option<usize> {
        list.get(from).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(runs: &[Run]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn r(text: &str, bold: bool, italic: bool) -> Run {
        Run { text: text.into(), bold, italic, link: None }
    }

    #[test]
    fn marks_are_read_as_a_reply_writes_them() {
        assert_eq!(runs("a **b** *c* d"), [r("a ", false, false), r("b", true, false), r(" ", false, false), r("c", false, true), r(" d", false, false)]);
        assert_eq!(runs("**kalın *ve eğik***"), [r("kalın ", true, false), r("ve eğik", true, true)]);
        let linked = runs("bkz. [site](https://a.test/x) sonra");
        assert_eq!(linked.get(1).and_then(|l| l.link.as_deref()), Some("https://a.test/x"));
        assert_eq!(plain(&linked), "bkz. site sonra");
    }

    #[test]
    fn a_mark_without_its_partner_stays_as_written() {
        assert_eq!(runs("5 * 3 = 15"), [r("5 * 3 = 15", false, false)]);
        assert_eq!(runs("**yarım"), [r("**yarım", false, false)]);
        assert_eq!(runs("a*b"), [r("a*b", false, false)]);
        assert_eq!(plain(&runs("[x](javascript:alert(1))")), "[x](javascript:alert(1))");
    }

    #[test]
    fn a_long_text_full_of_unpaired_marks_is_read_in_one_pass() {
        let text = format!("{}](x", "[".repeat(300_000));
        let started = std::time::Instant::now();
        assert_eq!(plain(&runs(&text)), text);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn cells_are_text_and_null_is_nothing() {
        assert_eq!(cell_text(&serde_json::json!(12.5)), "12.5");
        assert_eq!(cell_text(&Value::Null), "");
        assert_eq!(cell_text(&serde_json::json!(" a ")), "a");
    }
}
