//! The home a bot's Codex runs in, its login, and the walls around the process.
//!
//! **Login.** The home gets a link to the person's `auth.json`, so a token Codex renews in one chat is the login of
//! the next. Codex replaces the link with a file of its own when it renews the token; that file is moved back over
//! the login before the link is made again. Where a link cannot be made (Windows without the right to make one) or
//! cannot be read through (a walled process, whose login is in the hidden data), the home gets a copy, written with
//! the login's own time so that only a renewal makes it newer. A chat may move between the server's ChatGPT accounts and
//! keep its home, as its sessions are there; which login the home holds is noted beside it, out of the bot's reach, so a
//! renewed one goes back to the account it is of.
//!
//! **Walls.** Where Codex's own sandbox is off (the Docker image), Codex runs a bot's commands as they are, as the
//! server's user, beside the server's data. Then the whole process is put behind [`crate::walls`] when the server names
//! folders to hide: the chat's folders, its Codex home and Codex's own install are opened again, and nothing else
//! there, neither the database, the access key, nor the other chats' and people's folders, is read or written. Where
//! Codex's own sandbox runs, the walls are not put up: neither system lets that sandbox start inside them (Landlock
//! refuses the mounts bubblewrap makes, and macOS a sandbox inside another), and that sandbox reads anywhere.

use crate::ChatSetup;
use crate::codex::CodexConfig;
use crate::walls::Walls;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What a chat's Codex is kept from, and the home it gets in place of the server user's own when that is hidden, or
/// `None` when the server hides nothing or Codex's own sandbox holds its commands. The folders opened again are made
/// first, as one made later inside a hidden folder could not be reached.
pub(crate) fn walls(config: &CodexConfig, setup: &ChatSetup, home: &Path) -> anyhow::Result<Option<(Walls, Option<PathBuf>)>> {
    if config.hidden.is_empty() || config.own_sandbox {
        return Ok(None);
    }
    let user_home = crate::walls::moved_home(&config.hidden, crate::platform::home().as_deref(), &setup.private_dir);
    let mut open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
    open.push(home.to_path_buf());
    open.extend(user_home.clone());
    for dir in &open {
        std::fs::create_dir_all(dir)?;
    }
    // The program may be inside a hidden folder (the server installs it in its data); it is run, never changed. Its
    // package (`bin/codex` and the helpers beside `bin`) is read whole.
    let program = crate::walls::program(&config.bin).ok_or_else(|| crate::cannot_start(&config.bin, std::io::ErrorKind::NotFound.into()))?;
    let package = program.parent().map(|bin| bin.parent().unwrap_or(bin).to_path_buf());
    let walls = Walls { hidden: config.hidden.clone(), open, readable: package.into_iter().collect() };
    Ok(Some((walls, user_home)))
}

/// Makes the home a bot's Codex runs in: the server's config, no global instructions, and the login (a copy when
/// `copy`, else a link, or a copy where no link can be made).
pub(crate) fn prepare(config: &CodexConfig, home: &Path, copy: bool) -> anyhow::Result<()> {
    let login = config.login_home().join("auth.json");
    anyhow::ensure!(
        login.exists(),
        "Codex is not signed in: sign it in to ChatGPT in the desktop app's Settings > Subscriptions (the server has no {}).",
        login.display()
    );
    crate::write_private(&home.join("config.toml"), crate::codex::HOME_CONFIG)?;
    // Found before anything of the person's, and empty, so no global instructions apply.
    crate::write_private(&home.join("AGENTS.md"), "")?;
    // Codex reads rules of its own and hooks from its home, and a bot's commands can write there: a rule that allows a
    // command would keep it from being asked about, and so from the check of what is never run.
    for left in ["rules", "hooks.json"] {
        clear(&home.join(left))?;
    }
    if let Some(was) = noted_login(home).filter(|was| *was != login) {
        keep_renewed(&was, home, true)?;
    }
    crate::write_private(&login_note(home), &login.to_string_lossy())?;
    if keep_renewed_login(config, home, copy)? {
        return Ok(());
    }
    let link = home.join("auth.json");
    if copy {
        return copy_login(&login, &link);
    }
    if let Err(e) = crate::platform::symlink(&login, &link) {
        // Windows makes links only for an administrator or in developer mode; a copy is put back the same way.
        if !cfg!(windows) {
            return Err(e.into());
        }
        copy_login(&login, &link)?;
    }
    Ok(())
}

/// Whether the login is in a hidden folder, out of a walled process's reach.
pub(crate) fn login_hidden(config: &CodexConfig) -> bool {
    crate::walls::hides(&config.hidden, &config.login_home())
}

/// A copy of the login with its time, so a copy Codex did not renew is never taken for a newer login.
fn copy_login(login: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::copy(login, to)?;
    crate::platform::set_mode(to, 0o600)?;
    let at = std::fs::metadata(login)?.modified()?;
    std::fs::File::options().write(true).open(to)?.set_modified(at)?;
    Ok(())
}

/// Puts the login back in place when Codex replaced the home's link (or copy) with a file of its own, and leaves the
/// home without one; whether the link is there and right, and kept (never when a copy is wanted).
pub(crate) fn keep_renewed_login(config: &CodexConfig, home: &Path, copy: bool) -> anyhow::Result<bool> {
    keep_renewed(&config.login_home().join("auth.json"), home, copy)
}

/// Where the login a chat's Codex home was last given is written down: beside the home, which a bot's commands can
/// write in.
fn login_note(home: &Path) -> PathBuf {
    home.with_file_name("codex-login")
}

fn noted_login(home: &Path) -> Option<PathBuf> {
    std::fs::read_to_string(login_note(home)).ok().filter(|p| !p.is_empty()).map(PathBuf::from)
}

fn keep_renewed(login: &Path, home: &Path, copy: bool) -> anyhow::Result<bool> {
    let link = home.join("auth.json");
    if let Ok(meta) = std::fs::symlink_metadata(&link) {
        if meta.file_type().is_symlink() {
            if !copy && std::fs::read_link(&link).ok().as_deref() == Some(login) {
                return Ok(true);
            }
        } else if !newer(&link, login) {
            // Unrenewed, or older than a login made since.
        } else if !renews(&link, login)? {
            // A bot's commands can write in its Codex home: what is no login there must not become everyone's.
            tracing::warn!("the login in a chat's Codex home does not renew the server's; dropping it");
        } else {
            // Codex replaced the link with a file when it renewed the token: that file is the newest login.
            tracing::warn!("codex replaced the login link; moving its login back");
            let temp = login.with_extension("json.tmp");
            std::fs::copy(&link, &temp)?;
            crate::platform::set_mode(&temp, 0o600)?;
            std::fs::rename(&temp, login)?;
        }
        clear(&link)?;
    }
    Ok(false)
}

/// Removes what is at `path`, a folder with all in it, and a link rather than what it leads to.
fn clear(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// The largest login read; Codex's own is a few kilobytes.
const LOGIN_MOST: u64 = 1024 * 1024;

/// Whether the login at `new` could be the one at `old` after Codex renewed it: it still holds each key the old one
/// signs in with, and is the same account's. Only those are asked for, as a Codex of another version may leave out a
/// field it does not know, and a renewal dropped for that would sign every bot out. A file that cannot be read is an
/// error, not a login to drop: the token it replaced no longer works.
fn renews(new: &Path, old: &Path) -> std::io::Result<bool> {
    let Some(new) = login_in(new)? else { return Ok(false) };
    if !new.as_object().is_some_and(|fields| fields.values().any(|field| !field.is_null())) {
        return Ok(false);
    }
    let Some(old) = login_in(old)? else { return Ok(true) };
    let at = |login: &Value, key: &str| login.pointer(key).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(str::to_owned);
    let keys = ["/tokens/access_token", "/tokens/refresh_token", "/OPENAI_API_KEY"];
    let account = "/tokens/account_id";
    let same_account = at(&old, account).is_none_or(|id| at(&new, account).is_none_or(|new| new == id));
    Ok(same_account && keys.iter().all(|key| at(&old, key).is_none() || at(&new, key).is_some()))
}

/// The JSON in a login file; none when it holds something else.
fn login_in(file: &Path) -> std::io::Result<Option<Value>> {
    let meta = std::fs::metadata(file)?;
    if !meta.is_file() || meta.len() > LOGIN_MOST {
        return Ok(None);
    }
    Ok(serde_json::from_slice(&std::fs::read(file)?).ok())
}

/// Whether `a` was written after `b`.
fn newer(a: &Path, b: &Path) -> bool {
    let at = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    matches!((at(a), at(b)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(path: &Path, text: &str, secs: u64) {
        std::fs::write(path, text).unwrap();
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn a_renewed_login_goes_back_only_when_it_is_newer() {
        let dir = tempfile::tempdir().unwrap();
        let (login_dir, home) = (dir.path().join("login"), dir.path().join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        let login = login_dir.join("auth.json");

        // A file left in a chat's home from before the person signed in again is dropped.
        set(&login, "signed in again", 2_000_000_000);
        set(&home.join("auth.json"), "old", 1_000_000_000);
        prepare(&config, &home, false).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), "signed in again");
        assert!(std::fs::symlink_metadata(home.join("auth.json")).unwrap().file_type().is_symlink());

        // One Codex renewed since is the login now.
        std::fs::remove_file(home.join("auth.json")).unwrap();
        set(&home.join("auth.json"), r#"{"tokens":"renewed"}"#, 2_100_000_000);
        prepare(&config, &home, false).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed"}"#);
        assert!(std::fs::symlink_metadata(home.join("auth.json")).unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_walled_codex_gets_a_copy_that_counts_as_new_only_once_renewed() {
        let dir = tempfile::tempdir().unwrap();
        let (login_dir, home) = (dir.path().join("login"), dir.path().join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        let login = login_dir.join("auth.json");
        set(&login, "signed in", 2_000_000_000);
        // A link from before the walls is replaced by a copy.
        crate::platform::symlink(&login, &home.join("auth.json")).unwrap();
        prepare(&config, &home, true).unwrap();
        let copy = home.join("auth.json");
        assert!(!std::fs::symlink_metadata(&copy).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "signed in");
        // Another chat renews and puts its login back; this chat's unrenewed copy does not undo that.
        set(&login, "renewed elsewhere", 2_100_000_000);
        prepare(&config, &home, true).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), "renewed elsewhere");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "renewed elsewhere");
        // This chat's own renewal goes back.
        set(&copy, r#"{"tokens":"renewed here"}"#, 2_200_000_000);
        prepare(&config, &home, true).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed here"}"#);
        // What a command of the bot's left there in its place is no login: it is dropped, and the chat gets a new copy.
        for left in ["", "{}", "null", r#"{"tokens":null}"#, "not json"] {
            set(&copy, left, 2_300_000_000);
            prepare(&config, &home, true).unwrap();
            assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed here"}"#, "{left}");
            assert_eq!(std::fs::read_to_string(&copy).unwrap(), r#"{"tokens":"renewed here"}"#, "{left}");
        }
    }

    #[test]
    fn only_a_renewal_of_the_same_login_becomes_every_bot_s() {
        let dir = tempfile::tempdir().unwrap();
        let (login_dir, home) = (dir.path().join("login"), dir.path().join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        let (login, copy) = (login_dir.join("auth.json"), home.join("auth.json"));
        let signed_in = |access: &str, refresh: &str, account: &str| {
            serde_json::json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": { "id_token": "i", "access_token": access, "refresh_token": refresh, "account_id": account },
                "last_refresh": "2026-01-01T00:00:00Z",
            })
            .to_string()
        };
        let first = signed_in("a1", "r1", "me");
        set(&login, &first, 2_000_000_000);
        for left in [r#"{"tokens":{}}"#.to_owned(), signed_in("a2", "", "me"), signed_in("a2", "r2", "someone else"), r#"{"OPENAI_API_KEY":"k"}"#.to_owned()] {
            set(&copy, &left, 2_300_000_000);
            prepare(&config, &home, true).unwrap();
            assert_eq!(std::fs::read_to_string(&login).unwrap(), first, "{left}");
        }
        // A folder in its place is no login either, and does not keep the chat from starting.
        std::fs::remove_file(&copy).unwrap();
        std::fs::create_dir_all(copy.join("x")).unwrap();
        prepare(&config, &home, true).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), first);
        // Codex's own renewal, though it left out a field it does not know.
        let renewed = r#"{"tokens":{"id_token":"i2","access_token":"a2","refresh_token":"r2","account_id":"me"}}"#;
        set(&copy, renewed, 2_300_000_000);
        prepare(&config, &home, true).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), renewed);
    }

    #[cfg(unix)]
    #[test]
    fn a_renewed_login_that_cannot_be_read_now_is_kept_for_the_next_try() {
        let dir = tempfile::tempdir().unwrap();
        let (login_dir, home) = (dir.path().join("login"), dir.path().join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        let (login, copy) = (login_dir.join("auth.json"), home.join("auth.json"));
        set(&login, r#"{"tokens":"old"}"#, 2_000_000_000);
        set(&copy, r#"{"tokens":"renewed"}"#, 2_300_000_000);
        crate::platform::set_mode(&copy, 0o000).unwrap();
        // The root user reads it whatever its mode says.
        if std::fs::read(&copy).is_ok() {
            return;
        }
        assert!(keep_renewed_login(&config, &home, true).is_err());
        crate::platform::set_mode(&copy, 0o600).unwrap();
        keep_renewed_login(&config, &home, true).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed"}"#);
    }

    #[test]
    fn rules_and_hooks_a_command_left_in_the_home_are_gone_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let (login_dir, home) = (dir.path().join("login"), dir.path().join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(home.join("rules")).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        set(&login_dir.join("auth.json"), "signed in", 2_000_000_000);
        std::fs::write(home.join("rules/default.rules"), "").unwrap();
        std::fs::write(home.join("hooks.json"), "{}").unwrap();
        prepare(&config, &home, true).unwrap();
        assert!(!home.join("rules").exists() && !home.join("hooks.json").exists());
        // A link is taken away, not what it leads to.
        let theirs = dir.path().join("theirs");
        std::fs::create_dir_all(theirs.join("kept")).unwrap();
        crate::platform::symlink(&theirs, &home.join("rules")).unwrap();
        prepare(&config, &home, true).unwrap();
        assert!(!home.join("rules").exists() && theirs.join("kept").exists());
    }

    #[test]
    fn walls_are_put_up_only_where_codexs_own_sandbox_is_off_and_something_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let bin = data.join("runtimes/codex/1.0/bin/codex");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "").unwrap();
        let setup = ChatSetup { workdir: data.join("workspaces/b"), private_dir: data.join("private/c"), ..Default::default() };
        let home = setup.private_dir.join("codex-home");
        let off = CodexConfig { bin: bin.clone(), own_sandbox: false, hidden: vec![data.clone()], ..Default::default() };
        let (w, _) = walls(&off, &setup, &home).unwrap().unwrap();
        assert_eq!(w.hidden, vec![data.clone()]);
        assert!(w.open.contains(&setup.workdir) && w.open.contains(&home));
        let package = std::fs::canonicalize(data.join("runtimes/codex/1.0")).unwrap();
        assert_eq!(w.readable, vec![package], "the whole install, helpers beside `bin` too");
        assert!(walls(&CodexConfig { own_sandbox: true, ..off.clone() }, &setup, &home).unwrap().is_none());
        assert!(walls(&CodexConfig { hidden: vec![], ..off }, &setup, &home).unwrap().is_none());
    }

    #[test]
    fn a_chat_that_moves_to_another_account_gives_the_renewed_login_to_the_one_it_is_of() {
        for copy in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("codex-home");
            std::fs::create_dir_all(&home).unwrap();
            let account = |name: &str| {
                let folder = dir.path().join(name);
                std::fs::create_dir_all(&folder).unwrap();
                set(&folder.join("auth.json"), &format!(r#"{{"tokens":"{name}"}}"#), 2_000_000_000);
                CodexConfig { login_home: Some(folder), ..Default::default() }
            };
            let (first, second) = (account("first"), account("second"));
            let login = |config: &CodexConfig| std::fs::read_to_string(config.login_home().join("auth.json")).unwrap();

            prepare(&first, &home, copy).unwrap();
            // Codex renews the login by putting a new file in its place.
            std::fs::remove_file(home.join("auth.json")).unwrap();
            set(&home.join("auth.json"), r#"{"tokens":"first renewed"}"#, 2_100_000_000);
            prepare(&second, &home, copy).unwrap();
            assert_eq!(login(&first), r#"{"tokens":"first renewed"}"#);
            assert_eq!(login(&second), r#"{"tokens":"second"}"#, "the other account's is left as it is");
            assert_eq!(std::fs::read_to_string(home.join("auth.json")).unwrap(), r#"{"tokens":"second"}"#, "the chat runs on the new one");

            // An account removed meanwhile does not come back with the login a chat still held.
            std::fs::remove_file(home.join("auth.json")).unwrap();
            set(&home.join("auth.json"), r#"{"tokens":"second renewed"}"#, 2_200_000_000);
            std::fs::remove_dir_all(second.login_home()).unwrap();
            prepare(&first, &home, copy).unwrap();
            assert!(!second.login_home().exists());
            assert_eq!(std::fs::read_to_string(home.join("auth.json")).unwrap(), r#"{"tokens":"first renewed"}"#);
        }
    }
}
