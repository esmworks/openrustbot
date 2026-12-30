//! A chat's own OpenCode database, so agents open at once do not wait on one another's writes to a single file.
//!
//! OpenCode keeps its sign-ins in the same database as its sessions, so one for a chat needs a copy of them. **Only keys
//! are copied.** A sign-in to an account is renewed with a token that is good once, and OpenCode has the processes on one
//! database take turns at it: of two copies, the first to renew would sign the other out. While the sign-in's database
//! holds anything but keys, its chats stay on it.
//!
//! OpenCode's import passes over what is there already: it changes no key and removes none. So when the keys change, the
//! chat's database is made anew, its session brought over from the old one, and it is used only once OpenCode reads the
//! same keys back from it.
//!
//! A session lives in one database at a time. The copy that stays behind in the sign-in's misses every later turn, so a
//! chat that goes back to that database starts a new session, told the exchange so far. What tells where the session is
//! ([`MARK`]) lies beside the database's folder rather than in it, as the agent writes there.

use super::{AgentsConfig, opencode::command_on};
use crate::{ChatSetup, write_private};
use anyhow::Context;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

/// How long getting the database ready may hold up a turn. A command takes about half a second.
const LIMIT: Duration = Duration::from_secs(60);
/// In the chat's private folder once the chat's session is in its own database: the digest of the keys copied there,
/// and the added account they are of.
const MARK: &str = "opencode-database";
/// The folder a new database is made in, beside the one it takes the place of.
const NEXT: &str = "opencode-next";
/// What the names of the folders the commands run in start with; a crash leaves one for the server's doctor to clear.
const SCRATCH: &str = "opencode-sync-";

/// Where the chat's OpenCode is to run.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Place {
    /// The chat's own database; none is the sign-in's.
    pub db: Option<PathBuf>,
    /// The session the chat had is not there.
    pub session_lost: bool,
}

/// A folder removed when dropped, with the keys in it.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Gets the chat's own database ready, or says that the chat runs on the sign-in's. It never fails: a chat that cannot
/// have its own runs as if there were none.
pub(super) async fn prepare(config: &AgentsConfig, setup: &ChatSetup) -> Place {
    let Some(db) = setup.opencode_db.as_deref() else { return Place::default() };
    let Some(dir) = db.parent().filter(|_| !setup.server_dir.as_os_str().is_empty()) else { return Place::default() };
    let chat = Chat { config, setup, db, dir, mark: setup.private_dir.join(MARK) };
    let marked = std::fs::read_to_string(&chat.mark).ok();
    let session = kept_session(config, setup);
    match chat.ready(marked.as_deref(), session.as_deref()).await {
        Ok(Some(session_lost)) => Place { db: Some(db.to_path_buf()), session_lost },
        other => {
            if let Err(e) = other {
                tracing::warn!("the chat's OpenCode runs on the sign-in's database: {e:#}");
            }
            chat.clear();
            Place { db: None, session_lost: marked.is_some() && session.is_some() }
        }
    }
}

struct Chat<'a> {
    config: &'a AgentsConfig,
    setup: &'a ChatSetup,
    db: &'a Path,
    dir: &'a Path,
    mark: PathBuf,
}

impl Chat<'_> {
    /// Whether the session was lost on the way to the chat's own database; `None` when the chat is to have none.
    async fn ready(&self, marked: Option<&str>, session: Option<&str>) -> anyhow::Result<Option<bool>> {
        let account = self.config.account_name().unwrap_or_default();
        let (had, of) = marked.and_then(|m| m.trim_end_matches('\n').split_once(' ')).unwrap_or_default();
        // The agent writes in that folder: a link in the database's place is not one.
        let own = marked.is_some() && of == account && std::fs::symlink_metadata(self.db).is_ok_and(|m| m.is_file());
        let run = Commands::new(self.config, &self.setup.server_dir)?;
        let keys = match run.keys(None).await {
            Ok(keys) => keys,
            // Nothing says that they changed.
            Err(e) if own => {
                tracing::warn!("cannot read OpenCode's keys; the chat goes on with those it has: {e:#}");
                return Ok(Some(false));
            }
            Err(e) => return Err(e),
        };
        let Some(digest) = digest(&keys.read)? else { return Ok(None) };
        if own && had == digest {
            return Ok(Some(false));
        }

        let next = Gone(self.setup.private_dir.join(NEXT));
        let _ = std::fs::remove_dir_all(&next.0);
        std::fs::create_dir_all(&next.0)?;
        crate::platform::set_mode(&next.0, 0o700)?;
        let made = next.0.join(self.db.file_name().context("the database has no name")?);
        run.run("copy OpenCode's keys", Some(&made), &["auth", "import", "--standalone"], &[&keys.file], None).await?;
        let copied = run.keys(Some(&made)).await?;
        anyhow::ensure!(self::digest(&copied.read)?.as_ref() == Some(&digest), "OpenCode did not take over the keys as they are");

        let mut lost = false;
        if let Some(session) = session {
            let from = match (marked, own) {
                (None, _) => Some(None),
                (Some(_), true) => Some(Some(self.db)),
                (Some(_), false) => None,
            };
            let moved = match from {
                Some(from) => run.move_session(session, from, &made, &self.setup.workdir).await,
                None => Err(anyhow::anyhow!("its database is gone")),
            };
            match moved {
                Ok(()) => {}
                // The sign-in's database still has it whole.
                Err(e) if marked.is_none() => return Err(e),
                Err(e) => {
                    tracing::warn!(session, "the chat's OpenCode starts a new session: {e:#}");
                    lost = true;
                }
            }
        }

        // In this order, so wherever the server is stopped, the mark never stands beside a database with older keys.
        match std::fs::remove_dir_all(self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => write_private(&self.mark, &format!("{digest} {account}\n"))?,
        }
        std::fs::rename(&next.0, self.dir)?;
        Ok(Some(lost))
    }

    fn clear(&self) {
        for dir in [self.dir, &self.setup.private_dir.join(NEXT)] {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = std::fs::remove_file(&self.mark);
    }
}

/// Credentials as OpenCode told them, and the file they are in.
struct Keys {
    read: Vec<u8>,
    file: PathBuf,
}

/// OpenCode's commands run for one chat's start, in a folder of their own, so two chats starting at once share none.
struct Commands<'a> {
    config: &'a AgentsConfig,
    server_dir: &'a Path,
    place: Gone,
    until: Instant,
}

impl<'a> Commands<'a> {
    fn new(config: &'a AgentsConfig, server_dir: &'a Path) -> anyhow::Result<Self> {
        let place = Gone(std::path::absolute(server_dir)?.join("private").join(format!("{SCRATCH}{}", uuid::Uuid::new_v4())));
        std::fs::create_dir_all(place.0.join("work"))?;
        crate::platform::set_mode(&place.0, 0o700)?;
        Ok(Commands { config, server_dir, place, until: Instant::now() + LIMIT })
    }

    /// A file for a command's output, which the commands after it read.
    fn file(&self) -> PathBuf {
        self.place.0.join("work").join(format!("{}.json", uuid::Uuid::new_v4()))
    }

    async fn keys(&self, db: Option<&Path>) -> anyhow::Result<Keys> {
        let file = self.file();
        self.run("read OpenCode's keys", db, &["auth", "export", "--standalone"], &[], Some(&file)).await?;
        Ok(Keys { read: std::fs::read(&file)?, file })
    }

    async fn move_session(&self, session: &str, from: Option<&Path>, to: &Path, workdir: &Path) -> anyhow::Result<()> {
        let file = self.file();
        self.run("read the chat's session", from, &["session", "export", session, "--standalone"], &[], Some(&file)).await?;
        self.run("copy the chat's session", Some(to), &["session", "import", "--standalone", "--directory"], &[workdir, &file], None).await
    }

    /// Runs one to its end on the database `db` (none is the sign-in's), given `paths`, which it may read, after `args`;
    /// its output is written to `out`.
    async fn run(&self, what: &str, db: Option<&Path>, args: &[&str], paths: &[&Path], out: Option<&Path>) -> anyhow::Result<()> {
        let (mut cmd, bin) = command_on(self.config, self.server_dir, self.place.0.clone(), db, paths, args)?;
        let stdout = match out {
            Some(out) => {
                let file = std::fs::OpenOptions::new().create_new(true).write(true).open(out)?;
                crate::platform::set_mode(out, 0o600)?;
                Stdio::from(file)
            }
            None => Stdio::null(),
        };
        let child = cmd.stdin(Stdio::null()).stdout(stdout).stderr(Stdio::piped()).spawn().map_err(|e| crate::cannot_start(&bin, e))?;
        let pid = child.id();
        let Ok(done) = timeout_at(self.until, child.wait_with_output()).await else {
            pid.into_iter().for_each(crate::platform::end_group);
            anyhow::bail!("cannot {what}: OpenCode did not finish in time");
        };
        let done = done?;
        if !done.status.success() {
            let said = String::from_utf8_lossy(&done.stderr);
            // The lines after the first tell where in OpenCode it happened.
            let first: Vec<String> = said.lines().find(|l| !l.trim().is_empty()).map(|l| l.chars().take(300).collect()).into_iter().collect();
            anyhow::bail!("cannot {what}: {}", crate::output::logged(&first));
        }
        Ok(())
    }
}

/// What the credentials are compared by, whatever order they are told in; `None` when one of them is no key.
fn digest(credentials: &[u8]) -> anyhow::Result<Option<String>> {
    let mut list: Vec<Value> = serde_json::from_slice(credentials).context("OpenCode's keys did not read as a list")?;
    if list.iter().any(|c| c.pointer("/value/type").and_then(Value::as_str) != Some("key")) {
        return Ok(None);
    }
    list.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    list.iter_mut().for_each(Value::sort_all_objects);
    Ok(Some(Sha256::digest(serde_json::to_vec(&list)?).iter().map(|b| format!("{b:02x}")).collect()))
}

/// The chat's session, when the account the agent runs on has it.
fn kept_session(config: &AgentsConfig, setup: &ChatSetup) -> Option<String> {
    let text = std::fs::read_to_string(setup.private_dir.join("acp-opencode-session")).ok()?;
    let mut fields = text.split_whitespace();
    let (ours, theirs, account) = (fields.next()?, fields.next()?, fields.next());
    (ours == setup.session_id && account == config.account_name().as_deref()).then(|| theirs.to_owned())
}
