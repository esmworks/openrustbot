//! A CLI the person installed on their computer themselves, which the desktop app's own server runs instead of
//! downloading the pinned one. On a computer that already has Claude Code or Codex, the server is then ready at once
//! rather than after hundreds of megabytes, and runs the program the person keeps up to date. OpenCode is looked for on
//! any server, as all its installs share one database.
//!
//! It is taken only once it starts and names its version, and only when that version is not known to break with the
//! server and is not older than the pinned one, which the server's reading of the CLI's output was tested against: a
//! broken install, or a program of the same name that is something else, leaves the pinned one to be downloaded as
//! before. Only the CLIs whose installed command is the same program as the pinned one are looked for.

use crate::{Pinned, blocked, parse_version};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long an installed CLI has to name its version.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// The command a person's install of the pinned CLI `name` is run by, for the CLIs that are looked for.
pub fn command(name: &str) -> Option<&'static str> {
    match name {
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "opencode" => Some("opencode"),
        _ => None,
    }
}

/// Whether an install of `name` at `version` may run in place of the pinned `pinned_version`.
pub fn acceptable(name: &str, version: &str, pinned_version: &str) -> bool {
    !blocked(name, version) && !older(version, pinned_version)
}

/// Whether `a` is an earlier `x.y.z` than `b`; a version that does not read as numbers counts as earlier.
fn older(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(str::parse::<u64>).collect::<Result<Vec<_>, _>>();
    match (parts(a), parts(b)) {
        (Ok(a), Ok(b)) => a < b,
        _ => true,
    }
}

/// The person's own install of `pinned` on the search path and its version, when it starts and may run in its place.
pub async fn find(pinned: &Pinned) -> Option<(PathBuf, String)> {
    let command = command(&pinned.name)?;
    let bin = on_path(command, std::env::var_os("PATH")?.as_os_str())?;
    let run = tokio::process::Command::new(&bin).arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let out = tokio::time::timeout(ANSWER_WITHIN, run).await.ok()?.ok().filter(|o| o.status.success())?;
    let version = parse_version(&String::from_utf8_lossy(&out.stdout))?;
    if !acceptable(&pinned.name, &version, &pinned.version) {
        tracing::info!(cli = %pinned.name, %version, pinned = %pinned.version, bin = %bin.display(), "the one installed on this computer is not used: it is older than the pinned one or known to break");
        return None;
    }
    Some((bin, version))
}

/// The first file named `command` in the folders of `path` that may be run; absolute, since a CLI is started in a
/// bot's folder.
fn on_path(command: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{command}.exe") } else { command.to_owned() };
    std::env::split_paths(path).filter(|dir| dir.is_absolute()).map(|dir| dir.join(&name)).find(|bin| runnable(bin))
}

#[cfg(unix)]
fn runnable(bin: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(bin).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(bin: &Path) -> bool {
    bin.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_runs_only_at_the_pinned_version_or_a_later_one() {
        assert!(acceptable("codex", "0.174.0", "0.174.0"));
        assert!(acceptable("claude", "2.1.346", "2.1.336"));
        assert!(acceptable("claude", "2.2.0", "2.1.336"));
        assert!(!acceptable("claude", "2.1.99", "2.1.336"), "2.1.99 is earlier than 2.1.336, though it reads larger as text");
        assert!(!acceptable("claude", "2.1", "2.1.336"));
    }

    #[test]
    fn only_the_clis_that_are_the_same_program_are_looked_for() {
        assert_eq!(command("claude"), Some("claude"));
        assert_eq!(command("codex"), Some("codex"));
        assert_eq!(command("opencode"), Some("opencode"));
        assert_eq!(command("antigravity"), None, "its installed command is agy, at another version line");
        assert_eq!(command("codezal"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_search_path_gives_the_first_file_that_may_be_run() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (plain, runs) = (dir.path().join("plain"), dir.path().join("runs"));
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::write(plain.join("claude"), "").unwrap();
        std::fs::write(runs.join("claude"), "").unwrap();
        std::fs::set_permissions(runs.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths(["relative", plain.to_str().unwrap(), runs.to_str().unwrap()]).unwrap();
        assert_eq!(on_path("claude", &path), Some(runs.join("claude")));
        assert_eq!(on_path("codex", &path), None);
    }
}
