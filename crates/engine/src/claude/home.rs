//! The home a Claude chat runs in where the server puts the walls around the whole process ([`crate::walls`]).
//!
//! In the Docker image the CLI's own sandbox cannot run, and the CLI's folder lies in the server's data with the
//! database, the keys and every other chat's records. So there each chat's CLI runs behind walls that hide the data, with
//! a folder of its own for its settings and records in the chat's private folder. Three things reach it from outside:
//!
//! - **The login.** One for every chat, as a renewal makes the one before it stale. It lies in a folder of its own that
//!   every chat's CLI is given, with the locks the CLI takes there, so two chats never renew it at once. The CLI's usual
//!   place for it holds a link there, for a CLI started by hand and for a server from before these walls.
//! - **The chat's records from before.** A chat begun without walls goes on with its session: its files are linked into
//!   the new folder, not moved, so a server without walls still finds them.
//! - **The bot's notes.** The CLI keeps those by working folder; they stay where they are, open to the bot's chats.
//!
//! What a chat gets of the user's own home, when that is hidden too, is [`crate::user_home`]'s.

use super::ClaudeConfig;
use crate::ChatSetup;
use crate::user_home::{Env, Kept, UserHome};
use crate::walls::Walls;
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};

const LOGIN: &str = ".credentials.json";
/// Tells the CLI where its login is when that is not its config folder.
const LOGIN_VAR: &str = "CLAUDE_SECURESTORAGE_CONFIG_DIR";
/// The largest CLI state file read: it grows with the folders the CLI was used in.
const STATE_MOST: u64 = 16 * 1024 * 1024;

/// Where one chat's walled CLI runs.
pub(super) struct Home {
    pub(super) walls: Walls,
    /// The CLI's config folder for this chat.
    config: PathBuf,
    /// What tells programs of the home in place of the server user's own, when that is hidden.
    env: Env,
    /// The bot's notes, shared by its chats in the same working folder.
    pub(super) notes: PathBuf,
}

/// The CLI's config folder as the server's user has it.
pub(super) fn base(config: &ClaudeConfig) -> Option<PathBuf> {
    config.config_dir.clone().or_else(|| crate::platform::home().map(|h| h.join(".claude")))
}

/// This chat's own config folder, where walls are around the process; `None` elsewhere, as for a CLI the server starts
/// for a question of its own, which has no data to be kept from.
pub(super) fn config_dir(config: &ClaudeConfig, setup: &ChatSetup) -> Option<PathBuf> {
    (config.walled() && !setup.server_dir.as_os_str().is_empty()).then(|| absolute(&setup.private_dir).join("claude-home"))
}

/// What of the chat's records its file tools may open: its long results and the bot's notes, and where walls gave it a
/// folder of its own, also those from before it, which its conversation names by their old place.
pub(super) fn own_records(config: &ClaudeConfig, setup: &ChatSetup) -> Vec<PathBuf> {
    let shared = super::settings::own_records(config.config_dir.as_deref(), setup);
    let own = config_dir(config, setup).map(|dir| super::settings::own_records(Some(&dir), setup)).unwrap_or_default();
    own.into_iter().chain(shared).collect()
}

/// The folder of the bot's notes in the server user's config folder.
fn notes(config: &ClaudeConfig, setup: &ChatSetup) -> Option<PathBuf> {
    Some(super::settings::records(&base(config)?, setup).join("memory"))
}

/// The environment every CLI of the server's gets for its folders, in a chat or not.
pub(crate) fn folders(cmd: &mut tokio::process::Command, config: &ClaudeConfig) -> anyhow::Result<()> {
    if let Some(dir) = &config.config_dir {
        cmd.env("CLAUDE_CONFIG_DIR", dir);
    }
    if config.walled() && let Some(base) = base(config) {
        cmd.env(LOGIN_VAR, login_folder(&base)?);
    }
    Ok(())
}

impl Home {
    /// Makes the chat's home ready, or `None` where no walls go around it. `files` are what the server wrote for the
    /// CLI in the private folder, which is closed but for these.
    pub(super) fn prepare(config: &ClaudeConfig, setup: &ChatSetup, files: Vec<PathBuf>) -> anyhow::Result<Option<Home>> {
        let (Some(sandbox), Some(dir), Some(base), Some(notes)) = (&config.sandbox, config_dir(config, setup), base(config), notes(config, setup)) else { return Ok(None) };
        if !dir.exists() {
            std::fs::create_dir_all(&dir)?;
            crate::platform::set_mode(&dir, 0o700)?;
        }
        carry_session(&base, &dir, setup)?;
        same_account(config, &base, &dir)?;
        let kept = Kept { persons: setup.whole_computer, ..Kept::default() };
        let user_home = crate::user_home::prepare(&sandbox.hidden, crate::platform::home().as_deref(), &absolute(&setup.private_dir), kept)?.unwrap_or_default();
        let UserHome { open: home_open, readable: home_readable, env } = user_home;
        let mut open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
        open.extend([dir.clone(), login_folder(&base)?, notes.clone()]);
        open.extend(home_open);
        // A folder made later inside a hidden one could not be reached.
        for dir in &open {
            std::fs::create_dir_all(dir)?;
        }
        let program = crate::walls::program(&config.bin).ok_or_else(|| crate::cannot_start(&config.bin, io::ErrorKind::NotFound.into()))?;
        let mut readable = files;
        readable.extend(program.parent().map(Path::to_path_buf));
        // What was too long for the conversation before the walls, which it names by its old place.
        readable.push(super::settings::records(&base, setup).join(&setup.session_id).join("tool-results"));
        readable.extend(home_readable);
        Ok(Some(Home { walls: Walls { hidden: sandbox.hidden.clone(), open, readable }, config: dir, env, notes }))
    }

    /// Points the CLI at the chat's folders, over what [`folders`] gave.
    pub(super) fn env(&self, cmd: &mut tokio::process::Command) {
        cmd.env("CLAUDE_CONFIG_DIR", &self.config).envs(self.env.iter().map(|(name, value)| (*name, value)));
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// The folder of the login every chat shares, with the login in it: one the CLI left at its usual place, signed in by
/// hand or before the walls, is moved there when it is the newer one, and a link takes its place.
fn login_folder(base: &Path) -> io::Result<PathBuf> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _held = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = absolute(base).join("login");
    std::fs::create_dir_all(&folder)?;
    crate::platform::set_mode(&folder, 0o700)?;
    let (usual, login) = (base.join(LOGIN), folder.join(LOGIN));
    let there = match std::fs::symlink_metadata(&usual) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if there.as_ref().is_some_and(|meta| !meta.is_file()) {
        return Ok(folder);
    }
    if let Some(meta) = &there {
        let newer = std::fs::metadata(&login).and_then(|m| m.modified()).ok().is_none_or(|kept| meta.modified().is_ok_and(|at| at > kept));
        if newer {
            std::fs::rename(&usual, &login)?;
        } else {
            std::fs::remove_file(&usual)?;
        }
    }
    if login.exists() {
        crate::platform::symlink(&login, &usual)?;
    }
    Ok(folder)
}

/// Links the session to go on with, when the chat's folder lacks it, from the server user's config folder. Looked at on
/// every start: a routine's runs share a private folder, and one that waited for an answer goes on in its own session.
fn carry_session(base: &Path, dir: &Path, setup: &ChatSetup) -> io::Result<()> {
    let (from, to) = (super::settings::records(base, setup), super::settings::records(dir, setup));
    let record = format!("{}.jsonl", setup.session_id);
    if !setup.resume || setup.session_id.is_empty() || !from.join(&record).is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(&to)?;
    // The bot's commands can write here: a link they left must not lead the server elsewhere.
    if std::fs::canonicalize(&to)? != std::fs::canonicalize(dir)?.join(to.strip_prefix(dir).unwrap_or(&to)) || std::fs::symlink_metadata(to.join(&record)).is_ok() {
        return Ok(());
    }
    // The session's folder first: its record there says the session is whole.
    clear(&to.join(&setup.session_id))?;
    for name in [&setup.session_id, &record] {
        link_all(&from.join(name), &to.join(name))?;
    }
    Ok(())
}

/// Links the file `from`, or every file in it, to `to`; a copy where the two are on different disks. Links in it are left.
fn link_all(from: &Path, to: &Path) -> io::Result<()> {
    let meta = match std::fs::symlink_metadata(from) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        meta => meta?,
    };
    if meta.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            link_all(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if meta.is_file() && std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// Tells the chat's CLI whose login it is, which the CLI keeps in its state file and not with the login; the rest of
/// that file is the chat's own.
fn same_account(config: &ClaudeConfig, base: &Path, dir: &Path) -> anyhow::Result<()> {
    let state = |file: &Path| -> Option<Value> {
        let meta = std::fs::symlink_metadata(file).ok().filter(|m| m.is_file() && m.len() <= STATE_MOST);
        meta.and_then(|_| std::fs::read(file).ok()).and_then(|text| serde_json::from_slice(&text).ok()).filter(Value::is_object)
    };
    // Beside the config folder when that is the CLI's default, in it when it was named.
    let theirs = match &config.config_dir {
        Some(dir) => dir.join(".claude.json"),
        None => base.with_extension("json"),
    };
    let Some(account) = state(&theirs).and_then(|s| s.get("oauthAccount").cloned()) else { return Ok(()) };
    let own = dir.join(".claude.json");
    let mut now = state(&own).unwrap_or_else(|| json!({ "hasCompletedOnboarding": true }));
    if now.get("oauthAccount") == Some(&account) {
        return Ok(());
    }
    if let Some(fields) = now.as_object_mut() {
        fields.insert("oauthAccount".to_owned(), account);
    }
    crate::replace_private(&own, &now.to_string())?;
    Ok(())
}

fn clear(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    macro_rules! read {
        ($p:expr) => {
            std::fs::read_to_string($p).unwrap()
        };
    }

    #[test]
    fn the_login_lies_in_a_folder_of_its_own_and_the_newest_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(".claude");
        std::fs::create_dir_all(&base).unwrap();
        let usual = base.join(LOGIN);
        // No login yet: nothing is made up.
        let folder = login_folder(&base).unwrap();
        assert!(!usual.exists() && !folder.join(LOGIN).exists());
        // One from before the walls is moved, and is still found at its usual place.
        std::fs::write(&usual, "first").unwrap();
        login_folder(&base).unwrap();
        assert!(std::fs::symlink_metadata(&usual).unwrap().file_type().is_symlink());
        assert_eq!((read!(&usual), read!(&folder.join(LOGIN))), ("first".into(), "first".into()));
        // Renewed by a chat: the usual place shows it.
        std::fs::write(folder.join(LOGIN), "renewed").unwrap();
        login_folder(&base).unwrap();
        assert_eq!(read!(&usual), "renewed");
        // Signed in by hand since, which put a file in the link's place; then an old file is only dropped.
        for (text, secs, want) in [("by hand", 4_000_000_000, "by hand"), ("old", 1_000_000_000, "by hand")] {
            std::fs::remove_file(&usual).unwrap();
            std::fs::write(&usual, text).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
            std::fs::File::options().write(true).open(&usual).unwrap().set_modified(at).unwrap();
            login_folder(&base).unwrap();
            assert_eq!((read!(&usual), read!(&folder.join(LOGIN))), (want.into(), want.into()), "{text}");
        }
    }

    #[test]
    fn a_chat_begun_without_walls_goes_on_with_its_own_session_and_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let base = data.join(".claude");
        let bin = data.join("runtimes/claude/1/claude");
        let setup = ChatSetup { workdir: data.join("workspaces/b"), private_dir: data.join("private/c"), server_dir: data.clone(), session_id: "s-1".into(), resume: true, ..Default::default() };
        std::fs::create_dir_all(&setup.workdir).unwrap();
        let old = super::super::settings::records(&base, &setup);
        for (rel, text) in [("s-1.jsonl", "mine"), ("s-1/tool-results/a.txt", "long"), ("s-2.jsonl", "another chat's")] {
            let p = old.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "").unwrap();
        std::fs::write(base.join(".claude.json"), r#"{"oauthAccount":{"id":"me"},"projects":{"/x":{}}}"#).unwrap();
        let config = ClaudeConfig {
            bin,
            model: None,
            config_dir: Some(base.clone()),
            scrub_env: false,
            transcript: None,
            sandbox: Some(super::super::Sandbox { hidden: vec![data.clone()], around: true }),
        };
        let home = Home::prepare(&config, &setup, vec![]).unwrap().expect("walls go around it");
        let own = super::super::settings::records(&home.config, &setup);
        assert_eq!((read!(&own.join("s-1.jsonl")), read!(&own.join("s-1/tool-results/a.txt"))), ("mine".into(), "long".into()));
        assert!(!own.join("s-2.jsonl").exists(), "another chat's records stay out");
        assert_eq!(read!(&home.config.join(".claude.json")), r#"{"hasCompletedOnboarding":true,"oauthAccount":{"id":"me"}}"#);
        assert_eq!(home.notes, old.join("memory"));
        let long = old.join("s-1/tool-results");
        assert!(home.walls.readable.contains(&long) && own_records(&config, &setup).contains(&long), "its conversation names the old place");
        assert!(home.walls.open.contains(&home.notes) && !home.walls.open.contains(&old) && !home.walls.open.contains(&base));
        // What the chat did since is not undone at the next start.
        std::fs::remove_file(own.join("s-1.jsonl")).unwrap();
        std::fs::write(own.join("s-1.jsonl"), "later").unwrap();
        Home::prepare(&config, &setup, vec![]).unwrap();
        assert_eq!((read!(&own.join("s-1.jsonl")), read!(&old.join("s-1.jsonl"))), ("later".into(), "mine".into()));
        // A routine's run that waited goes on in another session of the same private folder.
        let other = ChatSetup { session_id: "s-2".into(), ..setup.clone() };
        Home::prepare(&config, &other, vec![]).unwrap();
        assert_eq!(read!(&own.join("s-2.jsonl")), "another chat's");
        // Where a bot's command left a link in the folder's place, nothing is put behind it.
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::remove_dir_all(&own).unwrap();
        crate::platform::symlink(&elsewhere, &own).unwrap();
        Home::prepare(&config, &setup, vec![]).unwrap();
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        // A CLI the server asks something of its own has no chat and no walls.
        assert!(Home::prepare(&config, &ChatSetup { server_dir: PathBuf::new(), ..setup }, vec![]).unwrap().is_none());
    }
}
