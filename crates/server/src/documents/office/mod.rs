//! `office_read` and `office_edit`: a Word, Excel or PowerPoint file there already is, read by the bot with a number
//! for each paragraph and the place of each cell, and changed where it says. Made again from its words, a file would
//! lose its look, its pictures and what the server knows nothing of; here only what an edit names is touched, and the
//! rest stays as the program that made it wrote it. The file itself is never written over: the changed one is a new
//! file, shown in the chat. Edits are made all or none.

mod book;
mod deck;
mod flow;
mod package;
mod refs;
mod shift;
mod text;
mod word;
mod xml;

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use package::Package;
use serde_json::{Value, json};
use xml::{El, Node};

pub const READ: &str = "office_read";
pub const EDIT: &str = "office_edit";

/// The largest file worked on.
const MAX_IN: u64 = 50 << 20;
const MAX_EDITS: usize = 200;
/// About how many bytes one reading gives.
const MOST: usize = 24_000;

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: READ,
            description: "Read a Word (.docx), Excel (.xlsx) or PowerPoint (.pptx) file in your folders, such as one the \
                          person sent: a Word file's and a slide's paragraphs with their numbers, tables with their rows \
                          and columns, a sheet's cells with their formulas. Read a file before you change it with \
                          office_edit. A long one is given in parts; from reads on.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The file's path in your folders." },
                    "sheet": { "type": "string", "description": "Excel: the sheet to read (the first)." },
                    "range": { "type": "string", "description": "Excel: only these cells, such as A1:F40." },
                    "from": { "type": "integer", "minimum": 1, "description": "Start at this paragraph (Word), slide (PowerPoint) or row (Excel)." }
                },
                "required": ["path"]
            }),
        },
        Tool {
            name: EDIT,
            description: "Change a Word, Excel or PowerPoint file in your folders and show the changed file to the \
                          person in the chat, a copy kept in your folder; the file you were given stays as it was. Look, \
                          pictures and everything you do not name are kept, so use this, not document_create, when the \
                          person wants something changed in a file of theirs. Read it with office_read first, and give \
                          all changes in one call: they are made together or not at all. Each edit has an op.\n\
                          All files: replace {find, with} puts one text for another wherever it stands (in a deck, on one \
                          slide with slide).\n\
                          Word and PowerPoint, by the numbers office_read gave (slide too in a deck; the numbers stay \
                          those of the file as you read it): set_text {paragraph, text}; insert {after, texts, like}, new \
                          paragraphs in the look of paragraph like; delete {paragraph, to}; add_rows {table, after, rows} \
                          and delete_row {table, row}; copy_slide {slide} and delete_slide {slide}.\n\
                          Excel (sheet names the sheet; made in order, so rows an edit adds or deletes move the ones \
                          below for the next): set_cells {cells: {\"B4\": 12, \"C4\": \"=A4*B4\"}}, with numbers as numbers, \
                          a date as \"2026-12-21\" in a cell that shows dates, null to empty a cell, and text that starts \
                          with = but is no formula with ' before it; add_rows {after, rows}, after the last row unless \
                          after is given, in the look of the row above, whose formulas a cell left null takes over; \
                          delete_rows {row, to}; add_sheet {name, rows}. Formulas, totals and tables follow rows that \
                          move.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The file's path in your folders." },
                    "edits": {
                        "type": "array",
                        "maxItems": MAX_EDITS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": { "type": "string", "enum": ["replace", "set_text", "insert", "delete", "add_rows", "delete_row", "copy_slide", "delete_slide", "set_cells", "delete_rows", "add_sheet"] },
                                "find": { "type": "string" },
                                "with": { "type": "string" },
                                "slide": { "type": "integer" },
                                "paragraph": { "type": "integer" },
                                "to": { "type": "integer", "description": "The last paragraph or row to delete, when several." },
                                "text": { "type": "string" },
                                "after": { "type": "integer", "description": "The paragraph or row the new ones follow (0: before all, in Word and Excel)." },
                                "texts": { "type": "array", "items": { "type": "string" } },
                                "like": { "type": "integer" },
                                "table": { "type": "integer" },
                                "row": { "type": "integer" },
                                "rows": { "type": "array", "items": { "type": "array" } },
                                "sheet": { "type": "string" },
                                "cells": { "type": "object" },
                                "name": { "type": "string" }
                            },
                            "required": ["op"]
                        }
                    },
                    "title": { "type": "string", "description": "The changed file's name (the name it has)." }
                },
                "required": ["path", "edits"]
            }),
        },
    ]
}

/// What the bot wrote for one edit.
#[derive(serde::Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
struct Edit {
    op: String,
    find: Option<String>,
    with: Option<String>,
    slide: Option<usize>,
    paragraph: Option<usize>,
    to: Option<usize>,
    text: Option<String>,
    after: Option<usize>,
    texts: Option<Vec<String>>,
    like: Option<usize>,
    table: Option<usize>,
    row: Option<usize>,
    rows: Option<Vec<Vec<Value>>>,
    sheet: Option<String>,
    cells: Option<Value>,
    name: Option<String>,
}

enum File {
    Word(Box<word::Word>),
    Deck(Box<deck::Deck>),
    Book(Box<book::Book>),
}

impl File {
    /// Opens the file for what it is, whatever it is called. `only` reads the cells of one sheet.
    fn open(data: &[u8], only: Option<&str>) -> anyhow::Result<File> {
        let pkg = Package::open(data)?;
        let main = pkg.rels("")?.into_iter().find(|r| r.kind == "officeDocument").and_then(|r| r.to).context("The file is not a Word, Excel or PowerPoint file.")?;
        let kind = pkg.tree(&main)?.root.local().to_owned();
        Ok(match kind.as_str() {
            "document" => File::Word(Box::new(word::Word::open(pkg, &main)?)),
            "presentation" => File::Deck(Box::new(deck::Deck::open(pkg, &main)?)),
            "workbook" => File::Book(Box::new(book::Book::open(pkg, &main, only)?)),
            _ => bail!("The file is not a Word, Excel or PowerPoint file."),
        })
    }

    fn edit(&mut self, e: &Edit) -> anyhow::Result<String> {
        if e.op == "replace" {
            let find = e.find.as_deref().filter(|f| !f.is_empty()).context("find is the text to replace")?;
            let with = e.with.as_deref().context("with is the text to put in its place (\"\" for none)")?;
            let count = match self {
                File::Word(w) => w.replace(find, with),
                File::Deck(d) => d.replace(e.slide, find, with)?,
                File::Book(b) => b.replace(find, with)?,
            };
            if count == 0 {
                bail!("{find:?} is not in the file's text as written; it is looked for within one paragraph or cell, not in formulas, pictures or charts");
            }
            return Ok(format!("{find:?} replaced in {count} places"));
        }
        match self {
            File::Word(w) => {
                let word = &mut **w;
                in_flow(&word.flow, &mut word.tree.root, e)
            }
            File::Deck(d) => match e.op.as_str() {
                "copy_slide" => {
                    let n = e.slide.context("slide is the slide to copy")?;
                    d.copy(n)?;
                    Ok(format!("slide {n} copied, the copy right after it"))
                }
                "delete_slide" => {
                    let n = e.slide.context("slide is the slide to delete")?;
                    d.delete(n)?;
                    Ok(format!("slide {n} deleted"))
                }
                _ => {
                    let slide = d.slide(e.slide)?;
                    in_flow(&slide.flow, &mut slide.tree.root, e)
                }
            },
            File::Book(b) => in_book(b, e),
        }
    }

    fn finish(self) -> anyhow::Result<Vec<u8>> {
        match self {
            File::Word(w) => w.finish(),
            File::Deck(d) => d.finish(),
            File::Book(b) => b.finish()?,
        }
        .write()
    }
}

/// An edit to a Word file's text or a slide.
fn in_flow(flow: &flow::Flow, root: &mut El, e: &Edit) -> anyhow::Result<String> {
    let paragraph = || e.paragraph.context("paragraph is the paragraph's number");
    let table = || e.table.context("table is the table's number");
    Ok(match e.op.as_str() {
        "set_text" => {
            let n = paragraph()?;
            flow.set(root, n, e.text.as_deref().context("text is the paragraph's new text")?)?;
            format!("paragraph {n} rewritten")
        }
        "insert" => {
            let after = e.after.context("after is the paragraph the new ones follow")?;
            let texts: Vec<&str> = match (&e.texts, &e.text) {
                (Some(t), _) => t.iter().map(String::as_str).collect(),
                (None, Some(t)) => vec![t],
                (None, None) => bail!("texts holds the new paragraphs"),
            };
            flow.insert(root, after, e.like, &texts)?;
            format!("{} paragraphs added after paragraph {after}", texts.len())
        }
        "delete" => {
            let n = paragraph()?;
            let to = e.to.unwrap_or(n);
            flow.delete(root, n, to)?;
            if to > n { format!("paragraphs {n} to {to} deleted") } else { format!("paragraph {n} deleted") }
        }
        "add_rows" => {
            let (n, rows) = (table()?, e.rows.as_deref().filter(|r| !r.is_empty()).context("rows holds the new rows' cells")?);
            flow.add_rows(root, n, e.after, rows)?;
            format!("{} rows added to table {n}", rows.len())
        }
        "delete_row" => {
            let (n, row) = (table()?, e.row.context("row is the row to delete")?);
            flow.delete_row(root, n, row)?;
            format!("row {row} deleted from table {n}")
        }
        other => bail!("there is no edit {other:?} for this kind of file"),
    })
}

fn in_book(b: &mut book::Book, e: &Edit) -> anyhow::Result<String> {
    let row = |n: usize| u32::try_from(n).context("there is no such row");
    let sheet = e.sheet.as_deref();
    match e.op.as_str() {
        "set_cells" => b.set(sheet, e.cells.as_ref().unwrap_or(&Value::Null)),
        "add_rows" => b.add_rows(sheet, e.after.map(row).transpose()?, e.rows.as_deref().unwrap_or_default()),
        "delete_rows" | "delete_row" => {
            let from = row(e.row.context("row is the first row to delete")?)?;
            b.delete_rows(sheet, from, e.to.map(row).transpose()?.unwrap_or(from))
        }
        "add_sheet" => b.add_sheet(e.name.as_deref().context("name is the new sheet's name")?, e.rows.as_deref().unwrap_or_default()),
        other => bail!("there is no edit {other:?} for an Excel file"),
    }
}

/// The paragraphs of a text from number `from`, a line each, until about `most` bytes are told.
fn lines(out: &mut String, flow: &flow::Flow, from: usize, most: usize, style: &dyn Fn(&str) -> String) {
    for (i, p) in flow.paras.iter().enumerate().skip(from.saturating_sub(1)) {
        if out.len() > most {
            out.push_str(&format!("… more from paragraph {}: read on with from: {0}.\n", i + 1));
            return;
        }
        let mut about = vec![];
        if let Some((table, row, column)) = p.cell {
            about.push(format!("table {table}, row {row}, column {column}"));
        }
        about.extend(p.style.as_deref().map(style));
        if p.list {
            about.push("list".to_owned());
        }
        let about = if about.is_empty() { String::new() } else { format!(" [{}]", about.join("; ")) };
        out.push_str(&format!("{}.{about} {}\n", i + 1, p.text.replace('\n', " / ")));
    }
}

/// One file at a time on the server: its parts take many times the file's size in memory.
static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// The file the bot named, and its name.
async fn given(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<(String, Vec<u8>)> {
    let written = args.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("path is needed")?;
    let (real, file) = crate::project_dir::agent_open(app, caller, written).await?;
    let (data, more) = crate::project_dir::read_up_to(file, MAX_IN).await?;
    if more {
        bail!("{written} is larger than {} MB.", MAX_IN >> 20);
    }
    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).context("The path names no file.")?;
    Ok((name, data))
}

pub async fn read(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let of = |key: &str| args.get(key).and_then(Value::as_str).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let (sheet, range) = (of("sheet"), of("range"));
    let from = args.get("from").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(1);
    let _turn = ONE.acquire().await?;
    let (name, data) = given(app, caller, args).await?;
    let told = tokio::task::spawn_blocking(move || {
        let start = usize::try_from(from).unwrap_or(1);
        Ok::<_, anyhow::Error>(match File::open(&data, Some(sheet.as_deref().unwrap_or_default()))? {
            File::Word(w) => w.told(start, MOST),
            File::Deck(d) => d.told(start, MOST),
            File::Book(b) => b.told(sheet.as_deref(), range.as_deref(), from, MOST)?,
        })
    });
    Ok(format!("{name}\n{}", told.await??))
}

pub async fn edit(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let edits: Vec<Edit> = serde_json::from_value(args.get("edits").cloned().unwrap_or_default()).map_err(|e| anyhow::anyhow!("edits is not as described: {e}"))?;
    if edits.is_empty() || edits.len() > MAX_EDITS {
        bail!("edits holds 1 to {MAX_EDITS} edits.");
    }
    let turn = ONE.acquire().await?;
    let (name, data) = given(app, caller, args).await?;
    let (made, done) = tokio::task::spawn_blocking(move || edited(&data, &edits)).await??;
    drop(turn);
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "docx"));
    let stem = match args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => crate::slides::file_stem(title, stem),
        None => stem.to_owned(),
    };
    let mime = match ext.to_ascii_lowercase().as_str() {
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    };
    let (shown, path) = crate::made_files::hand_over(app, caller, &format!("{stem}.{ext}"), mime, made.into()).await?;
    Ok(format!("{}\n{}", done.join("\n"), crate::made_files::handed("the changed file", shown, &path)))
}

/// The workbook `data` with `cells` of `sheet` written, for a person's own change.
pub async fn set_cells(data: Vec<u8>, sheet: String, cells: std::collections::BTreeMap<String, Value>) -> anyhow::Result<Vec<u8>> {
    if data.len() as u64 > MAX_IN {
        bail!("the file is larger than {} MB", MAX_IN >> 20);
    }
    let _turn = ONE.acquire().await?;
    let edit = Edit { op: "set_cells".into(), sheet: Some(sheet), cells: Some(serde_json::to_value(cells)?), ..Default::default() };
    Ok(tokio::task::spawn_blocking(move || edited(&data, &[edit])).await??.0)
}

/// The file with every edit made, and what each did.
fn edited(data: &[u8], edits: &[Edit]) -> anyhow::Result<(Vec<u8>, Vec<String>)> {
    let mut file = File::open(data, None)?;
    let mut done = Vec::with_capacity(edits.len());
    for (i, e) in edits.iter().enumerate() {
        let said = file.edit(e).map_err(|why| anyhow::anyhow!("Edit {} ({}): {why:#}. Nothing was changed.", i + 1, e.op))?;
        done.push(format!("{}. {said}", i + 1));
    }
    Ok((file.finish()?, done))
}

// ---- Parts that come and go ---------------------------------------------------------------------------------------

/// The first free name of the form `base` + number + `end`.
fn free_name(pkg: &Package, base: &str, end: &str) -> String {
    let mut n = 1;
    loop {
        let name = format!("{base}{n}{end}");
        if pkg.get(&name).is_none() {
            return name;
        }
        n += 1;
    }
}

/// Tells the file of a new part, named from the part `from`, and gives the relationship's id.
fn add_part(pkg: &mut Package, from: &str, part: &str, kind: &str, content: &str) -> anyhow::Result<String> {
    pkg.change("[Content_Types].xml", |types| {
        let new = El::new(types.sibling_name("Override")).with("PartName", &format!("/{part}")).with("ContentType", content);
        types.kids.push(Node::El(new));
    })?;
    pkg.change(&package::rels_name(from), |rels| {
        let ids: Vec<String> = rels.els().filter_map(|r| r.attr("Id")).collect();
        let id = (1..).map(|n| format!("rId{n}")).find(|id| !ids.contains(id)).unwrap_or_default();
        // A file saved in the strict form of the format names its relationships' types another way.
        let base = rels.els().filter_map(|r| r.attr("Type")).find(|t| t.contains("/officeDocument/") && t.contains("/relationships/"));
        let base = base.as_deref().and_then(|t| t.rsplit_once('/')).map_or(crate::ooxml::REL, |(b, _)| b).to_owned();
        let new = El::new(rels.sibling_name("Relationship")).with("Id", &id).with("Type", &format!("{base}/{kind}")).with("Target", &format!("/{part}"));
        rels.kids.push(Node::El(new));
        id
    })
}

fn drop_rel(pkg: &mut Package, from: &str, id: &str) -> anyhow::Result<()> {
    pkg.change(&package::rels_name(from), |rels| rels.kids.retain(|n| !matches!(n, Node::El(e) if e.attr("Id").as_deref() == Some(id))))
}

/// Takes out the part that `from`'s relationship `id` leads to, and the relationship.
fn drop_part(pkg: &mut Package, from: &str, id: &str) -> anyhow::Result<()> {
    let to = pkg.rels(from)?.into_iter().find(|r| r.id == id).and_then(|r| r.to);
    if let Some(part) = to {
        pkg.remove(&part)?;
    }
    drop_rel(pkg, from, id)
}

/// The prefix relationships' ids are written with under `root`, declared when it is not yet.
fn relation_prefix(root: &mut El) -> String {
    match root.prefix_of("/officeDocument/2006/relationships").or_else(|| root.prefix_of("/officeDocument/relationships")) {
        Some(p) => p,
        None => {
            root.set("xmlns:r", crate::ooxml::REL);
            "r".to_owned()
        }
    }
}

#[cfg(test)]
mod tests;
