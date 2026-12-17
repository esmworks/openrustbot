//! Tablolar: the tables a bot keeps its data in, on the bot's page. A table pressed opens its rows in a plain grid
//! under it (the newest first). The person puts a cell right where it is (a press opens it, Return or leaving it
//! saves, Escape drops it; a checkbox flips on the press), adds and deletes rows, looks for rows by their words and
//! takes the table to Downloads as CSV; a whole table only the person can delete, a bot cannot.

use protocol::{BotTable, ColumnKind, TableRows};
use rune::tok::type_;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::section_title;
use crate::panels::{self, BotPanel, Loaded};
use crate::text::{plural, t};
use crate::ui::{Ask, YesFor};
use crate::{Host, shell};

/// How many rows the grid reads and shows: what one call of the server gives.
const SHOWN: usize = 200;
/// The widest the grid's box grows before it scrolls.
const GRID_H: f32 = 360.0;

/// The table open under the list, with its rows once read, what is looked for in it and the cell being written.
pub struct TableOpen {
    pub id: String,
    pub rows: Option<TableRows>,
    pub search: TextEdit,
    pub editing: Option<CellEdit>,
}

/// A cell open for writing: its row, its column's place and what is written in it.
pub struct CellEdit {
    pub row: String,
    pub column: usize,
    pub text: TextEdit,
}

fn cell_key(row: &str, column: usize) -> String {
    format!("grid-edit-{row}-{column}")
}

/// A cell as it opens for writing: a date the way the app shows dates, anything else as the server keeps it.
fn editable(kind: ColumnKind, cell: &str) -> String {
    if kind == ColumnKind::Date { day(cell) } else { cell.to_owned() }
}

/// What was written, as the server takes it: `10.12.2026` (or `10/12/2026`) as `2026-12-10`, anything else trimmed.
fn written(kind: ColumnKind, words: &str) -> String {
    let words = words.trim();
    if kind == ColumnKind::Date {
        let parts: Vec<&str> = words.split(['.', '/']).collect();
        if let [d, m, y] = parts.as_slice()
            && y.len() == 4
            && let (Ok(d), Ok(m)) = (d.parse::<u8>(), m.parse::<u8>())
        {
            return format!("{y}-{m:02}-{d:02}");
        }
    }
    words.to_owned()
}

impl Host {
    /// Read quietly: a bot that is someone else's has none to show.
    pub(crate) fn load_tables(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.bot_tables(&bot).await {
                Ok(l) => Loaded::BotTables(bot, l.tables),
                Err(_) => Loaded::BotTables(bot, vec![]),
            })
        });
    }

    pub(crate) fn tables_loaded(&mut self, bot: String, list: Vec<BotTable>) {
        if self.bot_panel.bot != bot {
            return;
        }
        // An open table that is gone (dropped elsewhere) closes.
        if self.bot_panel.table_open.as_ref().is_some_and(|o| !list.iter().any(|t| t.id == o.id)) {
            self.bot_panel.table_open = None;
        }
        // For headless checks: `--table <name>` opens that table once the list is read.
        let want = crate::arg("--table").and_then(|n| list.iter().find(|t| t.name == n).map(|t| t.id.clone()));
        let first = self.bot_panel.tables.is_none();
        self.bot_panel.tables = Some(list);
        if let (true, Some(id)) = (first, want) {
            self.toggle_table(&id);
        }
    }

    /// Opens a table under the list, or closes it when it is the one open.
    pub(crate) fn toggle_table(&mut self, id: &str) {
        if self.bot_panel.table_open.as_ref().is_some_and(|o| o.id == id) {
            self.bot_panel.table_open = None;
            return;
        }
        self.bot_panel.table_open = Some(TableOpen { id: id.to_owned(), rows: None, search: TextEdit::new(""), editing: None });
        self.load_rows();
    }

    /// Reads the open table's rows again, or the ones holding what is looked for.
    fn load_rows(&self) {
        let Some(open) = &self.bot_panel.table_open else { return };
        let (api, id, query) = (self.api.clone(), open.id.clone(), open.search.text.trim().to_owned());
        self.job(async move { Ok(Loaded::TableOpened(rows_of(&api, &id, &query).await?, query)) });
    }

    /// An answer for words no longer looked for is dropped.
    pub(crate) fn table_opened(&mut self, rows: TableRows, query: String) {
        if let Some(open) = self.bot_panel.table_open.as_mut().filter(|o| o.id == rows.table.id && o.search.text.trim() == query) {
            // For headless checks: `--table-edit` opens the first row's first cell once the rows are read.
            let edit = (open.rows.is_none() && std::env::args().any(|a| a == "--table-edit"))
                .then(|| rows.rows.first().and_then(|r| Some((r.id.clone(), editable(rows.table.columns.first()?.kind, r.cells.first()?)))))
                .flatten();
            open.rows = Some(rows);
            if let Some((row, words)) = edit {
                let mut text = TextEdit::new(&words);
                text.focused = true;
                open.editing = Some(CellEdit { row: row.clone(), column: 0, text });
                self.focus_soon = Some(cell_key(&row, 0));
            }
        }
    }

    /// A row just added comes back to the top of the grid with its first written cell open.
    pub(crate) fn row_added(&mut self, rows: TableRows, id: String) {
        let Some(open) = self.bot_panel.table_open.as_mut().filter(|o| o.id == rows.table.id) else { return };
        open.search = TextEdit::new("");
        let first = rows.table.columns.iter().position(|c| c.kind != ColumnKind::Checkbox);
        open.rows = Some(rows);
        if let Some(column) = first {
            open.editing = Some(CellEdit { row: id.clone(), column, text: TextEdit::new("") });
            self.focus_soon = Some(cell_key(&id, column));
        }
        self.load_tables(self.bot_panel.bot.clone());
    }

    /// A press on a cell: a checkbox flips and is saved; any other cell opens for writing.
    fn press_cell(&mut self, row: &str, column: usize, tx: &mut Tx) {
        self.commit_cell();
        let Some(open) = self.bot_panel.table_open.as_mut() else { return };
        let Some(page) = &open.rows else { return };
        let (Some(c), Some(r)) = (page.table.columns.get(column), page.rows.iter().find(|r| r.id == row)) else { return };
        let now = r.cells.get(column).cloned().unwrap_or_default();
        if c.kind == ColumnKind::Checkbox {
            let flipped = if now == "true" { "false" } else { "true" };
            self.save_cell(row, column, flipped.to_owned());
            return;
        }
        let mut text = TextEdit::new(&editable(c.kind, &now));
        text.focused = true;
        open.editing = Some(CellEdit { row: row.to_owned(), column, text });
        tx.focus(cell_key(row, column), false);
    }

    /// Saves the open cell when its words changed, and closes it.
    pub(crate) fn commit_cell(&mut self) {
        let Some(open) = self.bot_panel.table_open.as_mut() else { return };
        let Some(edit) = open.editing.take() else { return };
        let Some(page) = &open.rows else { return };
        let (Some(c), Some(r)) = (page.table.columns.get(edit.column), page.rows.iter().find(|r| r.id == edit.row)) else { return };
        let was = r.cells.get(edit.column).cloned().unwrap_or_default();
        let now = written(c.kind, &edit.text.text);
        if now != was {
            self.save_cell(&edit.row, edit.column, now);
        }
    }

    /// Writes one cell of a row and reads the rows again. The grid shows the new words at once; a refusal says why
    /// and the read puts the cell back.
    fn save_cell(&mut self, row: &str, column: usize, words: String) {
        let Some(open) = self.bot_panel.table_open.as_mut() else { return };
        let Some(page) = open.rows.as_mut() else { return };
        let Some(r) = page.rows.iter_mut().find(|r| r.id == row) else { return };
        let mut cells = r.cells.clone();
        if let Some(c) = cells.get_mut(column) {
            *c = words;
        }
        r.cells = cells.clone();
        let (api, id, row, query) = (self.api.clone(), open.id.clone(), row.to_owned(), open.search.text.trim().to_owned());
        let reread = self.api.clone();
        let (back_id, back_query) = (id.clone(), query.clone());
        self.act(async move {
            if let Err(e) = api.update_row(&id, &row, cells).await {
                // The grid goes back to what the server keeps before the refusal is shown.
                if let Ok(rows) = rows_of(&reread, &back_id, &back_query).await {
                    return Ok(Loaded::TableFailed(rows, back_query, format!("{e:#}")));
                }
                return Err(e);
            }
            Ok(Loaded::TableOpened(rows_of(&api, &id, &query).await?, query))
        });
    }

    fn add_row(&mut self) {
        self.commit_cell();
        let Some(open) = &self.bot_panel.table_open else { return };
        let Some(page) = &open.rows else { return };
        let (api, id, cells) = (self.api.clone(), open.id.clone(), vec![String::new(); page.table.columns.len()]);
        self.act(async move {
            let added = api.add_row(&id, cells).await?;
            Ok(Loaded::RowAdded(api.table_rows(&id, 0, SHOWN).await?, added.id))
        });
    }

    fn delete_row(&mut self, row: &str) {
        let Some(open) = self.bot_panel.table_open.as_mut() else { return };
        open.editing = None;
        if let Some(page) = open.rows.as_mut() {
            page.rows.retain(|r| r.id != row);
        }
        let (api, id, row, query) = (self.api.clone(), open.id.clone(), row.to_owned(), open.search.text.trim().to_owned());
        self.act(async move {
            api.delete_row(&id, &row).await?;
            Ok(Loaded::TableOpened(rows_of(&api, &id, &query).await?, query))
        });
        self.load_tables(self.bot_panel.bot.clone());
    }

    /// Saves the whole table as CSV in Downloads and shows it in the Finder.
    fn export_table(&self, id: &str, name: &str) {
        let (api, id, file) = (self.api.clone(), id.to_owned(), format!("{}.csv", name.replace(['/', ':', '\\'], "-")));
        self.act(async move {
            let csv = api.table_csv(&id).await?;
            let at = crate::cards::file_place("", &file, true).ok_or_else(|| anyhow::anyhow!(t!("slash_no_downloads")))?;
            std::fs::write(&at, csv)?;
            crate::system_open::reveal(&at)?;
            Ok(Loaded::Done)
        });
    }

    fn ask_delete_table(&mut self, id: &str) {
        let Some(t) = self.bot_panel.tables.as_ref().and_then(|l| l.iter().find(|t| t.id == id)) else { return };
        self.asking = Some(Ask::Yes {
            title: t!("tables_delete_title").into(),
            words: plural!("tables_delete_words", t.rows, name = t.name),
            yes: t!("tables_delete"),
            then: YesFor::DeleteTable(t.id.clone()),
        });
    }

    pub(crate) fn table_deleted(&self, id: String) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.act(async move {
            api.delete_table(&id).await?;
            Ok(Loaded::BotTables(bot.clone(), api.bot_tables(&bot).await?.tables))
        });
    }
}

fn kind_words(k: ColumnKind) -> &'static str {
    match k {
        ColumnKind::Text => t!("tables_kind_text"),
        ColumnKind::Number => t!("tables_kind_number"),
        ColumnKind::Date => t!("tables_kind_date"),
        ColumnKind::Checkbox => t!("tables_kind_checkbox"),
        ColumnKind::Choice => t!("tables_kind_choice"),
        ColumnKind::Unknown => "?",
    }
}

/// `2026-12-10` as `10.12.2026`; anything else as it is.
pub(crate) fn day(iso: &str) -> String {
    match iso.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2 => format!("{d}.{m}.{y}"),
        _ => iso.to_owned(),
    }
}

/// A number the way the language shown writes it (1.234,5 in Turkish, 1,234.5 in English), at most two decimals.
pub(crate) fn number(v: f64) -> String {
    // Rounded here, half away from zero: a person reads a half as rounding up, and a rounding to even would not.
    let rounded = (v * 100.0).round() / 100.0;
    // A value that rounds to nothing is 0, never "-0".
    crate::text::I18N.decimal(if rounded == 0.0 { 0.0 } else { rounded }, 2)
}

/// A cell as it is shown: a checkbox as a tick or a dash, a date the way the app writes dates.
fn shown(kind: ColumnKind, cell: &str) -> String {
    match (kind, cell) {
        (ColumnKind::Checkbox, "true") => t!("tables_yes").into(),
        (ColumnKind::Checkbox, "false") => t!("tables_no").into(),
        (ColumnKind::Date, c) => day(c),
        (ColumnKind::Number, c) => c.parse::<f64>().map_or_else(|_| c.to_owned(), number),
        (_, c) => c.to_owned(),
    }
}

pub(crate) fn section(p: &Pal, f: &BotPanel, list: &[BotTable]) -> El {
    let mut c = col().key("tables").w_full().gap(8.0).child(section_title(p, "t-tables", t!("tables_title"))).child(
        text(t!("tables_hint"))
            .font(type_::LABEL)
            .color(p.muted)
            .wrap(),
    );
    if list.is_empty() {
        return c.child(panels::faint(p, t!("tables_none")));
    }
    for t in list {
        let open = f.table_open.as_ref().filter(|o| o.id == t.id);
        let id = t.id.clone();
        let columns: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
        c = c.child(
            col()
                .key(format!("table-{}", t.id))
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(10.0)
                .radius(12.0)
                .border(1.0, if open.is_some() { p.border } else { p.border_muted })
                .child(
                    row()
                        .key(format!("table-head-{}", t.id))
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .role("button")
                        .label(t.name.clone())
                        .child(
                            col()
                                .key(format!("table-words-{}", t.id))
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(t.name.clone()).font(TextStyle::new(14.0, 600.0)).color(p.text).truncate())
                                .child(text(plural!("tables_head", t.rows, columns = columns.join(", "))).font(type_::LABEL).color(p.muted).truncate()),
                        )
                        .child(text(if open.is_some() { t!("tables_close") } else { t!("tables_open") }).font(type_::LABEL).color(p.muted))
                        .on_press(move |s: &mut Host| s.toggle_table(&id)),
                )
                .children(open.map(|o| grid(p, t, o))),
        );
    }
    c
}

/// The rows of a table, or the ones holding `query` when it has words.
async fn rows_of(api: &client::Api, id: &str, query: &str) -> anyhow::Result<TableRows> {
    if query.is_empty() { api.table_rows(id, 0, SHOWN).await } else { api.find_rows(id, query, SHOWN).await }
}

fn toolbar(p: &Pal, t: &BotTable, open: &TableOpen) -> El {
    let (csv_id, csv_name, delete_id) = (t.id.clone(), t.name.clone(), t.id.clone());
    let field = text_input(&open.search, type_::LABEL)
        .key(format!("grid-search-{}", t.id))
        .label(t!("tables_search"))
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.text)
        .placeholder(t!("tables_search"), p.faint)
        .on_edit(|s: &mut Host| match s.bot_panel.table_open.as_mut() {
            Some(open) => &mut open.search,
            None => &mut s.bot_panel.table_spare,
        })
        .on_input_change(|s: &mut Host, _: &mut Tx| s.load_rows());
    let search = row()
        .key(format!("grid-search-box-{}", t.id))
        .grow(1.0)
        .min_w(120.0)
        .h(32.0)
        .px(12.0)
        .gap(8.0)
        .radius(16.0)
        .center_y()
        .border(1.0, p.border_muted)
        .child(icon(&shell::SEARCH, 14.0).color(p.muted))
        .child(field);
    row()
        .key(format!("grid-tools-{}", t.id))
        .w_full()
        .gap(8.0)
        .center_y()
        .child(search)
        .child(button(p, &format!("table-add-{}", t.id), t!("tables_add_row"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.add_row()))
        .child(button(p, &format!("table-csv-{}", t.id), t!("tables_download"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.export_table(&csv_id, &csv_name)))
        .child(button(p, &format!("table-delete-{}", t.id), t!("tables_delete_title"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.ask_delete_table(&delete_id)))
}

fn grid(p: &Pal, t: &BotTable, open: &TableOpen) -> El {
    let Some(page) = &open.rows else {
        return col().key(format!("grid-{}", t.id)).w_full().gap(8.0).child(toolbar(p, t, open)).child(panels::faint(p, t!("tables_reading")));
    };
    let shown_cell = |key: String, words: String, head: bool| {
        el().key(key)
            .grow(1.0)
            .min_w(0.0)
            .px(8.0)
            .py(6.0)
            .child(text(words).font(if head { TextStyle::new(12.0, 600.0) } else { type_::LABEL }).color(if head { p.muted } else { p.text }).truncate())
    };
    let mut head = row().key(format!("grid-head-{}", t.id)).w_full().fill(shell::soft(p)).radius(8.0);
    for (i, c) in page.table.columns.iter().enumerate() {
        head = head.child(shown_cell(format!("grid-h-{}-{i}", t.id), c.name.clone(), true).label(format!("{} ({})", c.name, kind_words(c.kind))));
    }
    head = head.child(el().key(format!("grid-h-{}-end", t.id)).w(28.0));
    let mut body = col().key(format!("grid-body-{}", t.id)).w_full().child(head);
    if page.rows.is_empty() {
        let none = if open.search.text.trim().is_empty() { t!("tables_no_rows") } else { t!("palette_find_none") };
        body = body.child(el().key(format!("grid-empty-{}", t.id)).px(8.0).py(10.0).child(panels::faint(p, none)));
    }
    for r in &page.rows {
        let mut line = row().key(format!("grid-row-{}", r.id)).w_full().center_y().border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted);
        for (i, (c, words)) in page.table.columns.iter().zip(&r.cells).enumerate() {
            let editing = open.editing.as_ref().filter(|e| e.row == r.id && e.column == i);
            line = line.child(match editing {
                Some(e) => edit_cell(p, c, &r.id, i, e),
                None => {
                    let (row_id, kind) = (r.id.clone(), c.kind);
                    let words = shown(kind, words);
                    let label = format!("{}: {}", c.name, words);
                    shown_cell(format!("grid-c-{}-{i}", r.id), words, false)
                        .role("button")
                        .label(label)
                        .radius(6.0)
                        .hover(shell::soft(p))
                        .on_press(move |s: &mut Host, tx: &mut Tx| s.press_cell(&row_id, i, tx))
                }
            });
        }
        let gone = r.id.clone();
        line = line.child(
            el().key(format!("grid-del-{}", r.id))
                .w(28.0)
                .h(28.0)
                .radius(8.0)
                .center()
                .role("button")
                .label(t!("tables_delete_row"))
                .hover(shell::soft(p))
                .child(icon(&shell::TRASH, 14.0).color(p.faint))
                .on_press(move |s: &mut Host| s.delete_row(&gone)),
        );
        body = body.child(line);
    }
    let mut out = col()
        .key(format!("grid-{}", t.id))
        .w_full()
        .gap(8.0)
        .child(toolbar(p, t, open))
        .child(col().key(format!("grid-scroll-{}", t.id)).w_full().max_h(GRID_H).scroll(ScrollSpec { stick_bottom: false }).child(body));
    if let Some(found) = page.found {
        out = out.child(text(plural!("tables_found", found)).font(type_::LABEL).color(p.faint));
    } else if t.rows as usize > page.rows.len() {
        out = out.child(text(t!("tables_partial", shown = page.rows.len(), total = t.rows)).font(type_::LABEL).color(p.faint));
    }
    out
}

/// A cell open for writing: Return or leaving it saves, Escape drops what was written.
fn edit_cell(p: &Pal, c: &protocol::TableColumn, row: &str, column: usize, e: &CellEdit) -> El {
    let hint = match c.kind {
        ColumnKind::Date => t!("tables_date_hint").to_owned(),
        ColumnKind::Choice => c.options.join(" / "),
        _ => String::new(),
    };
    el().key(format!("grid-c-{row}-{column}"))
        .grow(1.0)
        .min_w(0.0)
        .px(4.0)
        .py(2.0)
        .child(
            text_input(&e.text, type_::LABEL)
                .key(cell_key(row, column))
                .label(c.name.clone())
                .single_line()
                .w_full()
                .px(4.0)
                .py(4.0)
                .radius(6.0)
                .border(1.0, p.border)
                .color(p.text)
                .placeholder(hint, p.faint)
                .on_edit(|s: &mut Host| match s.bot_panel.table_open.as_mut().and_then(|o| o.editing.as_mut()) {
                    Some(edit) => &mut edit.text,
                    None => &mut s.bot_panel.table_spare,
                })
                .on_input_key(|s: &mut Host, ev: &KeyEvent, tx: &mut Tx| {
                    if ev.key != Key::Escape {
                        return false;
                    }
                    if let Some(open) = s.bot_panel.table_open.as_mut() {
                        open.editing = None;
                    }
                    tx.instant();
                    true
                })
                .on_submit(|s: &mut Host, tx: &mut Tx| {
                    s.commit_cell();
                    tx.instant();
                })
                .on_focus_change(|s: &mut Host, focused: bool, _: &mut Tx| {
                    if !focused {
                        s.commit_cell();
                    }
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_is_written_the_way_the_app_shows_it_and_sent_the_way_the_server_keeps_it() {
        assert_eq!(editable(ColumnKind::Date, "2026-12-10"), "10.12.2026");
        assert_eq!(written(ColumnKind::Date, " 10.12.2026 "), "2026-12-10");
        assert_eq!(written(ColumnKind::Date, "5/1/2027"), "2027-01-05");
        assert_eq!(written(ColumnKind::Date, "2026-12-10"), "2026-12-10");
        assert_eq!(written(ColumnKind::Number, " 12.5 "), "12.5");
    }

    #[test]
    fn numbers_are_written_the_way_the_language_shown_writes_them() {
        crate::text::for_tests();
        assert_eq!(number(0.0), "0");
        assert_eq!(number(1234.5), "1.234,5");
        assert_eq!(number(1_234_567.0), "1.234.567");
        assert_eq!(number(-42.125), "-42,13");
        assert_eq!(number(3.0), "3");
        assert_eq!(number(0.004), "0");
        assert_eq!(number(-0.004), "0");
        // The same way of writing, read by an English reader.
        assert_eq!(rune_i18n::LocaleFormats::new("en").decimal(1234.5, 2), "1,234.5");
    }
}
