//! Where a chat's agent works. A bot works in a folder of its own on the server (`workspaces/<bot>`), where its skills
//! and the files sent to it are kept. Its owner can give it a project folder instead, a folder of theirs on the
//! server's computer; the bot then works there in the owner's own chats, so the project's instructions, its git
//! repository and its relative paths are the agent's, and an engine that keeps the agent to its working folder (Codex's
//! sandbox) keeps it to the project. Its own folder stays reachable beside it.
//!
//! Each person also has a shared folder (`shared/<person>`) that all their own bots reach, to hand files from one bot
//! to another. Someone else's bot, and a group chat, are given neither: the project and the shared folder are the
//! owner's.
//!
//! A project folder is a folder the bot reads and writes whole, so it may not be the root, the home folder or a folder
//! holding either, the server's data folder or anything around it, nor a folder of the home that keeps keys and
//! sign-ins. It is set only by one who runs or administers the server, since it names a place on that computer.

use crate::hub::ChatRow;
use i18n::{Key, Text};
use anyhow::{Context, bail};
use std::path::{Path, PathBuf};

/// Folders of the home that keep keys, other tools' sign-ins and settings.
const PRIVATE: &[&str] = &[
    ".ssh", ".aws", ".gnupg", ".kube", ".docker", ".config", ".local", ".npm", ".azure", ".claude", ".codex", ".codezal",
    ".netrc", ".password-store", "Library",
];

/// The bot's own folder.
pub fn bot_dir(data_dir: &Path, bot: &str) -> PathBuf {
    data_dir.join("workspaces").join(bot)
}

/// The folder a group chat's agents work in, the only one they reach: the bot's own and the owner's are not theirs to
/// open to the other people in the chat.
pub fn group_dir(data_dir: &Path, chat: &str) -> PathBuf {
    data_dir.join("group-workspaces").join(chat)
}

/// The folder the bots of a group chat share at their desks (`group_chats::desks`). Not [`group_dir`]: what they put
/// here may hold what is the owner's alone, and the bots work in that one once others are in the chat.
pub fn desks_dir(data_dir: &Path, chat: &str) -> PathBuf {
    data_dir.join("desk-workspaces").join(chat)
}

/// The folder the bot works in while it talks with someone else than its people.
pub fn guest_dir(data_dir: &Path, chat: &str) -> PathBuf {
    data_dir.join("guest-workspaces").join(chat)
}

/// Where the files sent in `chat` are handed to its agent, which must reach them: a group chat's own folder, otherwise
/// the bot's, beside the files sent to it before. And whether that is the agent's working folder, which a path in the
/// prompt may be relative to; in a project it is not.
pub fn attachments_home(data_dir: &Path, chat: &ChatRow) -> (PathBuf, bool) {
    if chat.group {
        return (group_dir(data_dir, &chat.id), true);
    }
    let own = bot_dir(data_dir, &chat.bot.id);
    let working = place(data_dir, chat).workdir == own;
    (own, working)
}

/// The folder all of `person`'s own bots share.
pub fn shared_dir(data_dir: &Path, person: &str) -> PathBuf {
    data_dir.join("shared").join(person)
}

/// The project folder written as `written`, as the system sees it, or why it cannot be one. `~` is the home.
pub fn check(written: &str, home: &Path, data_dir: &Path) -> Result<PathBuf, Text> {
    let written = written.trim();
    let path = match written.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(written),
    };
    if !path.is_absolute() {
        return Err(Key::ProjectDirRelative.into());
    }
    let dir = match std::fs::canonicalize(&path) {
        Ok(dir) if dir.is_dir() => dir,
        _ => return Err(Text::with(Key::ProjectDirMissing, [("dir", path.display().to_string())])),
    };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (home, data) = (real(home), real(data_dir));
    if dir.parent().is_none() || home.starts_with(&dir) {
        return Err(Key::ProjectDirTooWide.into());
    }
    if dir.starts_with(&data) || data.starts_with(&dir) {
        return Err(Key::ProjectDirData.into());
    }
    if PRIVATE.iter().any(|p| dir.starts_with(home.join(p))) {
        return Err(Key::ProjectDirPrivate.into());
    }
    Ok(dir)
}

/// Where a chat's agent works, and the other folders it is given.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub workdir: PathBuf,
    /// Reachable beside the working folder: the bot's own when it works in a project, and its owner's shared folder.
    pub extra: Vec<PathBuf>,
    /// What the agent is told of them; none when it works in its own folder with nothing beside it.
    pub note: Option<String>,
}

/// Whether `chat`'s agent reaches the whole computer rather than its folders (`engine::reach`): a bot with full
/// access, in its owner's own chat, whose owner runs or administers the server and did not keep it to its folders.
/// A group's, a guest's or someone else's chat, one that may only look and a routine run that words from outside
/// started stay in their folders: the bot is not only its owner's tool there. A bot that asks first reaches it too;
/// its owner lets each step through.
pub fn whole_computer(app: &crate::App, chat: &ChatRow, held: bool) -> bool {
    let owners = chat.bot.owner.as_deref().is_none_or(|o| o == chat.owner);
    let manages = chat.owner == app.owner.id || app.hub.manages_server(&chat.owner);
    owners && manages && !held && !chat.group && chat.guest.is_none() && !chat.bot.folder_only
}

/// Where `chat`'s agent works. A group chat is not given one of these: it works in a folder of its own.
pub fn place(data_dir: &Path, chat: &ChatRow) -> Place {
    let own = bot_dir(data_dir, &chat.bot.id);
    // The bot is its owner's, in the owner's own chat.
    if !chat.of_owner() {
        return Place { workdir: own, extra: vec![], note: None };
    }
    let shared = shared_dir(data_dir, &chat.owner);
    if let Some(copy) = &chat.worktree {
        return copy.place(own, shared);
    }
    let project = chat.bot.project_dir.as_deref().map(PathBuf::from).filter(|d| d.is_dir());
    let note = locations(project.as_deref(), &own, &shared);
    match project {
        Some(project) => Place { workdir: project, extra: vec![own, shared], note: Some(note) },
        None => Place { workdir: own, extra: vec![shared], note: Some(note) },
    }
}

/// The most folders a bot keeps as they are.
const LOCKED_MAX: usize = 20;

/// The folders a bot is to read but change nothing in, as written: full paths, each once, at most [`LOCKED_MAX`]. A
/// folder that is not there yet is taken as written, so one made later is kept too.
pub fn locked(written: &[String]) -> Result<Vec<String>, i18n::Text> {
    let mut out: Vec<String> = Vec::new();
    for w in written {
        let w = w.trim().trim_end_matches('/');
        if w.is_empty() {
            continue;
        }
        if !w.starts_with('/') || w.split('/').any(|part| part == "..") || w.chars().any(char::is_control) {
            return Err(i18n::Text::with(i18n::Key::LockedDirRelative, [("dir", w.to_owned())]));
        }
        let dir = Path::new(w).canonicalize().map(|d| d.display().to_string()).unwrap_or_else(|_| w.to_owned());
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    if out.len() > LOCKED_MAX {
        return Err(i18n::Key::LockedDirTooMany.into());
    }
    Ok(out)
}

/// What the bot is told of the folders it keeps as they are.
pub fn locked_note(dirs: &[String]) -> Option<String> {
    (!dirs.is_empty()).then(|| {
        format!("You may read these folders but change nothing in them, not by a command either; a change there is refused:\n{}", dirs.iter().map(|d| format!("- {d}")).collect::<Vec<_>>().join("\n"))
    })
}

/// The folders `chat`'s agent reaches: where it works and the folders beside it, at a desk of a group chat also the
/// one its bots share.
pub async fn reachable(app: &crate::App, chat: &ChatRow) -> Vec<PathBuf> {
    if chat.group {
        // Not the bot's own folder or its owner's: a file named there would go out to the chat's other people.
        return vec![group_dir(&app.config.data_dir, &chat.id)];
    }
    let place = crate::group_chats::desks::place(app, chat).await;
    std::iter::once(place.workdir).chain(place.extra).collect()
}

/// The file `written` names for the caller's agent, which must be in a folder it reaches (a tool given a path by the
/// bot opens only what the bot itself could), opened. The path is checked, then each folder on the way is opened
/// without following a link: a folder the agent swaps for a link after the check cannot lead the read out of its
/// folders, as opening the checked path again by name would. The path checked comes with it, for the file's name.
pub async fn agent_open(app: &crate::App, caller: &crate::mcp::Caller, written: &str) -> anyhow::Result<(PathBuf, std::fs::File)> {
    let chat = anyhow::Context::context(app.hub.chat(&caller.chat).await?, "this chat is gone")?;
    let roots = reachable(app, &chat).await;
    let real = resolve(written, &roots)?;
    let file = open_inside(written, &real, &roots)?;
    Ok((real, file))
}

/// Up to `max` bytes of `file`, and whether it held more: read from what was opened, so it cannot grow between a
/// check of its size and the read.
pub async fn read_up_to(file: std::fs::File, max: u64) -> std::io::Result<(Vec<u8>, bool)> {
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    tokio::fs::File::from_std(file).take(max.saturating_add(1)).read_to_end(&mut bytes).await?;
    let more = u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max;
    bytes.truncate(usize::try_from(max).unwrap_or(usize::MAX));
    Ok((bytes, more))
}

#[cfg(unix)]
fn open_inside(written: &str, real: &Path, roots: &[PathBuf]) -> anyhow::Result<std::fs::File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let found = roots.iter().filter_map(|r| r.canonicalize().ok()).find_map(|root| {
        let rest = real.strip_prefix(&root).ok()?.to_path_buf();
        Some((root, rest))
    });
    let Some((root, rest)) = found else {
        bail!("{written} is outside your folders; only a file in your working folder or the folders beside it can be read.");
    };
    let parts: Vec<_> = rest.components().collect();
    let Some((last, folders)) = parts.split_last() else { bail!("{written} is not a file.") };
    let changed = |_| anyhow::anyhow!("{written} changed while it was being opened; it was not read.");
    let mut dir = open(&root, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
    for part in folders {
        dir = openat(&dir, part.as_os_str(), OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()).map_err(changed)?;
    }
    // Not held up by a pipe put in the file's place: what is opened is read only when it is a file.
    let fd = openat(&dir, last.as_os_str(), OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).map_err(changed)?;
    let file = std::fs::File::from(fd);
    if !file.metadata()?.is_file() {
        bail!("{written} is not a file.");
    }
    Ok(file)
}

/// Writes `bytes` as the file at `rest` under `root`, making the folders on the way. Each folder is made and opened
/// without following a link, and a link in the file's place is taken away rather than written through: the agent
/// works in `root`, and a link it put there must not lead what the server writes out of it.
pub async fn write_inside(root: PathBuf, rest: Vec<String>, bytes: Vec<u8>) -> anyhow::Result<PathBuf> {
    tokio::task::spawn_blocking(move || write_inside_now(&root, &rest, &bytes)).await?
}

/// Writes `bytes` as a new file in `folders` under `root`, made and opened as [`write_inside`] does, named `name` or,
/// when something by that name is there, `name-2`, `name-3`… before its extension. Nothing there is written over or
/// through, a link included, and two writes at the same time never take the same name.
pub async fn write_new_inside<B: AsRef<[u8]> + Send + 'static>(root: PathBuf, folders: Vec<String>, name: String, bytes: B) -> anyhow::Result<PathBuf> {
    tokio::task::spawn_blocking(move || write_new_inside_now(&root, &folders, &name, bytes.as_ref())).await?
}

/// `name`, then `name-2`, `name-3`… before its extension.
fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{n}.{ext}"),
        _ => format!("{name}-{n}"),
    }
}

/// The names in a path under a folder: none empty, none leading out of it.
fn check_names(names: &[String]) -> anyhow::Result<()> {
    if names.iter().any(|p| p.is_empty() || p == "." || p == ".." || p.contains('/')) {
        bail!("{} is not a name inside a folder", names.join("/"));
    }
    Ok(())
}

/// The folder at `folders` under `root`, each made and opened without following a link, and its path.
#[cfg(unix)]
fn folder_inside(root: &Path, folders: &[String]) -> anyhow::Result<(rustix::fd::OwnedFd, PathBuf)> {
    use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
    check_names(folders)?;
    std::fs::create_dir_all(root).with_context(|| format!("make {}", root.display()))?;
    let mut dir = open(root, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
    let mut path = root.to_path_buf();
    for part in folders {
        path.push(part);
        match mkdirat(&dir, part.as_str(), Mode::from_raw_mode(0o755)) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(e).with_context(|| format!("make {}", path.display())),
        }
        dir = openat(&dir, part.as_str(), OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
            .with_context(|| format!("{} is not a folder", path.display()))?;
    }
    Ok((dir, path))
}

#[cfg(unix)]
fn write_new_inside_now(root: &Path, folders: &[String], name: &str, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::io::Write;
    check_names(&[name.to_owned()])?;
    let (dir, path) = folder_inside(root, folders)?;
    for n in 1..=1000 {
        let candidate = numbered(name, n);
        // With EXCL the name is taken only when nothing, not even a link, is there.
        match openat(&dir, candidate.as_str(), OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o644)) {
            Ok(fd) => {
                let path = path.join(&candidate);
                std::fs::File::from(fd).write_all(bytes).with_context(|| format!("write {}", path.display()))?;
                return Ok(path);
            }
            Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(e).with_context(|| format!("write {}", path.join(&candidate).display())),
        }
    }
    bail!("{} has no free name for {name}", path.display())
}

/// Windows lets only an administrator make a link, which an agent's command is not.
#[cfg(not(unix))]
fn write_new_inside_now(root: &Path, folders: &[String], name: &str, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    use std::io::Write;
    check_names(folders)?;
    check_names(&[name.to_owned()])?;
    let dir = folders.iter().fold(root.to_path_buf(), |p, part| p.join(part));
    std::fs::create_dir_all(&dir).with_context(|| format!("make {}", dir.display()))?;
    for n in 1..=1000 {
        let path = dir.join(numbered(name, n));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes).with_context(|| format!("write {}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("write {}", path.display())),
        }
    }
    bail!("{} has no free name for {name}", dir.display())
}

/// A new file at `rest` under `root`, open for writing, with its path; none when something by that name is there, a link
/// included. Its folders are made as [`write_inside`] makes them.
#[cfg(unix)]
pub(crate) fn new_file_inside(root: &Path, rest: &[String], executable: bool) -> anyhow::Result<Option<(std::fs::File, PathBuf)>> {
    use rustix::fs::{Mode, OFlags, openat};
    let Some((last, folders)) = rest.split_last() else { bail!("no file name") };
    check_names(rest)?;
    let (dir, mut path) = folder_inside(root, folders)?;
    path.push(last);
    let mode = Mode::from_raw_mode(if executable { 0o755 } else { 0o644 });
    match openat(&dir, last.as_str(), OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, mode) {
        Ok(fd) => Ok(Some((std::fs::File::from(fd), path))),
        Err(rustix::io::Errno::EXIST) => Ok(None),
        Err(e) => Err(std::io::Error::from(e)).with_context(|| format!("write {}", path.display())),
    }
}

/// Windows lets only an administrator make a link, which an agent's command is not.
#[cfg(not(unix))]
pub(crate) fn new_file_inside(root: &Path, rest: &[String], _executable: bool) -> anyhow::Result<Option<(std::fs::File, PathBuf)>> {
    check_names(rest)?;
    let path = rest.iter().fold(root.to_path_buf(), |p, part| p.join(part));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => Ok(Some((file, path))),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(e) => Err(e).with_context(|| format!("write {}", path.display())),
    }
}

#[cfg(unix)]
fn write_inside_now(root: &Path, rest: &[String], bytes: &[u8]) -> anyhow::Result<PathBuf> {
    use rustix::fs::{AtFlags, Mode, OFlags, openat, unlinkat};
    use std::io::Write;
    let Some((last, folders)) = rest.split_last() else { bail!("no file name") };
    check_names(rest)?;
    let (dir, mut path) = folder_inside(root, folders)?;
    path.push(last);
    match unlinkat(&dir, last.as_str(), AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => {}
        Err(e) => return Err(e).with_context(|| format!("replace {}", path.display())),
    }
    let fd = openat(&dir, last.as_str(), OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o644))
        .with_context(|| format!("write {}", path.display()))?;
    std::fs::File::from(fd).write_all(bytes).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

/// Windows lets only an administrator make a link, which an agent's command is not.
#[cfg(not(unix))]
fn write_inside_now(root: &Path, rest: &[String], bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let path = rest.iter().fold(root.to_path_buf(), |p, part| p.join(part));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    }
    std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

/// Windows lets only an administrator make a link, which an agent's command is not.
#[cfg(not(unix))]
fn open_inside(_written: &str, real: &Path, _roots: &[PathBuf]) -> anyhow::Result<std::fs::File> {
    Ok(std::fs::File::open(real)?)
}

/// The file `written` names, which must be a file inside one of `roots` once links are followed. A relative path is
/// looked for in each root in turn, so a file named as the prompt names it is found from a project folder too.
pub fn resolve(written: &str, roots: &[PathBuf]) -> anyhow::Result<PathBuf> {
    let given = Path::new(written);
    let candidates: Vec<PathBuf> = if given.is_absolute() { vec![given.to_path_buf()] } else { roots.iter().map(|r| r.join(given)).collect() };
    let inside: Vec<PathBuf> = roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
    for c in candidates {
        let Ok(real) = c.canonicalize() else { continue };
        if !inside.iter().any(|r| real.starts_with(r)) {
            bail!("{written} is outside your folders; only a file in your working folder or the folders beside it can be read.");
        }
        if !real.is_file() {
            bail!("{written} is not a file.");
        }
        return Ok(real);
    }
    bail!("There is no file {written} in your folders.")
}

/// The folders the agent works with, in words for it.
fn locations(project: Option<&Path>, own: &Path, shared: &Path) -> String {
    let mut text = String::from("Folders (full paths):\n");
    if let Some(project) = project {
        text += &format!(
            "- The project you work on, your working folder: {}. Work on the project here; it is the person's own, so \
             change what the request needs and nothing else.\n- Your own folder, where your skills and the files sent \
             to you are kept: {}.\n",
            project.display(),
            own.display()
        );
    } else {
        text += &format!("- Your own folder, your working folder: {}.\n", own.display());
    }
    text += &format!(
        "- A folder the person's other bots also reach, to hand files from one bot to another: {}.\nPut a file you make \
         for the person in your working folder unless they ask for another place, and say where it is.",
        shared.display()
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn a_file_written_inside_does_not_follow_a_link_out() {
        let dir = tempfile::tempdir().unwrap();
        let (root, away) = (dir.path().join("bot"), dir.path().join("away"));
        std::fs::create_dir_all(root.join("gmail")).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        let rest = |parts: &[&str]| parts.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        std::os::unix::fs::symlink(&away, root.join("gmail").join("m1")).unwrap();
        assert!(write_inside(root.clone(), rest(&["gmail", "m1", "1.json"]), b"x".to_vec()).await.is_err());
        std::fs::create_dir(root.join("gmail").join("m2")).unwrap();
        std::os::unix::fs::symlink(away.join("1.json"), root.join("gmail").join("m2").join("1.json")).unwrap();
        let path = write_inside(root.clone(), rest(&["gmail", "m2", "1.json"]), b"y".to_vec()).await.unwrap();
        assert_eq!((std::fs::read(&path).unwrap(), path.is_symlink()), (b"y".to_vec(), false));
        assert_eq!(std::fs::read_dir(&away).unwrap().count(), 0, "nothing was written in the folder the links point to");
        assert!(write_inside(root, rest(&["gmail", "..", "x"]), vec![]).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_new_file_takes_a_free_name_and_writes_through_no_link() {
        let dir = tempfile::tempdir().unwrap();
        let (root, away) = (dir.path().join("bot"), dir.path().join("away"));
        std::fs::create_dir_all(root.join("made")).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        let made = || vec!["made".to_owned()];
        let first = write_new_inside(root.clone(), made(), "picture-1.png".into(), b"a".to_vec()).await.unwrap();
        let second = write_new_inside(root.clone(), made(), "picture-1.png".into(), b"b".to_vec()).await.unwrap();
        assert_eq!((first.file_name().unwrap(), second.file_name().unwrap()), ("picture-1.png".as_ref(), "picture-1-2.png".as_ref()));
        assert_eq!(std::fs::read(&first).unwrap(), b"a", "the first is not written over");
        // A link left at the next name, even one pointing nowhere yet, is passed by.
        std::os::unix::fs::symlink(away.join("x.png"), root.join("made").join("deck.png")).unwrap();
        let path = write_new_inside(root.clone(), made(), "deck.png".into(), b"c".to_vec()).await.unwrap();
        assert_eq!(path.file_name().unwrap(), "deck-2.png");
        // A link in a folder's place is not followed.
        std::os::unix::fs::symlink(&away, root.join("linked")).unwrap();
        assert!(write_new_inside(root.clone(), vec!["linked".to_owned()], "a.png".into(), b"d".to_vec()).await.is_err());
        assert_eq!(std::fs::read_dir(&away).unwrap().count(), 0, "nothing was written in the folder the links point to");
        assert!(write_new_inside(root, made(), "../x".into(), b"e".to_vec()).await.is_err());
    }

    #[tokio::test]
    async fn a_file_is_read_up_to_the_limit_and_said_when_it_holds_more() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"12345").unwrap();
        let open = || std::fs::File::open(&path).unwrap();
        assert_eq!(read_up_to(open(), 5).await.unwrap(), (b"12345".to_vec(), false));
        assert_eq!(read_up_to(open(), 3).await.unwrap(), (b"123".to_vec(), true));
        assert_eq!(read_up_to(open(), 0).await.unwrap(), (vec![], true));
    }

    /// A folder swapped for a link after the path was checked is not followed when the file is opened.
    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_after_the_check_is_not_followed() {
        let base = tempfile::tempdir().unwrap();
        let (work, outside) = (base.path().join("work"), base.path().join("outside"));
        for d in [work.join("docs"), outside.clone()] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(work.join("docs").join("a.txt"), "mine").unwrap();
        std::fs::write(outside.join("a.txt"), "not mine").unwrap();
        let roots = [work.clone()];
        let real = resolve("docs/a.txt", &roots).unwrap();
        let mut read = String::new();
        std::io::Read::read_to_string(&mut open_inside("docs/a.txt", &real, &roots).unwrap(), &mut read).unwrap();
        assert_eq!(read, "mine");
        std::fs::remove_dir_all(work.join("docs")).unwrap();
        std::os::unix::fs::symlink(&outside, work.join("docs")).unwrap();
        assert!(open_inside("docs/a.txt", &real, &roots).unwrap_err().to_string().contains("changed while"));
    }

    fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let data = home.join("Library").join("openrustbot");
        for d in [home.join("code").join("app"), home.join(".ssh"), data.clone()] {
            std::fs::create_dir_all(d).unwrap();
        }
        (root, home, data)
    }

    #[test]
    fn a_project_folder_is_a_folder_of_the_persons_own_that_holds_nothing_private() {
        let (_root, home, data) = dirs();
        let app = std::fs::canonicalize(home.join("code/app")).unwrap();
        assert_eq!(check("~/code/app", &home, &data).unwrap(), app);
        assert_eq!(check(&format!(" {}/ ", home.join("code/app").display()), &home, &data).unwrap(), app);
        let refused = |dir: &str| match check(dir, &home, &data).unwrap_err() {
            Text::Key(key, _) => key,
            Text::Raw(text) => panic!("{text}"),
        };
        assert_eq!(refused("code/app"), Key::ProjectDirRelative);
        assert_eq!(refused("~/code/none"), Key::ProjectDirMissing);
        assert_eq!(refused("/"), Key::ProjectDirTooWide);
        assert_eq!(refused("~"), Key::ProjectDirTooWide);
        assert_eq!(refused(&home.parent().unwrap().display().to_string()), Key::ProjectDirTooWide);
        assert_eq!(refused("~/.ssh"), Key::ProjectDirPrivate);
        assert_eq!(refused(&data.display().to_string()), Key::ProjectDirData);
        assert_eq!(refused("~/Library"), Key::ProjectDirData, "it holds the data folder");
        assert_eq!(refused("~/code/app/../../.ssh"), Key::ProjectDirPrivate, "the path is read where it really goes");
    }

    fn chat(owner: &str, bot_owner: &str, project: Option<&Path>) -> ChatRow {
        ChatRow {
            id: "c".into(),
            owner: owner.into(),
            bot: protocol::Bot {
                id: "b".into(),
                owner: Some(bot_owner.into()),
                project_dir: project.map(|p| p.display().to_string()),
                ..Default::default()
            },
            engine: "claude".into(),
            session_id: "s".into(),
            session_started: false,
            archived: false,
            handoff: false,
            group: false,
            guest: None,
            worktree: None,
        }
    }

    #[test]
    fn files_sent_in_a_chat_go_where_its_agent_reaches_them() {
        let (_root, home, data) = dirs();
        assert_eq!(attachments_home(&data, &chat("me", "me", None)), (bot_dir(&data, "b"), true));
        let project = chat("me", "me", Some(&home.join("code/app")));
        assert_eq!(attachments_home(&data, &project), (bot_dir(&data, "b"), false), "not into the person's project");
        let group = ChatRow { group: true, ..chat("me", "me", Some(&home.join("code/app"))) };
        assert_eq!(attachments_home(&data, &group), (group_dir(&data, "c"), true), "the bot's folder is not the group's");
    }

    #[test]
    fn the_owner_works_in_the_project_and_reaches_the_bots_folder_and_the_shared_one() {
        let (_root, home, data) = dirs();
        let app = home.join("code/app");
        let p = place(&data, &chat("me", "me", Some(&app)));
        assert_eq!(p.workdir, app);
        assert_eq!(p.extra, vec![bot_dir(&data, "b"), shared_dir(&data, "me")]);
        assert!(p.note.unwrap().contains(&app.display().to_string()));

        let p = place(&data, &chat("me", "me", None));
        assert_eq!((p.workdir, p.extra), (bot_dir(&data, "b"), vec![shared_dir(&data, "me")]));

        let gone = place(&data, &chat("me", "me", Some(&home.join("code/gone"))));
        assert_eq!(gone.workdir, bot_dir(&data, "b"), "a project folder that is gone is not worked in");
    }

    #[test]
    fn someone_the_bot_is_shared_with_reaches_neither_the_project_nor_a_shared_folder() {
        let (_root, home, data) = dirs();
        let p = place(&data, &chat("guest", "me", Some(&home.join("code/app"))));
        assert_eq!(p, Place { workdir: bot_dir(&data, "b"), extra: vec![], note: None });
    }

    #[test]
    fn a_file_outside_the_folders_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("attachments")).unwrap();
        std::fs::write(root.path().join("attachments/a.pdf"), b"%PDF").unwrap();
        std::fs::write(other.path().join("b.pdf"), b"%PDF").unwrap();
        let roots = vec![root.path().to_path_buf()];
        assert!(resolve("attachments/a.pdf", &roots).is_ok());
        assert!(resolve(other.path().join("b.pdf").to_str().unwrap(), &roots).is_err());
        assert!(resolve("../b.pdf", &roots).is_err());
        assert!(resolve("attachments", &roots).is_err());
        assert!(resolve("missing.pdf", &roots).is_err());
    }
}
