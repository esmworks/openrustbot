//! The paragraphs and tables of a Word file's text or a slide, numbered so that the bot can name one, and the edits
//! made to them. The numbers are those of the file as it was read: an edit does not move what a later one names.

use super::text::{self, Kind};
use super::xml::{El, Node};
use anyhow::{Context, bail};
use serde_json::Value;

/// The mark of a paragraph or row an edit added. It has no number, and those added later at the same place come after it.
const ADDED: u32 = u32::MAX;

/// A paragraph, and where it stands when it is in a table: the table, its row and the column.
pub struct Para {
    pub mark: u32,
    pub cell: Option<(usize, usize, usize)>,
    pub text: String,
    /// Its style's id, or on a slide the name of the shape it is in.
    pub style: Option<String>,
    pub list: bool,
}

pub struct Flow {
    kind: Kind,
    pub paras: Vec<Para>,
    /// Each table's rows, by the marks of its rows.
    tables: Vec<Vec<u32>>,
    next: u32,
    shape: Option<String>,
}

/// Where the walk is: the tables around it, the innermost last, as its number, row and column.
type Place = Vec<(usize, usize, usize)>;

impl Flow {
    /// Numbers the paragraphs and tables under `root`.
    pub fn of(root: &mut El, kind: Kind) -> Flow {
        let mut flow = Flow { kind, paras: vec![], tables: vec![], next: 1, shape: None };
        flow.walk(root, &mut vec![]);
        flow
    }

    fn mark(&mut self, el: &mut El) -> u32 {
        el.mark = self.next;
        self.next += 1;
        el.mark
    }

    fn walk(&mut self, el: &mut El, place: &mut Place) {
        for e in el.els_mut() {
            match e.local() {
                "Fallback" | "pPr" | "del" | "moveFrom" => {}
                "p" => {
                    let mark = self.mark(e);
                    let look = e.child("pPr");
                    let style = look.and_then(|l| l.child("pStyle")).and_then(|s| s.attr_local("val")).or_else(|| self.shape.clone());
                    let list = look.is_some_and(|l| l.child("numPr").is_some());
                    self.paras.push(Para { mark, cell: place.last().copied(), text: text::text(e, self.kind), style, list });
                    self.walk(e, place);
                }
                "sp" => {
                    self.shape = e.child("nvSpPr").and_then(|n| n.child("cNvPr")).and_then(|c| c.attr("name"));
                    self.walk(e, place);
                    self.shape = None;
                }
                "tbl" => {
                    self.tables.push(vec![]);
                    place.push((self.tables.len(), 0, 0));
                    self.walk(e, place);
                    place.pop();
                }
                "tr" if !place.is_empty() => {
                    let mark = self.mark(e);
                    if let Some(at) = place.last_mut() {
                        at.1 += 1;
                        at.2 = 0;
                        if let Some(rows) = self.tables.get_mut(at.0 - 1) {
                            rows.push(mark);
                        }
                    }
                    self.walk(e, place);
                }
                "tc" if !place.is_empty() => {
                    if let Some(at) = place.last_mut() {
                        at.2 += 1;
                    }
                    self.walk(e, place);
                }
                _ => self.walk(e, place),
            }
        }
    }

    fn para(&self, n: usize) -> anyhow::Result<u32> {
        let p = n.checked_sub(1).and_then(|i| self.paras.get(i));
        p.map(|p| p.mark).with_context(|| format!("there is no paragraph {n}; there are {}", self.paras.len()))
    }

    fn row(&self, table: usize, row: usize) -> anyhow::Result<u32> {
        let rows = table.checked_sub(1).and_then(|i| self.tables.get(i)).with_context(|| format!("there is no table {table}; there are {}", self.tables.len()))?;
        row.checked_sub(1).and_then(|i| rows.get(i)).copied().with_context(|| format!("table {table} has no row {row}; it has {}", rows.len()))
    }

    pub fn set(&self, root: &mut El, n: usize, to: &str) -> anyhow::Result<()> {
        let kind = self.kind;
        at(root, self.para(n)?, n, &mut |list, i| {
            if let Some(Node::El(p)) = list.get_mut(i) {
                text::set(p, kind, to);
            }
        })
    }

    /// New paragraphs after paragraph `after` (0: before all), looking as paragraph `like` does.
    pub fn insert(&self, root: &mut El, after: usize, like: Option<usize>, texts: &[&str]) -> anyhow::Result<()> {
        if after == 0 && self.kind != Kind::Word {
            bail!("after names the paragraph the new ones follow");
        }
        let model = like.unwrap_or(after.max(1));
        let model = at(root, self.para(model)?, model, &mut |list, i| list.get(i).cloned())?;
        let Some(Node::El(model)) = model else { bail!("there is no paragraph to look like") };
        let new = texts.iter().map(|t| {
            let mut p = text::alike(&model, self.kind, t);
            p.mark = ADDED;
            Node::El(p)
        });
        let new: Vec<Node> = new.collect();
        if after == 0 {
            let body = if root.local() == "body" { root } else { root.child_mut("body").context("the file has no text")? };
            add(&mut body.kids, 0, new);
            return Ok(());
        }
        at(root, self.para(after)?, after, &mut |list, i| add(list, i + 1, new.clone()))
    }

    pub fn delete(&self, root: &mut El, from: usize, to: usize) -> anyhow::Result<()> {
        if to < from {
            bail!("to is the last paragraph to delete, so not before paragraph {from}");
        }
        for n in from..=to {
            let kind = self.kind;
            let mark = self.para(n)?;
            // One that stood in a text box of a paragraph deleted before it is gone with it.
            let there = root.at_mark(mark, &mut |list, i| {
                if may_go(list, i) {
                    list.remove(i);
                } else if let Some(Node::El(p)) = list.get_mut(i) {
                    let sect = p.child("pPr").and_then(|l| l.child("sectPr")).cloned();
                    *p = text::alike(p, kind, "");
                    if let (Some(sect), Some(look)) = (sect, p.child_mut("pPr")) {
                        look.kids.push(Node::El(sect));
                    }
                }
            });
            if there.is_none() && n == from {
                bail!("paragraph {n} was deleted by an edit before this one");
            }
        }
        Ok(())
    }

    /// New rows in table `table` after its row `after` (the last one when not said), looking as that row does.
    pub fn add_rows(&self, root: &mut El, table: usize, after: Option<usize>, rows: &[Vec<Value>]) -> anyhow::Result<()> {
        let count = self.tables.get(table.wrapping_sub(1)).map_or(0, Vec::len);
        let after = after.unwrap_or(count);
        let mark = self.row(table, after)?;
        // Under the header, a row looks as the ones below it do.
        let model = if after == 1 && count > 1 { self.row(table, 2)? } else { mark };
        let Some(Some(Node::El(mut model))) = root.at_mark(model, &mut |list, i| list.get(i).cloned()) else { bail!("the row was deleted by an edit before this one") };
        // Names each row has once: a copy with the same ones would be taken for damage.
        model.each_mut(&mut |e| {
            e.mark = 0;
            e.unset_where(|k| matches!(k, "paraId" | "textId"));
        });
        model.drop_where(&|e| matches!(e.local(), "tblHeader" | "bookmarkStart" | "bookmarkEnd" | "extLst"));
        let mut new = Vec::with_capacity(rows.len());
        for given in rows {
            let mut row = model.clone();
            let columns = row.els().filter(|e| e.local() == "tc").count();
            if given.len() > columns {
                bail!("table {table} has {columns} columns, and a new row {} cells", given.len());
            }
            let mut cells = given.iter();
            for cell in row.els_mut().filter(|e| e.local() == "tc") {
                let said = cells.next().map(super::super::blocks::cell_text).unwrap_or_default();
                fill(cell, self.kind, &said);
            }
            row.mark = ADDED;
            new.push(Node::El(row));
        }
        let done = root.at_mark(mark, &mut |list, i| add(list, i + 1, new.clone()));
        done.context("the row was deleted by an edit before this one")
    }

    pub fn delete_row(&self, root: &mut El, table: usize, row: usize) -> anyhow::Result<()> {
        let mark = self.row(table, row)?;
        let only = root
            .at_mark(mark, &mut |list, i| {
                let rows = list.iter().filter(|n| matches!(n, Node::El(e) if e.local() == "tr")).count();
                if rows > 1 {
                    list.remove(i);
                }
                rows < 2
            })
            .with_context(|| format!("row {row} was deleted by an edit before this one"))?;
        if only {
            bail!("a table keeps at least one row");
        }
        Ok(())
    }
}

/// Puts `new` into `list` at `i`, after what edits before this one added there: what is added twice at one place stands
/// in the order it was asked for.
fn add(list: &mut Vec<Node>, i: usize, new: Vec<Node>) {
    let before = list.iter().skip(i).take_while(|n| matches!(n, Node::El(e) if e.mark == ADDED)).count();
    list.splice(i + before..i + before, new);
}

/// The paragraph marked `mark`, number `n`, wherever the edits before have left it.
fn at<T>(root: &mut El, mark: u32, n: usize, f: &mut dyn FnMut(&mut Vec<Node>, usize) -> T) -> anyhow::Result<T> {
    root.at_mark(mark, f).with_context(|| format!("paragraph {n} was deleted by an edit before this one"))
}

/// Whether the paragraph can be taken out: a cell or a shape keeps one, a cell ends with one, and one that ends a
/// section carries that section's page.
fn may_go(list: &[Node], i: usize) -> bool {
    let is = |n: &Node, name: &str| matches!(n, Node::El(e) if e.local() == name);
    let Some(Node::El(p)) = list.get(i) else { return false };
    if p.child("pPr").is_some_and(|l| l.child("sectPr").is_some()) || list.iter().filter(|n| is(n, "p")).count() < 2 {
        return false;
    }
    let last = !list.iter().skip(i + 1).any(|n| matches!(n, Node::El(_)));
    let after_table = list.iter().take(i).rev().find(|n| matches!(n, Node::El(_))).is_some_and(|n| is(n, "tbl"));
    !(last && after_table)
}

/// Makes `text` all that the cell holds, in the look of its first paragraph.
fn fill(cell: &mut El, kind: Kind, text: &str) {
    let holder = match kind {
        Kind::Deck => match cell.child_mut("txBody") {
            Some(body) => body,
            None => return,
        },
        Kind::Word | Kind::Cell => cell,
    };
    let mut first = true;
    let name = holder.sibling_name("p");
    holder.kids.retain(|n| match n {
        Node::El(e) if e.local() == "p" => std::mem::take(&mut first),
        Node::El(e) => !matches!(e.local(), "tbl" | "sdt"),
        Node::Raw(_) => true,
    });
    match holder.child_mut("p") {
        Some(p) => *p = text::alike(p, kind, text),
        None => {
            let p = text::alike(&El::new(name), kind, text);
            holder.kids.push(Node::El(p));
        }
    }
}

/// Puts `with` wherever `find` stands in the paragraphs under `root`, and tells how many times. The copy of a text box
/// kept for older programs is changed with it, and not counted.
pub fn replace(root: &mut El, kind: Kind, find: &str, with: &str) -> usize {
    let holds = match (kind, root.local()) {
        (Kind::Cell, name) => matches!(name, "si" | "is"),
        (_, name) => name == "p",
    };
    let own = if holds { text::replace(root, kind, find, with) } else { 0 };
    let inside: usize = root.els_mut().map(|e| replace(e, kind, find, with)).sum();
    if root.local() == "Fallback" { 0 } else { own + inside }
}
