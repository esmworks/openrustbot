//! The files a bot makes on the server from what it writes, offered together: a deck of slides (`crate::slides`), and
//! here `document_create` and `spreadsheet_create`, a document (PDF, Word or HTML) or a workbook (Excel or CSV). Each is
//! shown to the person in the chat as a file to open or download, a copy kept in the bot's folder. Any bot can make
//! one, with a computer of its own or without. Where LibreOffice is installed, `file_convert` turns a file of the
//! bot's folders into another format (`convert`). A Word, Excel or PowerPoint file there already is, such as one the
//! person sent, is read and changed with `office`, and a mail kept as a file is read with `mail_file`.
//!
//! A document is written as blocks, drawn alike in every format, or for a PDF or HTML file as a whole HTML page of
//! the bot's own (an invoice, a certificate, a styled report) or an .html file in its folders, such as a page it
//! made. A PDF is printed by the server's headless browser.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use serde_json::{Value, json};

mod blocks;
mod convert;
mod docx;
mod formula;
mod html;
mod mail_file;
pub(crate) mod office;
mod pdf;
mod xlsx;

pub const DOCUMENT: &str = "document_create";
pub const SPREADSHEET: &str = "spreadsheet_create";
pub use mail_file::NAME as MAIL_FILE;

/// Leaf green, as the decks.
const ACCENT: &str = "2E7D32";
/// An HTML page of the bot's own, at most.
const MAX_HTML: usize = 5 << 20;

pub fn is_tool(name: &str) -> bool {
    matches!(name, DOCUMENT | SPREADSHEET | crate::slides::NAME | convert::NAME | office::READ | office::EDIT | MAIL_FILE)
}

pub fn tools() -> Vec<Tool> {
    let mut tools = made();
    tools.extend(office::tools());
    tools.push(mail_file::tool());
    if convert::offered() {
        tools.push(convert::tool());
    }
    tools
}

fn made() -> Vec<Tool> {
    vec![
        crate::slides::tool(),
        Tool {
            name: DOCUMENT,
            description: "Make a document as a file the person opens or downloads from the chat: a PDF (\"pdf\", the \
                          default), a Word file (\"docx\") or an HTML file (\"html\"); a copy is kept in your folder. Use \
                          it whenever the person asks for a PDF, a Word document, a report, a letter, an offer or an \
                          invoice to download, instead of writing the file yourself. Write it as blocks, the same in \
                          every format: headings, paragraphs, bullet and numbered lists, tables, pictures from your \
                          folders, quotes and page breaks; text may mark **bold**, *italic* and [links](https://…). For a \
                          PDF or HTML file with a design of your own, give html instead: one whole page with its CSS \
                          inside (no scripts needed; pictures as data: URLs; libraries and fonts load only from \
                          cdn.jsdelivr.net, unpkg.com, cdnjs.cloudflare.com and Google Fonts), or the path of an .html \
                          file in your folders. Set the page's own size and margins with CSS @page if it needs them. \
                          For an app or a tool the person uses in the chat, use show_page; for slides, slides_create; \
                          for a spreadsheet, spreadsheet_create.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The document's title, also its file name." },
                    "format": { "type": "string", "enum": ["pdf", "docx", "html"], "description": "pdf by default." },
                    "blocks": {
                        "type": "array",
                        "maxItems": blocks::MAX_BLOCKS,
                        "description": "The document in order. Each block has a type and what that type takes.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": { "type": "string", "enum": ["heading", "paragraph", "bullets", "numbered", "table", "image", "quote", "page_break"] },
                                "text": { "type": "string", "description": "A heading's, paragraph's or quote's text; a line end is a line break." },
                                "level": { "type": "integer", "minimum": 1, "maximum": 3, "description": "A heading's level (1)." },
                                "items": { "type": "array", "items": { "type": "string" }, "description": "A list's items." },
                                "rows": { "type": "array", "items": { "type": "array" }, "description": "A table's rows of cells (text or numbers)." },
                                "header": { "type": "boolean", "description": "Whether a table's first row is its header (true)." },
                                "path": { "type": "string", "description": "A picture's path in your folders (PNG, JPEG or GIF)." },
                                "caption": { "type": "string", "description": "Words under a picture." },
                                "width": { "type": "number", "minimum": 0.1, "maximum": 1, "description": "The share of the text's width a picture takes (1)." }
                            },
                            "required": ["type"]
                        }
                    },
                    "html": { "type": "string", "description": "Instead of blocks, for pdf or html: the whole page." },
                    "path": { "type": "string", "description": "Instead of blocks, for pdf or html: an .html file in your folders." },
                    "paper": { "type": "string", "enum": ["a4", "letter"], "description": "a4 by default." },
                    "landscape": { "type": "boolean", "description": "Wide pages (false)." },
                    "page_numbers": { "type": "boolean", "description": "A PDF's page numbers at each page's foot (true for blocks, false for html)." },
                    "accent": { "type": "string", "description": "The headings' and table headers' colour, six hex digits (\"2E7D32\")." }
                },
                "required": ["title"]
            }),
        },
        Tool {
            name: SPREADSHEET,
            description: "Make a spreadsheet as a file the person opens or downloads from the chat: an Excel file \
                          (\"xlsx\", the default) or, for one sheet, a CSV file (\"csv\"); a copy is kept in your folder. \
                          Use it whenever the person asks for an Excel file, a table to download or a list to work on. \
                          Each sheet is rows of cells: write numbers as JSON numbers so they add up, a formula as text \
                          starting with = (\"=SUM(B2:B10)\"), which the program opening the file works out, and a date \
                          as \"2026-12-21\" in a column formatted as a date. Text that starts with = but is not your \
                          own formula, such as a name or a value from an email or a page, is written with ' before it \
                          (\"'=…\"), so it stays text and cannot run as a formula. The first row is a header unless header is \
                          false: bold, kept in sight while scrolling, with filters. Columns can have a width (in \
                          characters) and a format: date, datetime, time, integer, number, money, percent, percent1, \
                          text, or an Excel format code such as \"#,##0.00 \\\"₺\\\"\".",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The workbook's title, also its file name." },
                    "format": { "type": "string", "enum": ["xlsx", "csv"], "description": "xlsx by default." },
                    "sheets": {
                        "type": "array",
                        "maxItems": xlsx::MAX_SHEETS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "The sheet's tab name." },
                                "rows": { "type": "array", "items": { "type": "array" }, "description": "Rows of cells: text, numbers, true or false, \"=…\" formulas, or null for an empty cell." },
                                "header": { "type": "boolean", "description": "Whether the first row is a header (true)." },
                                "columns": {
                                    "type": "array",
                                    "description": "Each column's look, in order; leave one as {} to keep its own.",
                                    "items": { "type": "object", "properties": { "width": { "type": "number" }, "format": { "type": "string" } } }
                                }
                            },
                            "required": ["rows"]
                        }
                    },
                    "accent": { "type": "string", "description": "The header row's colour, six hex digits (\"2E7D32\")." }
                },
                "required": ["title", "sheets"]
            }),
        },
    ]
}

/// A page's size and turn.
#[derive(Default, Debug)]
pub struct Paper {
    pub letter: bool,
    pub landscape: bool,
}

impl Paper {
    /// Width and height in inches, as the page is turned.
    pub fn inches(&self) -> (f64, f64) {
        let (w, h) = if self.letter { (8.5, 11.0) } else { (8.27, 11.69) };
        if self.landscape { (h, w) } else { (w, h) }
    }
}

fn accent(args: &Value) -> anyhow::Result<String> {
    match args.get("accent").and_then(Value::as_str).map(|a| a.trim().trim_start_matches('#')) {
        None | Some("") => Ok(ACCENT.to_owned()),
        Some(a) if a.len() == 6 && a.chars().all(|c| c.is_ascii_hexdigit()) => Ok(a.to_ascii_uppercase()),
        Some(a) => bail!("accent is six hex digits, not \"{a}\""),
    }
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        crate::slides::NAME => return crate::slides::call(app, caller, args).await,
        convert::NAME => return convert::call(app, caller, args).await,
        office::READ => return office::read(app, caller, args).await,
        office::EDIT => return office::edit(app, caller, args).await,
        MAIL_FILE => return mail_file::call(app, caller, args).await,
        _ => {}
    }
    let title = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).context("title is needed")?;
    let format = args.get("format").and_then(Value::as_str).map(str::trim).filter(|f| !f.is_empty());
    let accent = accent(args)?;
    match name {
        DOCUMENT => document(app, caller, title, format.unwrap_or("pdf"), args, &accent).await,
        SPREADSHEET => spreadsheet(app, caller, title, format.unwrap_or("xlsx"), args, &accent).await,
        other => bail!("unknown tool {other}"),
    }
}

async fn document(app: &App, caller: &Caller, title: &str, format: &str, args: &Value, accent: &str) -> anyhow::Result<String> {
    if !matches!(format, "pdf" | "docx" | "html") {
        bail!("format is pdf, docx or html, not \"{format}\".");
    }
    let paper = Paper {
        letter: match args.get("paper").and_then(Value::as_str).map(str::trim) {
            None | Some("" | "a4" | "A4") => false,
            Some("letter" | "Letter") => true,
            Some(other) => bail!("paper is a4 or letter, not \"{other}\"."),
        },
        landscape: args.get("landscape").and_then(Value::as_bool).unwrap_or(false),
    };
    let given_html = args.get("html").and_then(Value::as_str).filter(|h| !h.trim().is_empty());
    let given_path = args.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty());
    let given_blocks = args.get("blocks").filter(|b| !b.is_null());
    let given = [given_html.is_some(), given_path.is_some(), given_blocks.is_some()].iter().filter(|g| **g).count();
    if given != 1 {
        bail!("Give the document as one of blocks, html or path.");
    }
    // The bot's own page is held to a size; one made from blocks is as large as its pictures, which blocks limits.
    let (page, blocks, own) = match (given_html, given_path, given_blocks) {
        (Some(h), _, _) if h.len() > MAX_HTML => bail!("The page is {} bytes; at most {MAX_HTML} can be made into a document.", h.len()),
        (Some(h), _, _) => (Some(h.to_owned()), None, true),
        (_, Some(p), _) => (Some(own_page(app, caller, p).await?), None, true),
        (_, _, Some(b)) => (None, Some(blocks::read(app, caller, b).await?), false),
        _ => bail!("Give the document as one of blocks, html or path."),
    };
    // Only a PDF and an HTML file are made from the page.
    let page = || match (&page, &blocks) {
        (Some(page), _) => page.clone(),
        (None, Some(blocks)) => html::page(title, blocks, accent),
        (None, None) => String::new(),
    };
    let stem = crate::slides::file_stem(title, "document");
    let (bytes, mime, ext, what) = match format {
        "pdf" => {
            let numbers = args.get("page_numbers").and_then(Value::as_bool).unwrap_or(!own);
            (pdf::print(app, &page(), &paper, numbers).await?, "application/pdf", "pdf", "the PDF")
        }
        "docx" => {
            let blocks = blocks.as_ref().context("A Word file is made from blocks; write the document as blocks, or make a PDF or HTML file from the page.")?;
            (docx::write(title, blocks, &paper, accent)?, "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx", "the Word document")
        }
        _ => (page().into_bytes(), "text/html", "html", "the HTML file"),
    };
    let (shown, path) = crate::made_files::hand_over(app, caller, &format!("{stem}.{ext}"), mime, bytes.into()).await?;
    Ok(crate::made_files::handed(what, shown, &path))
}

/// An .html file of the bot's, read from where it may reach.
async fn own_page(app: &App, caller: &Caller, written: &str) -> anyhow::Result<String> {
    let html = std::path::Path::new(written).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
    if !html {
        bail!("path is an .html file in your folders.");
    }
    let (_, file) = crate::project_dir::agent_open(app, caller, written).await?;
    let (data, more) = crate::project_dir::read_up_to(file, MAX_HTML as u64).await?;
    if more {
        bail!("{written} is larger than {} MB.", MAX_HTML >> 20);
    }
    String::from_utf8(data).map_err(|_| anyhow::anyhow!("{written} is not text in UTF-8."))
}

async fn spreadsheet(app: &App, caller: &Caller, title: &str, format: &str, args: &Value, accent: &str) -> anyhow::Result<String> {
    let sheets = xlsx::read(args.get("sheets").context("sheets is needed")?)?;
    let stem = crate::slides::file_stem(title, "spreadsheet");
    let rows: usize = sheets.iter().map(|s| s.rows.len()).sum();
    let (bytes, mime, ext, what) = match format {
        "xlsx" => {
            (xlsx::write(title, &sheets, &docx::tint(accent))?, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx", format!("the Excel file of {} sheets and {rows} rows", sheets.len()))
        }
        "csv" => {
            let [sheet] = sheets.as_slice() else { bail!("A CSV file holds one sheet; make an xlsx file for {}.", sheets.len()) };
            (xlsx::csv(sheet).into_bytes(), "text/csv", "csv", format!("the CSV file of {rows} rows"))
        }
        other => bail!("format is xlsx or csv, not \"{other}\"."),
    };
    let (shown, path) = crate::made_files::hand_over(app, caller, &format!("{stem}.{ext}"), mime, bytes.into()).await?;
    Ok(crate::made_files::handed(&what, shown, &path))
}
