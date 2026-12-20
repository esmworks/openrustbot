//! `pdf_read`: a PDF's pages as text, and as pictures where the text cannot say what is on them. A scanned page, a
//! photographed invoice or a form filled in by hand has no text layer, so a model that only reads text sees nothing;
//! drawn as a picture, it reads the page as a person would. The pages are drawn by poppler (`pdfinfo`, `pdftotext`,
//! `pdftoppm`), and the tool is offered only where those programs are found.
//!
//! The file must be in a folder the bot's agent works in: its working folder or one beside it. A damaged or hostile
//! PDF is given a minute, and the pictures of one call are capped, so a long document is read a few pages at a time.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

pub const NAME: &str = "pdf_read";

/// A PDF up to this many pages is read whole when no pages are named.
const WHOLE_PAGES: u32 = 10;
/// The most pages one call reads: each may be a picture, and one answer holds only so many.
const MAX_PAGES: u32 = 10;
/// A page with less text than this is taken for a scan and drawn as a picture when pictures are left to the tool.
const SCANNED_BELOW: usize = 40;
/// The longest side of a page's picture, in pixels: as much as a model looks at.
const PICTURE_SIDE: u32 = 1568;
/// The most picture bytes one call returns; pages past it are left for the next call.
const PICTURE_BYTES: usize = 8 << 20;
const TIMEOUT: Duration = Duration::from_secs(60);

/// A page drawn as a picture.
pub struct Picture {
    pub mime: &'static str,
    pub data: Vec<u8>,
}

/// Whether poppler's programs are on this computer; looked for once.
pub fn offered() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| ["pdfinfo", "pdftotext", "pdftoppm"].iter().all(|p| on_path(p)))
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(program).is_file()))
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Read a PDF in your folders page by page: each page's text, and the page as a picture where it has \
                      little or no text (a scan, a photo, a form filled in by hand), so you can read what is on it. \
                      A PDF of up to 10 pages is read whole; for a longer one name the pages, at most 10 at a time. \
                      Set pictures to \"all\" to see every page (tables, charts, layout), or \"none\" for text only.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The PDF's path, relative to your working folder or absolute." },
                "pages": { "type": "string", "description": "A page (\"3\") or a range (\"2-6\"); by default the whole PDF." },
                "pictures": { "type": "string", "enum": ["auto", "all", "none"], "description": "Which pages come as pictures; \"auto\" (the default) draws those with little text." }
            },
            "required": ["path"]
        }),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pictures {
    Auto,
    All,
    None,
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<(String, Vec<Picture>)> {
    let written = args.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("path is needed")?;
    let pictures = match args.get("pictures").and_then(Value::as_str) {
        None | Some("auto") => Pictures::Auto,
        Some("all") => Pictures::All,
        Some("none") => Pictures::None,
        Some(other) => bail!("pictures is \"auto\", \"all\" or \"none\", not \"{other}\""),
    };
    // The PDF programs open the file by its name: they are given a copy of what was opened, which no one else can
    // swap for a file outside the bot's folders between the check and their reads.
    let (real, file) = crate::project_dir::agent_open(app, caller, written).await?;
    let copied = tempfile::tempdir()?;
    let path = copied.path().join("read.pdf");
    tokio::io::copy(&mut tokio::fs::File::from_std(file), &mut tokio::fs::File::create(&path).await?).await?;
    let info = run("pdfinfo", &[path.as_os_str()]).await?;
    let count = page_count(&String::from_utf8_lossy(&info)).context("This file is not a PDF that can be read, or it is damaged.")?;
    let (from, to) = page_range(args.get("pages").and_then(Value::as_str), count)?;
    let (f, l) = (from.to_string(), to.to_string());
    let range = [std::ffi::OsStr::new("-f"), f.as_ref(), "-l".as_ref(), l.as_ref()];
    let mut text_args: Vec<&std::ffi::OsStr> = range.to_vec();
    text_args.extend(["-layout".as_ref(), "-enc".as_ref(), "UTF-8".as_ref(), path.as_os_str(), "-".as_ref()]);
    let text = String::from_utf8_lossy(&run("pdftotext", &text_args).await?).into_owned();
    let texts = page_texts(&text, (to - from + 1) as usize);
    let text_of = |n: u32| texts.get((n - from) as usize).map_or("", String::as_str);
    let drawn: Vec<u32> = (from..=to).filter(|n| drawn(pictures, text_of(*n))).collect();
    let mut shown = vec![];
    let mut left = vec![];
    if !drawn.is_empty() {
        let dir = tempfile::tempdir()?;
        let side = PICTURE_SIDE.to_string();
        let mut bytes = 0;
        for n in drawn {
            let page = n.to_string();
            let out = dir.path().join(format!("p{n}"));
            let draw_args: Vec<&std::ffi::OsStr> = vec![
                "-f".as_ref(),
                page.as_ref(),
                "-l".as_ref(),
                page.as_ref(),
                "-singlefile".as_ref(),
                "-scale-to".as_ref(),
                side.as_ref(),
                "-jpeg".as_ref(),
                "-jpegopt".as_ref(),
                "quality=82".as_ref(),
                path.as_os_str(),
                out.as_os_str(),
            ];
            run("pdftoppm", &draw_args).await?;
            let data = tokio::fs::read(out.with_extension("jpg")).await.context("poppler drew no picture of the page")?;
            if bytes + data.len() > PICTURE_BYTES && !shown.is_empty() {
                left.push(n);
                continue;
            }
            bytes += data.len();
            shown.push((n, Picture { mime: "image/jpeg", data }));
        }
    }
    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = format!("{name}: {count} pages; pages {from}-{to} follow.");
    for n in from..=to {
        let t = text_of(n);
        out.push_str(&format!("\n\n--- Page {n} ---\n"));
        out.push_str(if t.is_empty() { "(no text on this page)" } else { t });
        if shown.iter().any(|(p, _)| *p == n) {
            out.push_str("\n(This page also follows as a picture.)");
        }
    }
    if !left.is_empty() {
        let pages: Vec<String> = left.iter().map(u32::to_string).collect();
        out.push_str(&format!("\n\nThe pictures of pages {} did not fit in this answer; read them with pages set to them.", pages.join(", ")));
    }
    if to < count {
        out.push_str(&format!("\n\nPages {}-{count} are not read yet.", to + 1));
    }
    Ok((out, shown.into_iter().map(|(_, p)| p).collect()))
}

/// Whether a page comes as a picture.
fn drawn(pictures: Pictures, text: &str) -> bool {
    match pictures {
        Pictures::All => true,
        Pictures::None => false,
        Pictures::Auto => text.chars().filter(|c| !c.is_whitespace()).count() < SCANNED_BELOW,
    }
}

/// The text of the first `pages` pages of the PDF at `path`, for searching; none when it cannot be read.
pub async fn text_of(path: &Path, pages: u32) -> Option<String> {
    if !offered() {
        return None;
    }
    let last = pages.to_string();
    let args: [&std::ffi::OsStr; 7] = ["-l".as_ref(), last.as_ref(), "-enc".as_ref(), "UTF-8".as_ref(), "-q".as_ref(), path.as_os_str(), "-".as_ref()];
    run("pdftotext", &args).await.ok().map(|t| String::from_utf8_lossy(&t).into_owned())
}

/// Runs a poppler program and gives what it wrote, or why it failed in words for the bot.
async fn run(program: &str, args: &[&std::ffi::OsStr]) -> anyhow::Result<Vec<u8>> {
    let child = tokio::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("{program} could not be started"))?;
    let out = match tokio::time::timeout(TIMEOUT, child.wait_with_output()).await {
        Ok(out) => out?,
        Err(_) => bail!("The PDF took too long to read; it may be damaged."),
    };
    if out.status.success() {
        return Ok(out.stdout);
    }
    let why = String::from_utf8_lossy(&out.stderr);
    if why.to_lowercase().contains("password") {
        bail!("The PDF is locked with a password.");
    }
    bail!("The PDF could not be read: {}", why.lines().next().unwrap_or("it may be damaged").trim())
}

fn page_count(info: &str) -> Option<u32> {
    info.lines().find_map(|l| l.strip_prefix("Pages:")).and_then(|n| n.trim().parse().ok()).filter(|n| *n > 0)
}

/// `"3"` or `"2-5"` in a PDF of `count` pages; a range past the end stops at the last page. With none, the whole PDF
/// when it is short enough.
fn page_range(spec: Option<&str>, count: u32) -> anyhow::Result<(u32, u32)> {
    let spec = spec.map(str::trim).filter(|s| !s.is_empty());
    let Some(spec) = spec else {
        if count > WHOLE_PAGES {
            bail!("The PDF has {count} pages; name the pages to read, at most {MAX_PAGES} at a time (for example \"1-{MAX_PAGES}\").");
        }
        return Ok((1, count));
    };
    let (a, b) = spec.split_once('-').unwrap_or((spec, spec));
    let (from, to): (u32, u32) = match (a.trim().parse(), b.trim().parse()) {
        (Ok(a), Ok(b)) => (a, b),
        _ => bail!("pages is a page (\"3\") or a range (\"2-6\"), not \"{spec}\""),
    };
    let to = to.min(count);
    if from < 1 || from > count || to < from {
        bail!("The PDF has {count} pages; \"{spec}\" is not among them.");
    }
    if to - from + 1 > MAX_PAGES {
        bail!("At most {MAX_PAGES} pages are read at a time; \"{spec}\" is {} pages.", to - from + 1);
    }
    Ok((from, to))
}

/// pdftotext's output split into `n` pages: it ends every page with a form feed.
fn page_texts(text: &str, n: usize) -> Vec<String> {
    let mut pages: Vec<String> = text.split('\u{c}').take(n).map(|p| p.trim().to_owned()).collect();
    pages.resize(n, String::new());
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_named_one_or_a_range_and_a_long_pdf_must_be_named() {
        assert_eq!(page_range(None, 4).unwrap(), (1, 4));
        assert!(page_range(None, 30).is_err());
        assert_eq!(page_range(Some(" 3 "), 30).unwrap(), (3, 3));
        assert_eq!(page_range(Some("28-40"), 30).unwrap(), (28, 30));
        assert!(page_range(Some("1-11"), 30).is_err());
        assert!(page_range(Some("0"), 30).is_err());
        assert!(page_range(Some("31"), 30).is_err());
        assert!(page_range(Some("a-b"), 30).is_err());
    }

    #[test]
    fn a_page_with_little_text_is_drawn_when_left_to_the_tool() {
        assert!(drawn(Pictures::Auto, ""));
        assert!(drawn(Pictures::Auto, "  12  "));
        assert!(!drawn(Pictures::Auto, &"word ".repeat(20)));
        assert!(drawn(Pictures::All, &"word ".repeat(20)));
        assert!(!drawn(Pictures::None, ""));
    }

    #[test]
    fn the_text_is_split_at_form_feeds_into_as_many_pages_as_read() {
        assert_eq!(page_texts("one\u{c} \u{c}three\u{c}", 3), ["one", "", "three"]);
        assert_eq!(page_texts("only", 2), ["only", ""]);
        assert_eq!(page_count("Title: x\nPages:          12\n"), Some(12));
        assert_eq!(page_count("Pages: 0"), None);
    }

}
