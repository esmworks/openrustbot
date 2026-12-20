//! A bot's tables: their columns and rows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a table column holds. A `choice` takes one of the column's `options`; a `date` is `YYYY-MM-DD`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    Text,
    Number,
    Date,
    Checkbox,
    Choice,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableColumn {
    pub name: String,
    pub kind: ColumnKind,
    /// The choices of a `choice` column; empty for the others.
    #[serde(default)]
    pub options: Vec<String>,
}

/// A table a bot keeps its own data in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotTable {
    pub id: String,
    pub bot: String,
    pub name: String,
    pub columns: Vec<TableColumn>,
    /// How many rows it has.
    pub rows: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/bots/{bot}/tables`: the bot's tables, by name.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotTables {
    pub tables: Vec<BotTable>,
}

/// One row, written for showing: a cell for each of the table's columns in their order. A number is written
/// plainly, a checkbox is `true` or `false`, an empty cell is empty.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<String>,
}

/// `GET /api/tables/{id}/rows?offset=&limit=&q=`: a page of a table's rows, the newest first; with `q`, of the rows whose
/// cells hold every word of it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableRows {
    pub table: BotTable,
    pub rows: Vec<TableRow>,
    /// With `q=`: how many rows hold every word looked for; the page is of those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<i64>,
}

/// `POST /api/tables/{id}/rows` and `PATCH /api/tables/{id}/rows/{row}`: a row's cells as the person writes them, one
/// for each column in the table's order (`true` or `false` for a checkbox, `YYYY-MM-DD` for a date, one of the options
/// for a choice). An empty one is an empty cell. Each is checked against its column as a bot's are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RowCells {
    pub cells: Vec<String>,
}

/// The row `POST /api/tables/{id}/rows` added.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RowAdded {
    pub id: String,
}
