//! Rows that come or go in a workbook, carried to everything that names cells by their row: the formulas of every
//! sheet, names, tables, merged cells, conditional looks, checks on what may be typed, links, notes, pictures and
//! charts. What is missed would point at another row without anyone noticing, so a sheet a pivot table reads or
//! stands on is refused.

use super::book::{Book, area, row_of};
use super::refs::{self, Rows};
use super::xml::{El, Node};
use anyhow::{Context, bail};

/// The mark of an element whose cells are all gone.
const GONE: u32 = u32::MAX;

impl Book {
    pub(super) fn shift(&mut self, i: usize, rows: Rows) -> anyhow::Result<()> {
        let sheet = self.sheets.get(i).context("there is no such sheet")?;
        let (name, part) = (sheet.name.clone(), sheet.part.clone());
        let below = match rows {
            Rows::Added { after, .. } => after + 1,
            Rows::Gone { from, .. } => from,
        };
        if sheet.data().is_some_and(|d| d.els().any(|r| row_of(r) >= below)) && self.pivoted(&name, &part)? {
            bail!("{name} has a pivot table on it or feeds one, so its rows cannot be moved here; the person does that in Excel");
        }
        let mut arrays = vec![];
        sheet.data().into_iter().flat_map(El::els).flat_map(El::els).filter_map(|c| c.child("f")).for_each(|f| arrays.extend(f.attr("ref").and_then(|r| area(&r))));
        if arrays.iter().any(|((_, first), (_, last))| match rows {
            Rows::Added { after, .. } => (*first..*last).contains(&after),
            Rows::Gone { from, to } => first < last && from <= *last && to >= *first && !(from <= *first && to >= *last),
        }) {
            bail!("the rows cut through cells that one formula works out together");
        }
        for (part, mut table) in self.tables(i)? {
            let range = table.root.attr("ref").unwrap_or_default();
            if let (Rows::Gone { from, to }, Some(((_, first), (_, last)))) = (rows, area(&range))
                && ((from..=to).contains(&first) || (from <= first + 1 && to >= last && from <= last)) {
                    bail!("rows {from} to {to} hold a table's header or all its rows; a table keeps its header and one row");
                }
            // The totals stand under the list: a row after them is not the list's.
            let totals = table.root.attr("totalsRowCount").is_some_and(|n| n != "0");
            table.root.each_mut(&mut |e| {
                if let Some(range) = e.attr("ref") {
                    let grow = e.local() != "table" || !totals;
                    e.set("ref", &rows.list(&range, grow).unwrap_or(range));
                }
                if e.local().ends_with("Formula") {
                    let words = rows.formula(&e.text(), &name, &name);
                    e.set_text(&words);
                }
            });
            self.pkg.put(&part, table.write());
        }
        for sheet in &mut self.sheets {
            let on = sheet.name.clone();
            if on == name {
                own(&mut sheet.tree.root, rows);
            }
            sheet.tree.root.each_mut(&mut |e| named(e, rows, &on, &name));
        }
        if let Some(names) = self.tree.root.child_mut("definedNames") {
            for e in names.els_mut() {
                let words = rows.formula(&e.text(), "", &name);
                e.set_text(&words);
            }
        }
        self.beside(&part, rows)?;
        let charts: Vec<String> = self.pkg.parts.iter().map(|(n, _)| n).filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml")).cloned().collect();
        for chart in charts {
            self.pkg.change(&chart, |root| root.each_mut(&mut |e| named(e, rows, "", &name)))?;
        }
        Ok(())
    }

    /// Whether a pivot table stands on the sheet or reads its cells.
    fn pivoted(&self, name: &str, part: &str) -> anyhow::Result<bool> {
        if self.pkg.rels(part)?.iter().any(|r| r.kind == "pivotTable") {
            return Ok(true);
        }
        for cache in self.pkg.rels(&self.name)?.into_iter().filter(|r| r.kind == "pivotCacheDefinition").filter_map(|r| r.to) {
            let tree = self.pkg.tree(&cache)?;
            let source = tree.root.child("cacheSource").and_then(|s| s.child("worksheetSource"));
            if source.and_then(|s| s.attr("sheet")).is_some_and(|s| refs::same(&s, name)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What stands over the sheet's cells in parts of its own: notes, their boxes, pictures and charts.
    fn beside(&mut self, part: &str, rows: Rows) -> anyhow::Result<()> {
        // Pictures count rows from 0. One whose row is gone goes to the row above.
        let moved = |row: u32| match rows.row(row + 1) {
            Some(r) => r - 1,
            None => match rows {
                Rows::Gone { from, .. } => from.saturating_sub(2),
                Rows::Added { .. } => row,
            },
        };
        for rel in self.pkg.rels(part)? {
            let Some(to) = rel.to else { continue };
            match rel.kind.as_str() {
                "comments" | "threadedComment" => self.pkg.change(&to, |root| {
                    root.each_mut(&mut |e| {
                        if matches!(e.local(), "comment" | "threadedComment") {
                            follow(e, rows, false);
                        }
                    });
                    root.drop_where(&|e| e.mark == GONE);
                })?,
                "drawing" => self.pkg.change(&to, |root| {
                    root.each_mut(&mut |e| {
                        if matches!(e.local(), "from" | "to")
                            && let Some(r) = e.child_mut("row")
                                && let Ok(n) = r.text().trim().parse() {
                                    r.set_text(&moved(n).to_string());
                                }
                    });
                })?,
                "vmlDrawing" => self
                    .pkg
                    .change(&to, |root| {
                        for shape in root.els_mut() {
                            let Some(data) = shape.child_mut("ClientData") else { continue };
                            if data.child("Row").and_then(|r| r.text().trim().parse::<u32>().ok()).is_some_and(|r| rows.row(r + 1).is_none()) {
                                shape.mark = GONE;
                                continue;
                            }
                            for e in data.els_mut() {
                                let words = e.text();
                                match e.local() {
                                    "Row" => {
                                        if let Ok(n) = words.trim().parse() {
                                            e.set_text(&moved(n).to_string());
                                        }
                                    }
                                    // Column, offset, row, offset, twice: the box's corners.
                                    "Anchor" => {
                                        let corners: Vec<String> = words
                                            .split(',')
                                            .enumerate()
                                            .map(|(i, n)| match n.trim().parse() {
                                                Ok(r) if i == 2 || i == 6 => moved(r).to_string(),
                                                _ => n.trim().to_owned(),
                                            })
                                            .collect();
                                        e.set_text(&corners.join(", "));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        root.drop_where(&|e| e.mark == GONE);
                    })
                    .context("the sheet's notes cannot be moved with its rows here")?,
                _ => {}
            }
        }
        Ok(())
    }
}

/// Moves an element's cells, or marks it when they are gone.
fn follow(e: &mut El, rows: Rows, grow: bool) {
    for key in ["ref", "sqref"] {
        if let Some(list) = e.attr(key) {
            match rows.list(&list, grow) {
                Some(new) => e.set(key, &new),
                None => e.mark = GONE,
            }
        }
    }
}

/// The formulas an element holds, standing on the sheet `on`, after rows moved on `sheet`.
fn named(e: &mut El, rows: Rows, on: &str, sheet: &str) {
    if matches!(e.local(), "f" | "formula" | "formula1" | "formula2") {
        let words = e.text();
        if !words.is_empty() {
            let new = rows.formula(&words, on, sheet);
            if new != words {
                e.set_text(&new);
            }
        }
    }
    if let Some(at) = Some(&*e).filter(|e| e.local() == "hyperlink").and_then(|e| e.attr("location")) {
        e.set("location", &rows.formula(&at, on, sheet));
    }
}

/// The sheet's own rows, and what in it names them.
fn own(root: &mut El, rows: Rows) {
    if let Some(data) = root.child_mut("sheetData") {
        for r in data.els_mut() {
            let Some(row) = rows.row(row_of(r)) else {
                r.mark = GONE;
                continue;
            };
            r.set("r", &row.to_string());
            for c in r.els_mut() {
                if let Some(col) = c.attr("r").map(|at| at.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned()) {
                    c.set("r", &format!("{col}{row}"));
                }
            }
        }
    }
    root.each_mut(&mut |e| match e.local() {
        // Where the sheet was last looked at stays as it was: a frozen header is not to scroll away.
        "selection" | "pane" | "sheetView" => {}
        "sqref" => match rows.list(&e.text(), true) {
            Some(new) => e.set_text(&new),
            None => e.mark = GONE,
        },
        name => {
            let grow = !matches!(name, "mergeCell" | "hyperlink" | "f");
            follow(e, rows, grow);
            // One cell alone is not merged with anything; Excel takes a file that says so for damaged.
            if e.local() == "mergeCell" && e.attr("ref").and_then(|r| area(&r)).is_some_and(|(first, last)| first == last) {
                e.mark = GONE;
            }
        }
    });
    for e in root.child_mut("rowBreaks").into_iter().flat_map(El::els_mut) {
        if let Some(id) = e.attr("id").and_then(|i| i.parse().ok()) {
            match rows.row(id) {
                Some(r) => e.set("id", &r.to_string()),
                None => e.mark = GONE,
            }
        }
    }
    root.drop_where(&|e| e.mark == GONE || e.child("sqref").is_some_and(|s| s.mark == GONE));
    // A list left empty is not allowed, and one says how many it holds.
    for list in ["mergeCells", "hyperlinks", "dataValidations", "rowBreaks"] {
        let Some(e) = root.child_mut(list) else { continue };
        let count = e.els().count();
        if count == 0 {
            root.kids.retain(|n| !matches!(n, Node::El(e) if e.local() == list));
            continue;
        }
        for key in ["count", "manualBreakCount"] {
            if e.attr(key).is_some() {
                e.set(key, &count.to_string());
            }
        }
    }
}
