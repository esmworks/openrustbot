//! Taking away what the bots install and leave behind, so their folders do not grow without end: a project's installed
//! packages (`node_modules`) and build output (`.next`), a package store kept beside a project, and the package
//! caches of the agents' homes (npm's and pnpm's), the shared one and those of single chats. All of them are made again by the next install, at the cost of a
//! download. A bot's own files, its cloned projects and anything that is not one of these stay.
//!
//! Something goes only when nothing in it has changed for [`QUIET`], its bot has no turn running and no computer on,
//! and it is inside the server's data folder: never a project folder of the person's, and the home's caches only when
//! the home is the server's own (in its container), not the person's on their own computer.
//!
//! What goes is first moved to a folder of its own and then deleted, so a bot that starts installing meanwhile never
//! finds half of it.

use crate::App;
use sqlx::Row;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// How long nothing in a folder must have changed before it goes.
pub const QUIET: Duration = Duration::from_secs(7 * 24 * 3600);
const EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRST: Duration = Duration::from_secs(10 * 60);
/// How deep in a bot's folder a project is looked for.
const DEPTH: usize = 10;
/// The caches in an agent's home, by their place in it: npm's and pnpm's store. Exact places, never a whole hidden
/// folder: `.config` and `.local` hold settings and sign-ins too.
const HOME_CACHES: [&str; 3] = [".npm/_cacache", ".local/share/pnpm/store", ".bun/install/cache"];
/// Where what goes waits to be deleted.
const TRASH: &str = ".upkeep-trash";

pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut wait = FIRST;
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(wait) => false,
                _ = stopping.wait_for(|s| *s) => true,
            };
            if stop {
                return;
            }
            wait = EVERY;
            if let Err(e) = sweep(&app).await {
                tracing::warn!("clearing the bots' installed packages failed: {e:#}");
            }
        }
    })
}

async fn sweep(app: &App) -> anyhow::Result<()> {
    let mut busy: HashSet<String> =
        sqlx::query("SELECT DISTINCT bot FROM turns WHERE status = 'running'").fetch_all(&app.hub.read).await?.iter().map(|r| r.get(0)).collect();
    let data = app.config.data_dir.clone();
    let bots: Vec<String> = match std::fs::read_dir(data.join("workspaces")) {
        Ok(entries) => entries.flatten().filter_map(|e| e.file_name().into_string().ok()).collect(),
        Err(_) => return Ok(()),
    };
    busy.extend(bots.into_iter().filter(|b| app.computers.is_running(b)));
    let home = engine::platform::home().filter(|h| owned_home(h, &data));
    let (gone, bytes) = tokio::task::spawn_blocking(move || {
        let paths = plan(&data, home.as_deref(), &busy, SystemTime::now());
        take_away(&data, &paths)
    })
    .await?;
    if gone > 0 {
        tracing::info!("cleared {gone} folders of installed packages and caches the bots had not used for a week, {} MB", bytes >> 20);
    }
    Ok(())
}

/// Whether `home` is the server's own: inside its data folder, as in its container, rather than the person's.
fn owned_home(home: &Path, data: &Path) -> bool {
    match (std::fs::canonicalize(home), std::fs::canonicalize(data)) {
        (Ok(h), Ok(d)) => h.starts_with(d),
        _ => false,
    }
}

/// The folders to take away now. `busy` names the bots in use; while any is, the shared home's caches stay too.
pub fn plan(data: &Path, home: Option<&Path>, busy: &HashSet<String>, now: SystemTime) -> Vec<PathBuf> {
    let quiet = |p: &Path| newest(p, 2).is_some_and(|t| now.duration_since(t).is_ok_and(|d| d >= QUIET));
    let mut found = vec![];
    if let Ok(entries) = std::fs::read_dir(data.join("workspaces")) {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            if busy.contains(&name) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let bot = entry.path();
            // A home that came over from Leaf Bot sits in the bot's folder with its caches.
            found.extend(HOME_CACHES.iter().map(|c| bot.join("home").join(c)).filter(|p| real_dir(p) && quiet(p)));
            walk(&bot, 0, &quiet, &mut found);
        }
    }
    if busy.is_empty() {
        if let Some(home) = home {
            found.extend(HOME_CACHES.iter().map(|c| home.join(c)).filter(|p| real_dir(p) && quiet(p)));
        }
        let mut homes = vec![];
        chat_homes(&data.join("private"), 0, &mut homes);
        for home in homes {
            // The chat's commands write in its home: a link they left there must not lead to another folder's caches.
            let Ok(real) = std::fs::canonicalize(&home) else { continue };
            found.extend(HOME_CACHES.iter().map(|c| real.join(c)).filter(|p| std::fs::canonicalize(p).is_ok_and(|at| at == *p) && real_dir(p) && quiet(p)));
        }
    }
    found
}

/// The homes of agents behind walls, in the private folders of the chats: `<chat>/home`, and deeper for a group chat's
/// bots and for a chat's runs in a session of their own (`<chat>/<bot>/routine/home`).
fn chat_homes(dir: &Path, depth: usize, homes: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if depth > 0 && entry.file_name() == "home" {
            homes.push(entry.path());
        } else if depth < 3 {
            chat_homes(&entry.path(), depth + 1, homes);
        }
    }
}

fn walk(dir: &Path, depth: usize, quiet: &dyn Fn(&Path) -> bool, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        // A link is not followed: it could lead out of the folder.
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".git" || (depth == 0 && name == "home") {
            continue;
        }
        if rebuilt(dir, &name, &path) {
            // The project's own files say when it was last installed too.
            if quiet(&path) && ["package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock"].iter().all(|f| !changed_lately(&dir.join(f), quiet)) {
                found.push(path);
            }
            continue;
        }
        if depth + 1 < DEPTH {
            walk(&path, depth + 1, quiet, found);
        }
    }
}

/// Whether `dir/name` is made again by an install: installed packages or build output beside a project's
/// `package.json`, or a package store by its shape. A folder of the same name with no project beside it stays.
fn rebuilt(dir: &Path, name: &str, path: &Path) -> bool {
    let project = dir.join("package.json").is_file();
    match name {
        "node_modules" | ".next" => project,
        _ => name.starts_with('.') && store(path),
    }
}

/// pnpm's store: `v<number>` holding `files`, which holds only folders named by two hex digits, the first two of the
/// hash of what each keeps. A folder that is only named alike (`v1/files` with someone's documents in it) is not one,
/// and is never taken for one: what is in it is not made again by an install.
fn store(path: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else { return false };
    entries.flatten().any(|e| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let numbered = name.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        numbered && hashed(&e.path().join("files"))
    })
}

/// A folder holding something, and only folders named by two lowercase hex digits.
fn hashed(files: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(files) else { return false };
    let mut any = false;
    for e in entries.flatten() {
        let name = e.file_name();
        let two_hex = name.len() == 2 && name.to_str().is_some_and(|n| n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        if !two_hex || !e.file_type().is_ok_and(|t| t.is_dir()) {
            return false;
        }
        any = true;
    }
    any
}

fn real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// A file that is there and changed within the quiet time.
fn changed_lately(file: &Path, quiet: &dyn Fn(&Path) -> bool) -> bool {
    file.exists() && !quiet(file)
}

/// When anything in `path`, down `depth` levels, last changed.
fn newest(path: &Path, depth: usize) -> Option<SystemTime> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let mut latest = meta.modified().ok()?;
    if depth > 0 && meta.is_dir() {
        for entry in std::fs::read_dir(path).ok()?.flatten() {
            if let Some(t) = newest(&entry.path(), depth - 1) {
                latest = latest.max(t);
            }
        }
    }
    Some(latest)
}

/// Moves each folder aside, then deletes it; gives how many went and their size.
fn take_away(data: &Path, paths: &[PathBuf]) -> (usize, u64) {
    let trash = data.join(TRASH);
    // What a stop cut short last time.
    let _ = std::fs::remove_dir_all(&trash);
    let (mut gone, mut bytes) = (0, 0);
    for (n, path) in paths.iter().enumerate() {
        if std::fs::create_dir_all(&trash).is_err() {
            break;
        }
        let aside = trash.join(n.to_string());
        if std::fs::rename(path, &aside).is_err() {
            continue;
        }
        bytes += size(&aside);
        if std::fs::remove_dir_all(&aside).is_ok() {
            gone += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&trash);
    (gone, bytes)
}

fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path).map(|e| e.flatten().map(|e| size(&e.path())).sum()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, rel: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    fn later() -> SystemTime {
        SystemTime::now() + QUIET + Duration::from_secs(3600)
    }

    fn rel(data: &Path, paths: Vec<PathBuf>) -> Vec<String> {
        let mut v: Vec<String> = paths.iter().map(|p| p.strip_prefix(data).unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn installed_packages_stores_and_caches_go_and_the_bots_own_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        for f in [
            "workspaces/b1/files/app/package.json",
            "workspaces/b1/files/app/node_modules/x/index.js",
            "workspaces/b1/files/app/.next/build.js",
            "workspaces/b1/files/app/src/main.ts",
            "workspaces/b1/files/clone/.git/HEAD",
            "workspaces/b1/files/clone/package.json",
            "workspaces/b1/files/clone/node_modules/y/index.js",
            "workspaces/b1/threads/t1/.pstore/v11/files/00/abc",
            "workspaces/b1/home/.npm/_cacache/index",
            "workspaces/b1/home/.config/chromium/Default/Cookies",
            // No project beside them: someone's own folders of these names.
            "workspaces/b1/files/notes/node_modules/list.md",
            "workspaces/b1/files/rust/target/debug/app",
            "workspaces/b1/files/pg/.data/v2/notes.md",
            // Named like a store, but someone's documents: what is in `files` is not a store's hashed folders.
            "workspaces/b1/files/report/.versions/v1/files/draft.md",
            "workspaces/b1/files/report/.history/v2/files/ab/notes.md",
            "workspaces/b1/files/report/.history/v2/files/drafts/a.md",
            "workspaces/b2/files/app/package.json",
            "workspaces/b2/files/app/node_modules/x/index.js",
            "home/.npm/_cacache/index",
            "home/.cache/ms-playwright/chrome",
        ] {
            put(data, f);
        }
        let home = data.join("home");
        let busy: HashSet<String> = ["b2".to_owned()].into();
        assert_eq!(
            rel(data, plan(data, Some(&home), &busy, later())),
            [
                "workspaces/b1/files/app/.next",
                "workspaces/b1/files/app/node_modules",
                "workspaces/b1/files/clone/node_modules",
                "workspaces/b1/home/.npm/_cacache",
                "workspaces/b1/threads/t1/.pstore",
            ],
            "b2 is in use, so it and the shared home keep theirs"
        );
        let idle = HashSet::new();
        let all = plan(data, Some(&home), &idle, later());
        assert!(all.iter().any(|p| p.ends_with("b2/files/app/node_modules")) && all.iter().any(|p| p.ends_with("home/.npm/_cacache")));
        assert!(plan(data, Some(&home), &idle, SystemTime::now()).is_empty(), "nothing goes before a week without change");
        assert!(!plan(data, None, &idle, later()).iter().any(|p| p.starts_with(&home)), "a home that is not the server's own stays");

        let (gone, _) = take_away(data, &all);
        assert_eq!(gone, all.len());
        assert!(!data.join("workspaces/b1/files/app/node_modules").exists() && data.join("workspaces/b1/files/app/src/main.ts").exists());
        assert!(data.join("workspaces/b1/files/clone/.git/HEAD").exists() && data.join("workspaces/b1/home/.config/chromium/Default/Cookies").exists());
        assert!(data.join("workspaces/b1/files/report/.versions/v1/files/draft.md").exists() && data.join("workspaces/b1/files/report/.history/v2/files/drafts/a.md").exists());
        assert!(!data.join(TRASH).exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_caches_in_the_homes_of_chats_behind_walls_go_too_when_no_bot_works() {
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap();
        for f in ["private/c1/home/.npm/_cacache/index", "private/c1/home/.config/keep", "private/g1/b1/routine/home/.bun/install/cache/x", "private/c2/elsewhere/_cacache/index"] {
            put(&data, f);
        }
        std::fs::create_dir_all(data.join("private/c2/home")).unwrap();
        std::os::unix::fs::symlink(data.join("private/c2/elsewhere"), data.join("private/c2/home/.npm")).unwrap();
        let idle = HashSet::new();
        assert_eq!(rel(&data, plan(&data, None, &idle, later())), ["private/c1/home/.npm/_cacache", "private/g1/b1/routine/home/.bun/install/cache"]);
        assert!(plan(&data, None, &["b1".to_owned()].into(), later()).is_empty(), "a bot at work may be installing from them");
        assert!(plan(&data, None, &idle, SystemTime::now()).is_empty());
    }

    #[test]
    fn a_project_installed_lately_keeps_its_packages() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        put(data, "workspaces/b1/files/app/package.json");
        put(data, "workspaces/b1/files/app/node_modules/x/index.js");
        let a_week_on = later();
        // The lockfile written just before the sweep looks: the project was installed again.
        let lock = data.join("workspaces/b1/files/app/pnpm-lock.yaml");
        std::fs::write(&lock, "x").unwrap();
        std::fs::File::options().write(true).open(&lock).unwrap().set_modified(a_week_on).unwrap();
        assert!(plan(data, None, &HashSet::new(), a_week_on).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let outside = dir.path().join("outside");
        put(&outside, "app/package.json");
        put(&outside, "app/node_modules/x.js");
        std::fs::create_dir_all(data.join("workspaces/b1")).unwrap();
        std::os::unix::fs::symlink(&outside, data.join("workspaces/b1/link")).unwrap();
        assert!(plan(&data, None, &HashSet::new(), later()).is_empty());
    }
}
