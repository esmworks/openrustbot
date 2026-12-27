//! The home of a walled process whose user's own home lies in a hidden folder, as in the Docker image, where that home is
//! the server's data folder itself: a folder in the chat's private one, where the process writes as in any home. What it
//! needs of the user's own home reaches it there:
//!
//! - **What an engine keeps**, such as its sign-in: the folders the engine names, linked in at the same place.
//! - **Programs and Python packages installed for the bots** in `.local`: read, never changed. The server and other bots
//!   find programs there too, so a bot that could write there would have them run what it wrote. What the bot installs
//!   goes to its own `.local`, which comes first on its `PATH`.
//! - **The person's git settings**: their name for commits, their aliases. Read as the system's, so the bot's own win.
//! - **The person's own folders** (`Downloads` and the like), where the chat reaches the whole computer.
//!
//! Anything else in that home stays closed, as the server keeps its data there: what is opened is named here.

use crate::walls::moved_home;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The folders a person has in a home. The server names none of its own like these.
const PERSONS: &[&str] = &["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"];

/// Names the shared packages to Python, which reads such a file in the folder of the user's packages.
const PYTHON_LINK: &str = "shared-packages.pth";

/// What of the user's own home a chat gets in its place.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Kept<'a> {
    /// Folders the engine reads and writes, by their place in the home; made when they are not there.
    pub own: &'a [&'a str],
    /// Folders it only reads.
    pub read: &'a [&'a str],
    /// Whether the person's own folders are among them.
    pub persons: bool,
}

/// Variables of a process's environment.
pub(crate) type Env = Vec<(&'static str, OsString)>;

/// The home, with what the walls open for it and what tells programs of it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct UserHome {
    pub open: Vec<PathBuf>,
    pub readable: Vec<PathBuf>,
    pub env: Env,
}

/// Makes the home of a chat whose private folder is `private`, or `None` when `home`, the user's own, is not hidden.
pub(crate) fn prepare(hidden: &[PathBuf], home: Option<&Path>, private: &Path, kept: Kept<'_>) -> io::Result<Option<UserHome>> {
    let (Some(dir), Some(theirs)) = (moved_home(hidden, home, private), home) else { return Ok(None) };
    std::fs::create_dir_all(&dir)?;
    let mut out = UserHome { open: vec![dir.clone()], ..UserHome::default() };
    for rel in kept.own {
        std::fs::create_dir_all(theirs.join(rel))?;
        out.open.extend(link(theirs, &dir, rel)?);
    }
    for rel in kept.persons.then_some(PERSONS).into_iter().flatten() {
        out.open.extend(link(theirs, &dir, rel)?);
    }
    for rel in kept.read {
        out.readable.extend(link(theirs, &dir, rel)?);
    }
    out.readable.extend(programs(theirs));
    share_packages(theirs, &dir)?;
    if let Some(git) = git_settings(theirs, private)? {
        out.readable.extend(git_files(theirs));
        out.readable.push(git.clone());
        out.env.push(("GIT_CONFIG_SYSTEM", git.into_os_string()));
    }
    let own_programs = dir.join(".local").join("bin");
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(path) = std::env::join_paths(std::iter::once(own_programs).chain(std::env::split_paths(&path))) {
        out.env.push(("PATH", path));
    }
    out.env.push(("HOME", dir.into_os_string()));
    Ok(Some(out))
}

/// The person's git settings in `home`, which git stops at when it may not read them: their name for commits, their
/// aliases, what it ignores. The files alone, not the folder: git's credential store keeps its `credentials` there.
pub(crate) fn git_files(home: &Path) -> Vec<PathBuf> {
    let own = home.join(".config").join("git");
    vec![home.join(".gitconfig"), own.join("config"), own.join("ignore"), own.join("attributes")]
}

/// Writes the settings that lead git to those in `theirs`, in the private folder, which the bot does not write; `None`
/// when there are none.
fn git_settings(theirs: &Path, private: &Path) -> io::Result<Option<PathBuf>> {
    let files = git_files(theirs);
    if !files.iter().any(|f| f.is_file()) {
        return Ok(None);
    }
    let quoted = |p: &Path| format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\""));
    // This file stands in for the system's.
    let mut text = String::from("[include]\n\tpath = /etc/gitconfig\n");
    for file in files.iter().filter(|f| f.is_file()) {
        text += &match file.file_name().and_then(|n| n.to_str()) {
            Some("ignore") => format!("[core]\n\texcludesFile = {}\n", quoted(file)),
            Some("attributes") => format!("[core]\n\tattributesFile = {}\n", quoted(file)),
            _ => format!("[include]\n\tpath = {}\n", quoted(file)),
        };
    }
    let at = private.join("gitconfig");
    crate::write_private(&at, &text)?;
    Ok(Some(at))
}

/// The folders of `home` with programs installed for the bots: those on their `PATH`, and the ones these are links into,
/// as installers keep a program whole elsewhere in `.local`.
fn programs(home: &Path) -> Vec<PathBuf> {
    let local = home.join(".local");
    let bin = local.join("bin");
    let mut out = vec![bin.clone(), local.join("lib")];
    let Ok(real) = std::fs::canonicalize(&local) else { return out };
    for entry in std::fs::read_dir(&bin).into_iter().flatten().flatten() {
        let Some(rel) = std::fs::canonicalize(entry.path()).ok().and_then(|to| to.strip_prefix(&real).ok().map(Path::to_path_buf)) else { continue };
        // `share` holds other things beside the program's folder.
        let depth = if rel.starts_with("share") { 2 } else { 1 };
        let folder: PathBuf = rel.components().take(depth).collect();
        let folder = real.join(folder);
        if folder.is_dir() && !folder.ends_with("share") && !out.contains(&folder) {
            out.push(folder);
        }
    }
    out
}

/// Has Python find the packages installed for the bots, which it looks for in the home, after the chat's own.
fn share_packages(theirs: &Path, dir: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(theirs.join(".local/lib")).into_iter().flatten().flatten() {
        let (name, packages) = (entry.file_name(), entry.path().join("site-packages"));
        if !name.to_string_lossy().starts_with("python") || !packages.is_dir() {
            continue;
        }
        let Some(own) = folder_in(dir, &Path::new(".local/lib").join(&name).join("site-packages"))? else { continue };
        // Only a new file: one that is there may be a link the bot made.
        match std::fs::File::options().write(true).create_new(true).open(own.join(PYTHON_LINK)) {
            Ok(mut file) => io::Write::write_all(&mut file, format!("{}\n", packages.display()).as_bytes())?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Links the folder `rel` of the home `theirs` to the same place in the chat's home `dir`, and gives the folder when it
/// may be opened: it is there, and is the home's own rather than a link, which could lead anywhere in the data.
fn link(theirs: &Path, dir: &Path, rel: &str) -> io::Result<Option<PathBuf>> {
    let target = theirs.join(rel);
    let Ok(real) = std::fs::canonicalize(&target) else { return Ok(None) };
    if !real.is_dir() || real != std::fs::canonicalize(theirs)?.join(rel) {
        return Ok(None);
    }
    let rel = Path::new(rel);
    let (Some(parent), Some(name)) = (folder_in(dir, rel.parent().unwrap_or(Path::new("")))?, rel.file_name()) else { return Ok(Some(target)) };
    let at = parent.join(name);
    // An empty folder in its place was made before there was anything to link to.
    if std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir(&at);
    }
    match crate::platform::symlink(&target, &at) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if std::fs::read_link(&at).ok().as_deref() != Some(&*target) {
                tracing::warn!(at = %at.display(), "the chat has its own in place of the shared {}", target.display());
            }
        }
        done => done?,
    }
    Ok(Some(target))
}

/// The folder `rel` in the chat's home, made when it is not there; `None` where something else is in its way. The bot
/// writes in that home: a link it left there must not lead the server elsewhere.
fn folder_in(dir: &Path, rel: &Path) -> io::Result<Option<PathBuf>> {
    let mut at = dir.to_path_buf();
    for part in rel.components() {
        let Component::Normal(name) = part else { return Ok(None) };
        at.push(name);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::create_dir(&at)?,
            Err(e) => return Err(e),
        }
    }
    Ok(Some(at))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn put(at: &Path, text: &str) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn var(home: &UserHome, name: &str) -> String {
        home.env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string_lossy().into_owned()).unwrap_or_default()
    }

    #[test]
    fn a_home_that_is_not_hidden_stays() {
        let dir = tempfile::tempdir().unwrap();
        let (home, data) = (dir.path().join("me"), dir.path().join("me/.local/share/data"));
        std::fs::create_dir_all(&data).unwrap();
        assert_eq!(prepare(std::slice::from_ref(&data), Some(&home), &data.join("private/c"), Kept::default()).unwrap(), None);
    }

    #[test]
    fn only_what_is_named_of_the_user_s_home_is_opened_and_none_of_its_programs_for_writing() {
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
        put(&data.join("Downloads/a.xlsx"), "theirs");
        put(&data.join(".agent/login"), "in");
        put(&data.join(".local/share/tool/v1/tool"), "");
        std::fs::create_dir_all(data.join(".local/bin")).unwrap();
        crate::platform::symlink(&data.join(".local/share/tool/v1/tool"), &data.join(".local/bin/tool")).unwrap();
        // A link in the home could lead to anything in the data.
        crate::platform::symlink(&data.join("private"), &data.join("Documents")).unwrap();
        let private = data.join("private/c");
        let kept = Kept { own: &[".agent", ".config/agent"], read: &[], persons: true };
        let home = prepare(std::slice::from_ref(&data), Some(&data), &private, kept).unwrap().unwrap();
        let own = private.join("home");
        assert_eq!(home.open, [own.clone(), data.join(".agent"), data.join(".config/agent"), data.join("Downloads")]);
        assert_eq!(home.readable, [data.join(".local/bin"), data.join(".local/lib"), data.join(".local/share/tool")]);
        assert_eq!(std::fs::read_to_string(own.join(".agent/login")).unwrap(), "in");
        assert_eq!(std::fs::read_to_string(own.join("Downloads/a.xlsx")).unwrap(), "theirs");
        assert!(std::fs::symlink_metadata(own.join("Documents")).is_err());
        assert_eq!(var(&home, "HOME"), own.display().to_string());
        assert!(var(&home, "PATH").starts_with(&format!("{}:", own.join(".local/bin").display())));
        assert_eq!(var(&home, "GIT_CONFIG_SYSTEM"), "", "there are no git settings to lead to");
        // Again, and for a chat that does not reach the whole computer.
        let less = prepare(std::slice::from_ref(&data), Some(&data), &private, Kept { persons: false, ..kept }).unwrap().unwrap();
        assert!(!less.open.contains(&data.join("Downloads")));
    }

    #[test]
    fn a_link_the_bot_left_in_its_home_does_not_lead_the_server_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
        std::fs::create_dir_all(data.join(".local/lib/python3.13/site-packages")).unwrap();
        let (own, other) = (data.join("private/c/home"), data.join("workspaces/other"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        for name in [".config", ".local"] {
            crate::platform::symlink(&other, &own.join(name)).unwrap();
        }
        prepare(std::slice::from_ref(&data), Some(&data), &data.join("private/c"), Kept { own: &[".config/agent"], ..Kept::default() }).unwrap();
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
    }

    #[test]
    fn python_and_git_find_what_the_person_set_up_and_the_chat_s_own_wins() {
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
        put(&data.join(".local/lib/python3.13/site-packages/shared.py"), "");
        put(&data.join(".gitconfig"), "[user]\n\tname = Ada\n\temail = ada@example.invalid\n");
        let home = prepare(std::slice::from_ref(&data), Some(&data), &data.join("private/c"), Kept::default()).unwrap().unwrap();
        let own = data.join("private/c/home");
        let named = std::fs::read_to_string(own.join(".local/lib/python3.13/site-packages").join(PYTHON_LINK)).unwrap();
        assert_eq!(named.trim(), data.join(".local/lib/python3.13/site-packages").display().to_string());
        assert!(home.readable.contains(&data.join(".gitconfig")) && home.readable.contains(&data.join("private/c/gitconfig")));
        let git = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            cmd.args(args).current_dir(&data).env_remove("GIT_CONFIG_GLOBAL").env_remove("XDG_CONFIG_HOME").envs(home.env.iter().map(|(k, v)| (*k, v)));
            let out = cmd.output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        assert_eq!(git(&["config", "user.name"]), "Ada");
        git(&["config", "--global", "user.name", "Bot"]);
        assert_eq!((git(&["config", "user.name"]), git(&["config", "user.email"])), ("Bot".into(), "ada@example.invalid".into()));
    }
}
