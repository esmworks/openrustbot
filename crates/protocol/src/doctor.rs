//! The server's check of its own data, and its repair.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a check of the server's own data came out.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DoctorStatus {
    #[default]
    Ok,
    Warn,
    Bad,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One check of `GET /api/doctor`: `stuck_turns`, `stale_cards`, `stray_folders`, `database` or `disk`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub id: String,
    pub status: DoctorStatus,
    /// How many were found.
    pub count: u64,
    /// For the folders, their size; for the disk, its free space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Whether `POST /api/doctor/repair` can mend what was found.
    pub repairable: bool,
}

/// `GET /api/doctor`, for a manager: the server's check of its own data.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
    /// Where a repair moved the folders left behind, in the data folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

/// `POST /api/doctor/repair`: the checks to repair, by id.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorRepair {
    pub checks: Vec<String>,
}
