//! The server's own check of its data, for a manager: what a crash, a task that died or a full disk can leave wrong,
//! and the repairs that lose nothing.
//!
//! - A turn marked running that no runner holds, and a card waiting outside any running turn, are ended as a restart
//!   would end them.
//! - A folder whose bot or chat is gone is moved aside into `doctor-trash` in the data folder, never deleted: only
//!   folders named by an id, under the parents that hold them, untouched for an hour (a day for a one-off scratch
//!   folder), so nothing being made is moved.
//! - Events of scripts that no routine could take (`trigger_spool`) are moved there too.
//! - The database is read with `PRAGMA quick_check`, and the free space under the data folder is measured; neither is
//!   repaired here.
//!
//! Nothing runs on a timer: a manager asks, and a repair is written to the access log.

use crate::App;
use crate::hub::Unheld;
use crate::access::Caller;
use crate::api::{AppState, Body, Failure, body, is_admin, who_is};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use i18n::Key;
use protocol::{DoctorCheck, DoctorRepair, DoctorReport, DoctorStatus, ErrorCode};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Where moved folders go, in the data folder.
pub const TRASH: &str = "doctor-trash";
/// How long a folder must have stood untouched before it counts as left behind.
const QUIET: Duration = Duration::from_secs(3600);
/// A one-off scratch folder (`private/ask-…`) belongs to a call that takes minutes; one a day old was left by a crash.
const SCRATCH_QUIET: Duration = Duration::from_secs(86_400);
const SCRATCH_PREFIXES: [&str; 6] = ["ask-", "models-", "plan-", "review-", "forget-", "opencode-sync-"];
/// Free space under which the data folder is short of room, and under which it is about to fill.
const DISK_LOW: u64 = 2 * 1024 * 1024 * 1024;
const DISK_CRITICAL: u64 = 300 * 1024 * 1024;
/// The most entries one folder's size is counted over; a bigger one shows as at least that.
const SIZE_ENTRIES: usize = 20_000;

/// The parents whose children are named by a bot's id or a chat's.
#[derive(Clone, Copy)]
enum Owner {
    Bot,
    Chat,
}
const PARENTS: [(&str, Owner); 5] = [
    ("workspaces", Owner::Bot),
    ("group-workspaces", Owner::Chat),
    ("desk-workspaces", Owner::Chat),
    ("guest-workspaces", Owner::Chat),
    ("private", Owner::Chat),
];

fn check(id: &str, status: DoctorStatus, count: u64, bytes: Option<u64>, repairable: bool) -> DoctorCheck {
    DoctorCheck { id: id.into(), status, count, bytes, repairable: repairable && count > 0 }
}

fn warn_if(n: usize) -> DoctorStatus {
    if n > 0 { DoctorStatus::Warn } else { DoctorStatus::Ok }
}

/// The folders left behind, with their sizes.
async fn strays(app: &App) -> anyhow::Result<Vec<(PathBuf, u64)>> {
    let bots: HashSet<String> = sqlx::query_scalar("SELECT id FROM bots").fetch_all(&app.hub.read).await?.into_iter().collect();
    let chats: HashSet<String> = sqlx::query_scalar("SELECT id FROM chats").fetch_all(&app.hub.read).await?.into_iter().collect();
    let data = app.config.data_dir.clone();
    Ok(tokio::task::spawn_blocking(move || find_strays(&data, &bots, &chats, SystemTime::now())).await?)
}

fn find_strays(data: &Path, bots: &HashSet<String>, chats: &HashSet<String>, now: SystemTime) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    for (parent, owner) in PARENTS {
        let Ok(entries) = std::fs::read_dir(data.join(parent)) else { continue };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if !kind.is_dir() || name.starts_with('.') {
                continue;
            }
            let scratch = parent == "private" && SCRATCH_PREFIXES.iter().any(|p| name.starts_with(p));
            let known = match owner {
                Owner::Bot => bots.contains(&name),
                Owner::Chat => chats.contains(&name),
            };
            // Only a name that is an id: a folder of another kind is not this check's to judge.
            if known || (!scratch && uuid::Uuid::parse_str(&name).is_err()) {
                continue;
            }
            let quiet = if scratch { SCRATCH_QUIET } else { QUIET };
            let age = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| now.duration_since(t).ok());
            if age.is_none_or(|a| a < quiet) {
                continue;
            }
            out.push((e.path(), size(&e.path())));
        }
    }
    out
}

fn size(dir: &Path) -> u64 {
    let (mut total, mut seen, mut stack) = (0, 0, vec![dir.to_path_buf()]);
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            seen += 1;
            if seen > SIZE_ENTRIES {
                return total;
            }
            match e.file_type() {
                Ok(k) if k.is_dir() => stack.push(e.path()),
                Ok(k) if k.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// Free bytes under the data folder; none where it cannot be read.
pub(crate) fn free_space(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        rustix::fs::statvfs(dir).ok().map(|s| s.f_bavail.saturating_mul(s.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// Looks without changing anything.
pub async fn report(app: &App) -> anyhow::Result<DoctorReport> {
    let (turns, cards) = app.hub.unheld(Unheld::Count).await?;
    let strays = strays(app).await?;
    let quick: String = sqlx::query_scalar("PRAGMA quick_check").fetch_one(&app.hub.read).await.unwrap_or_else(|e| e.to_string());
    let free = free_space(&app.config.data_dir);
    let refused = crate::trigger_spool::refused(&app.config.data_dir);
    let disk = match free {
        Some(f) if f < DISK_CRITICAL => DoctorStatus::Bad,
        Some(f) if f < DISK_LOW => DoctorStatus::Warn,
        _ => DoctorStatus::Ok,
    };
    let checks = vec![
        check("stuck_turns", warn_if(turns), turns as u64, None, true),
        check("stale_cards", warn_if(cards), cards as u64, None, true),
        check("stray_folders", warn_if(strays.len()), strays.len() as u64, Some(strays.iter().map(|(_, b)| b).sum()), true),
        check("refused_events", warn_if(refused), refused as u64, None, true),
        check("database", if quick == "ok" { DoctorStatus::Ok } else { DoctorStatus::Bad }, u64::from(quick != "ok"), None, false),
        check("disk", disk, 0, free, false),
    ];
    Ok(DoctorReport { checks, moved_to: None })
}

/// Repairs what `ids` name, of the checks that can be: turns and cards ended, folders moved aside. Then looks again.
/// Returns the report and what was done, as `check:count`, for the access log.
pub async fn repair(app: &App, ids: &[String]) -> anyhow::Result<(DoctorReport, Vec<String>)> {
    let wants = |id: &str| ids.iter().any(|i| i == id);
    let mut done = vec![];
    if wants("stuck_turns") || wants("stale_cards") {
        let (turns, cards) = app.hub.unheld(Unheld::End).await?;
        // Both go together: a card is ended with the turn it waited in.
        if turns > 0 {
            done.push(format!("stuck_turns:{turns}"));
        }
        if cards > 0 {
            done.push(format!("stale_cards:{cards}"));
        }
    }
    let mut moved_to = None;
    if wants("stray_folders") {
        let found = strays(app).await?;
        if !found.is_empty() {
            let stamp = jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string();
            let data = app.config.data_dir.clone();
            let trash = data.join(TRASH).join(&stamp);
            let to = trash.clone();
            let moved = tokio::task::spawn_blocking(move || -> anyhow::Result<usize> {
                let mut moved = 0;
                for (path, _) in found {
                    let Ok(rel) = path.strip_prefix(&data) else { continue };
                    let target = to.join(rel);
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    match std::fs::rename(&path, &target) {
                        Ok(()) => moved += 1,
                        Err(e) => tracing::warn!(path = %path.display(), "cannot move a folder left behind: {e}"),
                    }
                }
                Ok(moved)
            })
            .await??;
            if moved > 0 {
                moved_to = Some(format!("{TRASH}/{stamp}"));
                done.push(format!("stray_folders:{moved}"));
            }
        }
    }
    if wants("refused_events") {
        let stamp = jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string();
        let moved = crate::trigger_spool::clear_refused(&app.config.data_dir, &app.config.data_dir.join(TRASH).join(&stamp))?;
        if moved > 0 {
            moved_to = Some(format!("{TRASH}/{stamp}"));
            done.push(format!("refused_events:{moved}"));
        }
    }
    let mut out = report(app).await?;
    out.moved_to = moved_to;
    Ok((out, done))
}

pub(crate) async fn get_report(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<DoctorReport>, Failure> {
    if !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    Ok(Json(report(&app).await?))
}

pub(crate) async fn post_repair(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<DoctorRepair>) -> Result<Json<DoctorReport>, Failure> {
    let asked = body(b)?;
    if !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    let (out, done) = repair(&app, &asked.checks).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "doctor.repaired", "server", out.moved_to.as_deref(), &done).await;
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_folders_named_by_a_gone_id_are_left_behind() {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let data = dir.path();
        let (gone, kept, chat) = (uuid::Uuid::now_v7().to_string(), uuid::Uuid::now_v7().to_string(), uuid::Uuid::now_v7().to_string());
        for path in [
            format!("workspaces/{gone}"),
            format!("workspaces/{kept}"),
            "workspaces/not-an-id".into(),
            "workspaces/.upkeep-trash".into(),
            format!("private/{chat}"),
            format!("private/{chat}-x"),
            "private/ask-123".into(),
        ] {
            std::fs::create_dir_all(data.join(path)).unwrap_or_else(|_| unreachable!());
        }
        std::fs::write(data.join(format!("workspaces/{gone}/a.txt")), "hello").unwrap_or_else(|_| unreachable!());
        let bots = HashSet::from([kept.clone()]);
        let chats = HashSet::from([chat.clone()]);
        // Just made: nothing counts yet.
        assert!(find_strays(data, &bots, &chats, SystemTime::now()).is_empty());
        // Two hours on: the gone bot's folder; a day on, the scratch folder too.
        let later = SystemTime::now() + Duration::from_secs(7200);
        let found: Vec<String> = find_strays(data, &bots, &chats, later).iter().map(|(p, _)| p.strip_prefix(data).unwrap_or(p).display().to_string()).collect();
        assert_eq!(found, [format!("workspaces/{gone}")]);
        assert_eq!(find_strays(data, &bots, &chats, later).first().map(|(_, b)| *b), Some(5));
        let day = SystemTime::now() + Duration::from_secs(2 * 86_400);
        assert_eq!(find_strays(data, &bots, &chats, day).len(), 2);
    }
}
