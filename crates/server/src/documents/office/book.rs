//! A workbook's cells: read for the bot by sheet and row, and changed where it says. A formula stays a formula, a new
//! row looks as the one it follows, and rows that come or go move what stands below them everywhere the workbook
//! names it (`shift`). The values kept beside formulas are worked out again where that can be done here and taken
//! away where not, so no program shows a total that is no longer true; one that works formulas out does so on opening.

use super::flow;
use super::package::{Package, Room};
use super::refs::{self, Ref, Rows};
use super::text::{self, Kind};
use super::xml::{El, Node, Part};
use crate::documents::{formula, xlsx};
use anyhow::{Context, bail};
use serde_json::Value;
use std::collections::HashMap;

/// Rows one edit adds, at most.
const MAX_NEW: usize = 5_000;
/// What Excel takes in a cell and in a formula, in UTF-16 units; a file with more is one it calls damaged.
const MAX_TEXT: usize = 32_767;
const MAX_FORMULA: usize = 8_192;
/// The places of the grid formulas are worked out on, empty ones before a cell with something counted: a few cells far
/// to the right would else take gigabytes.
const MAX_GRID: usize = 4_000_000;

pub struct Sheet {
    pub name: String,
    pub part: String,
    pub tree: Part,
}

pub struct Book {
    pub pkg: Package,
    pub name: String,
    pub tree: Part,
    pub sheets: Vec<Sheet>,
    strings: Option<(String, Part)>,
    looks: Looks,
}

/// Which cell styles show a date, and where the workbook's days are counted from.
struct Looks {
    dated: Vec<bool>,
    from_1904: bool,
}

/// The days between the two dates workbooks count from.
const YEARS_1904: f64 = 1462.0;

impl Looks {
    fn dated(&self, cell: &El) -> bool {
        style(cell).and_then(|s| self.dated.get(s)).copied().unwrap_or(false)
    }

    fn serial(&self, text: &str) -> Option<f64> {
        let day = xlsx::serial(text)?;
        Some(if self.from_1904 && day >= YEARS_1904 { day - YEARS_1904 } else { day })
    }

    /// A day number as `2026-12-21`, `2026-12-21 14:30` or `14:30`.
    fn shown(&self, day: f64) -> Option<String> {
        let day = if self.from_1904 { day + YEARS_1904 } else { day };
        if !(0.0..2_958_466.0).contains(&day) {
            return None;
        }
        let minutes = (day * 1440.0).round() as i64;
        let at = jiff::civil::date(1899, 12, 30).at(0, 0, 0, 0).checked_add(jiff::Span::new().try_minutes(minutes).ok()?).ok()?;
        let form = match (minutes < 1440, minutes % 1440 == 0) {
            (true, _) => "%H:%M",
            (_, true) => "%Y-%m-%d",
            _ => "%Y-%m-%d %H:%M",
        };
        Some(at.strftime(form).to_string())
    }
}

fn style(el: &El) -> Option<usize> {
    el.attr("s")?.parse().ok()
}

pub fn row_of(el: &El) -> u32 {
    el.attr("r").and_then(|r| r.parse().ok()).unwrap_or(0)
}

fn place_of(cell: &El) -> Option<(u32, u32)> {
    let r = Ref::read(&cell.attr("r")?)?;
    Some((r.col?.1, r.row?.1))
}

/// Whether a cell holds anything, not only a look.
fn holds(cell: &El) -> bool {
    cell.els().any(|e| matches!(e.local(), "v" | "f" | "is"))
}

/// A range as its first and last column and row; a cell is a range of one.
pub fn area(range: &str) -> Option<((u32, u32), (u32, u32))> {
    let range = range.trim().replace('$', "").to_ascii_uppercase();
    let (a, b) = range.split_once(':').unwrap_or((&range, &range));
    let (a, b) = (Ref::read(a)?, Ref::read(b)?);
    let (c1, c2) = (a.col.map_or(1, |c| c.1), b.col.map_or(u32::MAX, |c| c.1));
    let (r1, r2) = (a.row.map_or(1, |r| r.1), b.row.map_or(u32::MAX, |r| r.1));
    Some(((c1.min(c2), r1.min(r2)), (c1.max(c2), r1.max(r2))))
}

impl Sheet {
    pub fn data(&self) -> Option<&El> {
        self.tree.root.child("sheetData")
    }

    fn data_mut(&mut self) -> anyhow::Result<&mut El> {
        self.tree.root.child_mut("sheetData").context("the sheet has no cells")
    }

    /// The last row that holds anything, 0 for an empty sheet.
    fn last(&self) -> u32 {
        self.data().map_or(0, |d| d.els().filter(|r| r.els().any(holds)).map(row_of).max().unwrap_or(0))
    }

    /// Gives every row and cell its place, which a file may leave out where it follows from the one before, and every
    /// formula its own words, which a file keeps once for a column of alike ones: a cell can then be changed alone.
    fn plain(&mut self) {
        let Some(data) = self.tree.root.child_mut("sheetData") else { return };
        let mut shared: HashMap<String, (u32, u32, String)> = HashMap::new();
        let mut row = 0;
        for r in data.els_mut() {
            row = Some(row_of(r)).filter(|n| *n > 0).unwrap_or(row + 1);
            r.set("r", &row.to_string());
            let mut col = 0;
            for c in r.els_mut() {
                col = place_of(c).map_or(col + 1, |(c, _)| c);
                c.set("r", &format!("{}{row}", refs::name(col)));
                if let Some(f) = c.child("f").filter(|f| f.attr("t").as_deref() == Some("shared")) {
                    let words = f.text();
                    if let (Some(si), false) = (f.attr("si"), words.is_empty()) {
                        shared.insert(si, (col, row, words));
                    }
                }
            }
        }
        if shared.is_empty() {
            return;
        }
        for c in data.els_mut().flat_map(El::els_mut) {
            let Some((col, row)) = place_of(c) else { continue };
            let Some(f) = c.child_mut("f").filter(|f| f.attr("t").as_deref() == Some("shared")) else { continue };
            if let Some((from_col, from_row, words)) = f.attr("si").and_then(|si| shared.get(&si)) {
                let words = refs::taken_to(words, i64::from(col) - i64::from(*from_col), i64::from(row) - i64::from(*from_row));
                f.set_text(&words);
            }
            for key in ["t", "si", "ref"] {
                f.unset(key);
            }
        }
    }

    fn cell(&self, col: u32, row: u32) -> Option<&El> {
        self.data()?.els().find(|r| row_of(r) == row)?.els().find(|c| place_of(c).is_some_and(|(c, _)| c == col))
    }

    /// The cell at `col` and `row`, made when there is none, in its row's or column's look.
    fn cell_mut(&mut self, col: u32, row: u32) -> anyhow::Result<&mut El> {
        let column_look = self.tree.root.child("cols").and_then(|cols| {
            cols.els().find(|c| {
                let n = |key: &str| c.attr(key).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                (n("min")..=n("max")).contains(&col)
            })
        });
        let column_look = column_look.and_then(|c| c.attr("style"));
        let data = self.data_mut()?;
        let (row_name, cell_name) = (data.sibling_name("row"), data.sibling_name("c"));
        let r = place(&mut data.kids, row, &|e| row_of(e), &|| El::new(row_name.clone()).with("r", &row.to_string()))?;
        let look = r.attr("customFormat").filter(|c| c == "1" || c == "true").and_then(|_| r.attr("s")).or(column_look);
        r.unset("spans");
        place(&mut r.kids, col, &|e| place_of(e).map_or(0, |(c, _)| c), &|| {
            let new = El::new(cell_name.clone()).with("r", &format!("{}{row}", refs::name(col)));
            match &look {
                Some(s) => new.with("s", s),
                None => new,
            }
        })
    }
}

/// The element numbered `n` in a list kept in order, made in its place when there is none.
fn place<'a>(kids: &'a mut Vec<Node>, n: u32, number: &dyn Fn(&El) -> u32, new: &dyn Fn() -> El) -> anyhow::Result<&'a mut El> {
    let at = kids.iter().position(|k| matches!(k, Node::El(e) if number(e) >= n)).unwrap_or(kids.len());
    if !matches!(kids.get(at), Some(Node::El(e)) if number(e) == n) {
        kids.insert(at, Node::El(new()));
    }
    match kids.get_mut(at) {
        Some(Node::El(e)) => Ok(e),
        _ => bail!("the cell could not be made"),
    }
}

impl Book {
    /// Opens the workbook whose main part is `name`; `only` reads the cells of one sheet, the first when it is "".
    pub fn open(pkg: Package, name: &str, only: Option<&str>) -> anyhow::Result<Book> {
        let tree = pkg.tree(name)?;
        let rels = pkg.rels(name)?;
        let part_of = |kind: &str| rels.iter().find(|r| r.kind == kind).and_then(|r| r.to.clone()).filter(|p| pkg.get(p).is_some());
        let mut sheets = vec![];
        let mut room = Room::new();
        let list: Vec<&El> = tree.root.child("sheets").map(|s| s.els().collect()).unwrap_or_default();
        for s in &list {
            let title = s.attr("name").unwrap_or_default();
            let id = s.attr_local("id").unwrap_or_default();
            // A chart may have a sheet of its own, which holds no cells.
            let Some(part) = rels.iter().find(|r| r.id == id && r.kind == "worksheet").and_then(|r| r.to.clone()) else { continue };
            let wanted = only.is_none_or(|o| refs::same(o, &title) || (o.is_empty() && sheets.iter().all(|s: &Sheet| s.data().is_none())));
            let tree = if wanted {
                pkg.tree_in(&part, &mut room)?
            } else {
                Part::read(b"<worksheet/>")?
            };
            let mut sheet = Sheet { name: title, part, tree };
            sheet.plain();
            sheets.push(sheet);
        }
        if sheets.is_empty() {
            bail!("The workbook has no sheet of cells.");
        }
        let strings = match part_of("sharedStrings") {
            Some(p) => Some((p.clone(), pkg.tree_in(&p, &mut room)?)),
            None => None,
        };
        let dated = match part_of("styles") {
            Some(p) => dated(&pkg.tree(&p)?.root),
            None => vec![],
        };
        let from_1904 = tree.root.child("workbookPr").and_then(|p| p.attr("date1904")).is_some_and(|v| v == "1" || v == "true");
        Ok(Book { name: name.to_owned(), tree, sheets, strings, looks: Looks { dated, from_1904 }, pkg })
    }

    fn strings(&self) -> Vec<String> {
        self.strings.as_ref().map(|(_, s)| s.root.els().filter(|e| e.local() == "si").map(|e| text::text(e, Kind::Cell)).collect()).unwrap_or_default()
    }

    /// The sheet an edit names; it may leave it out where there is one.
    fn index(&self, named: Option<&str>) -> anyhow::Result<usize> {
        let all = || self.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
        match named.filter(|n| !n.is_empty()) {
            Some(n) => self.sheets.iter().position(|s| refs::same(&s.name, n)).with_context(|| format!("there is no sheet {n}; there are: {}", all())),
            None if self.sheets.len() == 1 => Ok(0),
            None => bail!("sheet says which one it is: {}", all()),
        }
    }

    fn sheet_mut(&mut self, i: usize) -> anyhow::Result<&mut Sheet> {
        self.sheets.get_mut(i).context("there is no such sheet")
    }

    /// The tables on a sheet: the part of each and its tree.
    pub fn tables(&self, i: usize) -> anyhow::Result<Vec<(String, Part)>> {
        let Some(sheet) = self.sheets.get(i) else { return Ok(vec![]) };
        let parts = self.pkg.rels(&sheet.part)?.into_iter().filter(|r| r.kind == "table").filter_map(|r| r.to);
        parts.map(|p| Ok((p.clone(), self.pkg.tree(&p)?))).collect()
    }

    /// Writes `cells`, an object of cells and what each holds.
    pub fn set(&mut self, named: Option<&str>, cells: &Value) -> anyhow::Result<String> {
        let i = self.index(named)?;
        let cells = cells.as_object().filter(|c| !c.is_empty()).context("cells is what to write by cell, such as {\"B4\": 12}")?;
        let headers: Vec<_> = self.tables(i)?.iter().filter(|(_, t)| t.root.attr("headerRowCount").as_deref() != Some("0")).filter_map(|(_, t)| area(&t.root.attr("ref")?)).collect();
        let sheet = self.sheets.get_mut(i).context("there is no such sheet")?;
        let (mut merged, mut arrays) = (vec![], vec![]);
        sheet.tree.root.each_mut(&mut |e| match e.local() {
            "mergeCell" => merged.extend(e.attr("ref")),
            "f" if e.attr("t").is_some_and(|t| t == "array" || t == "dataTable") => arrays.extend(e.attr("ref")),
            _ => {}
        });
        let covers = |list: &[String], col: u32, row: u32| {
            list.iter().find(|r| area(r).is_some_and(|((c1, r1), (c2, r2))| (c1..=c2).contains(&col) && (r1..=r2).contains(&row) && (c1, r1) != (c2, r2))).cloned()
        };
        for (at, value) in cells {
            let place = Ref::read(&at.trim().to_ascii_uppercase()).and_then(|r| Some((r.col?.1, r.row?.1)));
            let (col, row) = place.with_context(|| format!("{at:?} is not a cell, such as B4"))?;
            if let Some(range) = covers(&merged, col, row).filter(|r| area(r).is_some_and(|(first, _)| first != (col, row))) {
                bail!("{at} is part of the merged cell {range}; write to its first cell");
            }
            if let Some(range) = covers(&arrays, col, row) {
                bail!("{at} is worked out by one formula together with {range} and cannot be changed alone");
            }
            let heading = headers.iter().any(|((c1, r1), (c2, _))| row == *r1 && (*c1..=*c2).contains(&col));
            let cell = sheet.cell_mut(col, row)?;
            write(cell, value, &self.looks, heading).with_context(|| format!("{at} takes text, a number, true or false, a formula as \"=…\", or null to empty it"))?;
        }
        Ok(format!("{} cells written on {}", cells.len(), sheet.name))
    }

    /// New rows after row `after`, or after the last one that holds anything, in the look of the row they follow. A
    /// cell left out or null takes that row's formula, moved along, if it has one there.
    pub fn add_rows(&mut self, named: Option<&str>, after: Option<u32>, rows: &[Vec<Value>]) -> anyhow::Result<String> {
        let i = self.index(named)?;
        if rows.is_empty() || rows.len() > MAX_NEW {
            bail!("rows holds 1 to {MAX_NEW} rows of cells");
        }
        if rows.iter().any(|r| r.len() > xlsx::MAX_COLUMNS) {
            bail!("a row holds at most {} cells", xlsx::MAX_COLUMNS);
        }
        let count = u32::try_from(rows.len())?;
        let last = self.sheet_mut(i)?.last();
        let after = after.unwrap_or(last);
        if after.max(last).saturating_add(count) > refs::LAST_ROW {
            bail!("a sheet has no room for that many rows");
        }
        self.shift(i, Rows::Added { after, count })?;
        let sheet = self.sheets.get_mut(i).context("there is no such sheet")?;
        // Under the header, a row looks as the ones below it do.
        let model = if after == 1 && last > 1 { 2 + count } else { after };
        let model = sheet.data().and_then(|d| d.els().find(|r| row_of(r) == model)).cloned();
        let data = sheet.data_mut()?;
        let (row_name, cell_name) = (data.sibling_name("row"), data.sibling_name("c"));
        let mut new = Vec::with_capacity(rows.len());
        for (n, given) in rows.iter().enumerate() {
            let row = after + 1 + u32::try_from(n)?;
            let mut made = El::new(row_name.clone()).with("r", &row.to_string());
            let mut old: HashMap<u32, &El> = HashMap::new();
            if let Some(model) = &model {
                for key in ["s", "customFormat", "ht", "customHeight"] {
                    if let Some(v) = model.attr(key) {
                        made.set(key, &v);
                    }
                }
                old = model.els().filter_map(|c| Some((place_of(c)?.0, c))).collect();
            }
            let width = old.keys().copied().max().unwrap_or(0).max(u32::try_from(given.len())?);
            let mut values = given.iter();
            for col in 1..=width {
                let value = values.next().filter(|v| !v.is_null());
                let like = old.get(&col);
                let formula = like.and_then(|c| c.child("f")).filter(|f| f.attr("t").is_none()).map(El::text).filter(|f| !f.is_empty());
                let look = like.and_then(|c| c.attr("s"));
                if value.is_none() && formula.is_none() && look.is_none() {
                    continue;
                }
                let at = format!("{}{row}", refs::name(col));
                let mut cell = El::new(cell_name.clone()).with("r", &at);
                if let Some(s) = look {
                    cell.set("s", &s);
                }
                match (value, formula) {
                    (Some(v), _) => write(&mut cell, v, &self.looks, false).with_context(|| format!("{at} takes text, a number, true or false, a formula as \"=…\", or null"))?,
                    (None, Some(f)) => {
                        let from = model.as_ref().map_or(row, row_of);
                        let f = refs::taken_to(&f, 0, i64::from(row) - i64::from(from));
                        write(&mut cell, &Value::String(format!("={f}")), &self.looks, false)?;
                    }
                    (None, None) => {}
                }
                made.kids.push(Node::El(cell));
            }
            new.push(Node::El(made));
        }
        let at = data.kids.iter().position(|k| matches!(k, Node::El(e) if row_of(e) > after)).unwrap_or(data.kids.len());
        data.kids.splice(at..at, new);
        let below = if after < last { format!("; what stood below row {after} moved down by {count}") } else { String::new() };
        Ok(format!("{count} rows added on {} as rows {} to {}{below}", sheet.name, after + 1, after + count))
    }

    pub fn delete_rows(&mut self, named: Option<&str>, from: u32, to: u32) -> anyhow::Result<String> {
        let i = self.index(named)?;
        if from == 0 || to < from || to > refs::LAST_ROW {
            bail!("row is the first row to delete and to the last one");
        }
        self.shift(i, Rows::Gone { from, to })?;
        let name = &self.sheet_mut(i)?.name;
        Ok(format!("rows {from} to {to} deleted from {name}; what stood below moved up by {}", to - from + 1))
    }

    /// Puts `with` wherever `find` stands in the workbook's texts, not in its formulas.
    pub fn replace(&mut self, find: &str, with: &str) -> anyhow::Result<usize> {
        let mut done = 0;
        for root in self.strings.iter_mut().map(|(_, s)| &mut s.root).chain(self.sheets.iter_mut().map(|s| &mut s.tree.root)) {
            done += flow::replace(root, Kind::Cell, find, with);
            let mut long = false;
            if with.len() > find.len() {
                root.each_mut(&mut |e| long |= matches!(e.local(), "si" | "is") && text::text(e, Kind::Cell).encode_utf16().count() > MAX_TEXT);
            }
            if long {
                bail!("a cell would hold more than the {MAX_TEXT} characters one can");
            }
        }
        Ok(done)
    }

    /// A new sheet named `name` after the others, holding `rows`.
    pub fn add_sheet(&mut self, name: &str, rows: &[Vec<Value>]) -> anyhow::Result<String> {
        let name = name.trim().trim_matches('\'').trim();
        if name.is_empty() || name.chars().count() > 31 || name.contains(['[', ']', ':', '*', '?', '/', '\\']) {
            bail!("a sheet's name has 1 to 31 characters and none of []:*?/\\");
        }
        let list = self.tree.root.child("sheets").context("the workbook has no list of sheets")?;
        if list.els().any(|s| s.attr("name").is_some_and(|n| refs::same(&n, name))) {
            bail!("there is a sheet {name} already");
        }
        let next = list.els().filter_map(|s| s.attr("sheetId")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let folder = self.name.rsplit_once('/').map_or("", |(f, _)| f).to_owned();
        let part = super::free_name(&self.pkg, &format!("{folder}/worksheets/sheet"), ".xml");
        let id = super::add_part(&mut self.pkg, &self.name, &part, "worksheet", "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml")?;
        let space = self.tree.root.attr(if self.tree.root.prefix().is_empty() { "xmlns".to_owned() } else { format!("xmlns:{}", self.tree.root.prefix()) }.as_str());
        let empty = El::new("worksheet").with("xmlns", space.as_deref().unwrap_or(xlsx::MAIN)).holding(vec![Node::El(El::new("sheetData"))]);
        let mut tree = Part::read(b"<x/>")?;
        tree.root = empty;
        let relation = super::relation_prefix(&mut self.tree.root);
        let list = self.tree.root.child_mut("sheets").context("the workbook has no list of sheets")?;
        let new = El::new(list.sibling_name("sheet")).with("name", name).with("sheetId", &next.to_string()).with(&format!("{relation}:id"), &id);
        list.kids.push(Node::El(new));
        self.sheets.push(Sheet { name: name.to_owned(), part, tree });
        if !rows.is_empty() {
            self.add_rows(Some(name), Some(0), rows)?;
        }
        Ok(format!("sheet {name} added with {} rows", rows.len()))
    }

    /// The workbook as a file, once the edits are made.
    pub fn finish(mut self) -> anyhow::Result<Package> {
        let strings = self.strings();
        let mut renamed = vec![];
        for i in 0..self.sheets.len() {
            self.name_columns(i, &strings, &mut renamed)?;
        }
        self.follow_names(&renamed)?;
        for sheet in &mut self.sheets {
            work_out(sheet, &strings);
            // It is allowed to be left out, and what it says may no longer be so.
            sheet.tree.root.kids.retain(|n| !matches!(n, Node::El(e) if e.local() == "dimension"));
            self.pkg.put(&sheet.part, sheet.tree.write());
        }
        if let Some((name, part)) = &self.strings {
            self.pkg.put(name, part.write());
        }
        let root = &mut self.tree.root;
        let calc = root.sibling_name("calcPr");
        if root.child("calcPr").is_none() {
            let before = ["sheets", "functionGroups", "externalReferences", "definedNames"];
            let at = root.kids.iter().rposition(|n| matches!(n, Node::El(e) if before.contains(&e.local()))).map_or(root.kids.len(), |i| i + 1);
            root.kids.insert(at, Node::El(El::new(calc)));
        }
        if let Some(calc) = root.child_mut("calcPr") {
            calc.set("fullCalcOnLoad", "1");
        }
        self.pkg.put(&self.name, self.tree.write());
        // The order formulas were last worked out in names cells that may hold none now; a program makes its own.
        let chains: Vec<_> = self.pkg.rels(&self.name)?.into_iter().filter(|r| r.kind == "calcChain").collect();
        for chain in chains {
            super::drop_part(&mut self.pkg, &self.name, &chain.id)?;
        }
        Ok(self.pkg)
    }

    /// Writes the new names of tables' columns into every formula that names them; `renamed` holds each table's name with
    /// its columns' old and new names.
    fn follow_names(&mut self, renamed: &[(String, Vec<(String, String)>)]) -> anyhow::Result<()> {
        if renamed.is_empty() {
            return Ok(());
        }
        let follow = |e: &mut El| {
            let words = e.text();
            let new = renamed.iter().fold(words.clone(), |f, (table, names)| refs::columns_renamed(&f, table, names));
            if new != words {
                e.set_text(&new);
            }
        };
        for i in 0..self.sheets.len() {
            for (part, mut tree) in self.tables(i)? {
                tree.root.each_mut(&mut |e| if e.local().ends_with("Formula") { follow(e) });
                self.pkg.put(&part, tree.write());
            }
        }
        for sheet in &mut self.sheets {
            sheet.tree.root.each_mut(&mut |e| if matches!(e.local(), "f" | "formula" | "formula1" | "formula2") { follow(e) });
        }
        self.tree.root.child_mut("definedNames").into_iter().flat_map(El::els_mut).for_each(follow);
        Ok(())
    }

    /// A table keeps its columns' names beside the cells that show them, and the two must say the same. What was named
    /// anew is added to `renamed`, for [`Self::follow_names`].
    fn name_columns(&mut self, i: usize, strings: &[String], renamed: &mut Vec<(String, Vec<(String, String)>)>) -> anyhow::Result<()> {
        for (part, mut tree) in self.tables(i)? {
            let Some(((col, row), _)) = tree.root.attr("ref").and_then(|r| area(&r)) else { continue };
            if tree.root.attr("headerRowCount").as_deref() == Some("0") {
                continue;
            }
            let sheet = self.sheets.get(i).context("there is no such sheet")?;
            let mut names: Vec<String> = vec![];
            let mut changed = vec![];
            let table = tree.root.attr("displayName").or_else(|| tree.root.attr("name")).unwrap_or_default();
            let Some(columns) = tree.root.child_mut("tableColumns") else { continue };
            for (n, c) in columns.els_mut().enumerate() {
                let shown = sheet.cell(col + u32::try_from(n)?, row).map(|c| words(c, strings)).unwrap_or_default();
                let shown = shown.replace("\r\n", "\n").replace('\n', "_x000a_");
                let old = c.attr("name").unwrap_or_default();
                if shown.is_empty() || names.iter().any(|n| refs::same(n, &shown)) {
                    bail!("Row {row} of {} heads a table: each of its columns needs a name of its own there.", sheet.name);
                }
                if !old.eq_ignore_ascii_case(&shown) {
                    c.set("name", &shown);
                    changed.push((old.replace("_x000a_", "\n"), shown.replace("_x000a_", "\n")));
                }
                names.push(shown);
            }
            if !changed.is_empty() {
                self.pkg.put(&part, tree.write());
                renamed.push((table, changed));
            }
        }
        Ok(())
    }

    /// What the workbook holds, for the bot: its sheets, and the rows of one.
    pub fn told(&self, named: Option<&str>, range: Option<&str>, from: u32, most: usize) -> anyhow::Result<String> {
        let named = named.filter(|n| !n.is_empty());
        let i = match named {
            Some(_) => self.index(named)?,
            None => 0,
        };
        let sheet = self.sheets.get(i).context("there is no such sheet")?;
        let strings = self.strings();
        let ((c1, r1), (c2, r2)) = match range {
            Some(r) => area(r).with_context(|| format!("{r:?} is not a range, such as A1:D20"))?,
            None => ((1, 1), (u32::MAX, u32::MAX)),
        };
        let mut out = format!("Sheets: {}\nSheet {} (cell=what it holds; a formula with its value after →):\n", self.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "), sheet.name);
        let merged: Vec<String> = sheet.tree.root.child("mergeCells").map(|m| m.els().filter_map(|e| e.attr("ref")).take(100).collect()).unwrap_or_default();
        if !merged.is_empty() {
            out.push_str(&format!("Merged: {}\n", merged.join(" ")));
        }
        let start = out.len();
        for r in sheet.data().into_iter().flat_map(El::els).filter(|r| (r1.max(from)..=r2).contains(&row_of(r))) {
            let cells: Vec<String> = r
                .els()
                .filter(|c| holds(c) && place_of(c).is_some_and(|(c, _)| (c1..=c2).contains(&c)))
                .map(|c| {
                    let value = self.shown(c, &strings);
                    let at = c.attr("r").unwrap_or_default();
                    match c.child("f").map(El::text).filter(|f| !f.is_empty()) {
                        Some(f) if value.is_empty() => format!("{at}=={f}"),
                        Some(f) => format!("{at}=={f} → {value}"),
                        None => format!("{at}={value}"),
                    }
                })
                .collect();
            if cells.is_empty() {
                continue;
            }
            if out.len() > most {
                out.push_str(&format!("… more from row {}: read on with from: {0}.\n", row_of(r)));
                break;
            }
            out.push_str(&cells.join(" | "));
            out.push('\n');
        }
        if out.len() == start {
            out.push_str("(nothing there)\n");
        }
        Ok(out)
    }

    fn shown(&self, cell: &El, strings: &[String]) -> String {
        let said = words(cell, strings);
        if self.looks.dated(cell) && cell.attr("t").is_none_or(|t| t == "n")
            && let Some(day) = said.parse().ok().and_then(|d| self.looks.shown(d)) {
                return day;
            }
        if said.chars().count() > 500 { said.chars().take(500).chain("…".chars()).collect() } else { said }
    }
}

/// Which of the workbook's cell styles show a date or a time.
fn dated(styles: &El) -> Vec<bool> {
    let own: HashMap<u32, bool> = styles
        .child("numFmts")
        .map(|f| f.els().filter_map(|f| Some((f.attr("numFmtId")?.parse().ok()?, xlsx::is_date(&unmarked(&f.attr("formatCode")?))))).collect())
        .unwrap_or_default();
    let shows = |id: u32| own.get(&id).copied().unwrap_or(matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58));
    styles.child("cellXfs").map(|x| x.els().map(|x| x.attr("numFmtId").and_then(|n| n.parse().ok()).is_some_and(shows)).collect()).unwrap_or_default()
}

/// A number format's first part without its marks in brackets and after backslashes: `[Red]`'s d is no day.
fn unmarked(code: &str) -> String {
    let mut out = String::new();
    let mut chars = code.split(';').next().unwrap_or_default().chars();
    while let Some(c) = chars.next() {
        match c {
            '[' => drop(chars.by_ref().find(|c| *c == ']')),
            '\\' | '_' | '*' => drop(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// What a cell holds, as text.
fn words(cell: &El, strings: &[String]) -> String {
    let value = cell.child("v").map(El::text).unwrap_or_default();
    match cell.attr("t").as_deref() {
        Some("s") => value.trim().parse::<usize>().ok().and_then(|i| strings.get(i)).cloned().unwrap_or_default(),
        Some("inlineStr") => cell.child("is").map(|i| text::text(i, Kind::Cell)).unwrap_or_default(),
        Some("b") => if value.trim() == "1" { "TRUE" } else { "FALSE" }.to_owned(),
        _ => value,
    }
}

/// Writes a value into a cell, whose look stays. `heading` is a table's column name, which is always text.
fn write(cell: &mut El, value: &Value, looks: &Looks, heading: bool) -> anyhow::Result<()> {
    let dated = looks.dated(cell);
    for key in ["t", "cm", "vm"] {
        cell.unset(key);
    }
    cell.kids.clear();
    let hold = |cell: &mut El, name: &str, words: &str| {
        let mut e = El::new(cell.sibling_name(name));
        e.set_text(words);
        cell.kids.push(Node::El(e));
    };
    let text = match value {
        Value::Null => return Ok(()),
        Value::Bool(b) if !heading => {
            cell.set("t", "b");
            hold(cell, "v", if *b { "1" } else { "0" });
            return Ok(());
        }
        Value::Number(n) if !heading => {
            hold(cell, "v", &n.to_string());
            return Ok(());
        }
        Value::String(s) => match s.strip_prefix('=').filter(|f| !heading && !f.trim().is_empty()) {
            Some(f) => {
                if f.encode_utf16().count() > MAX_FORMULA {
                    bail!("a formula holds at most {MAX_FORMULA} characters");
                }
                hold(cell, "f", f);
                return Ok(());
            }
            None => s.clone(),
        },
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::Array(_) | Value::Object(_) => bail!("it was given a list or an object"),
    };
    if let Some(day) = Some(&text).filter(|_| dated && !heading).and_then(|t| looks.serial(t)) {
        hold(cell, "v", &day.to_string());
        return Ok(());
    }
    // A leading ' keeps the text from being taken for a formula, as in Excel, and is not shown.
    let text = text.strip_prefix('\'').filter(|t| t.starts_with('=')).unwrap_or(&text);
    if text.encode_utf16().count() > MAX_TEXT {
        bail!("a cell holds at most {MAX_TEXT} characters; this text has {}", text.encode_utf16().count());
    }
    let mut t = El::new(cell.sibling_name("t")).with("xml:space", "preserve");
    t.set_text(text);
    let holder = El::new(cell.sibling_name("is")).holding(vec![Node::El(t)]);
    cell.set("t", "inlineStr");
    cell.kids.push(Node::El(holder));
    Ok(())
}

/// Works out the values kept beside the sheet's formulas, and takes away those it cannot: they may no longer be so.
fn work_out(sheet: &mut Sheet, strings: &[String]) {
    let Some(data) = sheet.tree.root.child_mut("sheetData") else { return };
    if !data.els().flat_map(El::els).any(|c| c.child("f").is_some()) {
        return;
    }
    let mut rows: Vec<Vec<Value>> = vec![];
    let mut slots = 0;
    for c in data.els().flat_map(El::els) {
        let Some((col, row)) = place_of(c) else { continue };
        let (Ok(col), Ok(row)) = (usize::try_from(col - 1), usize::try_from(row - 1)) else { continue };
        let value = match c.child("f") {
            // One worked out over several cells is not worked out here, nor is what leans on it.
            Some(f) if f.attr("t").is_some_and(|t| t != "normal") => Value::String("=?".into()),
            Some(f) => Value::String(format!("={}", f.text())),
            None => {
                let said = words(c, strings);
                match c.attr("t").as_deref() {
                    None | Some("n") => said.trim().parse().ok().and_then(serde_json::Number::from_f64).map_or(Value::Null, Value::Number),
                    Some("b") => Value::Bool(said == "TRUE"),
                    Some("e") => Value::String("=?".into()),
                    Some(_) if said.starts_with('=') => Value::String(format!("'{said}")),
                    Some(_) => Value::String(said),
                }
            }
        };
        // An empty cell reads as one that is not there.
        if value.is_null() {
            continue;
        }
        if rows.len() <= row {
            rows.resize(row + 1, vec![]);
        }
        if let Some(cells) = rows.get_mut(row) {
            if cells.len() <= col {
                slots += col + 1 - cells.len();
                if slots > MAX_GRID {
                    break;
                }
                cells.resize(col + 1, Value::Null);
            }
            if let Some(slot) = cells.get_mut(col) {
                *slot = value;
            }
        }
    }
    let budget = formula::Budget::new();
    for c in data.els_mut().flat_map(El::els_mut) {
        let Some(f) = c.child("f") else { continue };
        let value = if slots > MAX_GRID || f.attr("t").is_some_and(|t| t != "normal") { None } else { formula::value(&f.text(), &rows, &budget) };
        c.kids.retain(|n| !matches!(n, Node::El(e) if e.local() == "v"));
        c.unset("t");
        if let Some(value) = value {
            let mut v = El::new(c.sibling_name("v"));
            v.set_text(&value.to_string());
            c.kids.push(Node::El(v));
        }
    }
}
