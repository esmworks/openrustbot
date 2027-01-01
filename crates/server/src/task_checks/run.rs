//! Running one check. The bot can change what a check runs (a build script, a test), so its command is the project's
//! code and not the server's: it starts inside the walls that keep it from the server's data (`engine::walls`) and from
//! the sign-ins in the home, with the few variables an agent gets, and never without those walls. Whatever it started
//! ends with it.

use crate::App;
use anyhow::Context;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How much of the end of what a command printed is read into memory, and how much of it is kept, in characters.
const READ_MAX: usize = 64 * 1024;
pub(super) const KEPT: usize = 6000;
/// How long the reader is given to reach the end once the command and all it started are gone.
const LAST_WORDS: Duration = Duration::from_secs(2);
const GIT_SECONDS: u64 = 60;

/// What in the home a check is kept from: keys and other tools' sign-ins. What builds need there (`.cargo`, `.npm`,
/// `.config`) stays open.
const SIGN_INS: [&str; 10] = [".ssh", ".aws", ".gnupg", ".azure", ".kube", ".claude", ".codex", ".codezal", ".netrc", ".password-store"];

/// How a command ended.
pub(super) struct Ran {
    pub code: Option<i32>,
    pub timed_out: bool,
    pub ms: i64,
    pub output: String,
}

/// A run's own folder in the server's data for its temporary files, removed with it.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) async fn new(data: &Path) -> anyhow::Result<Scratch> {
        let dir = std::path::absolute(data.join("tmp").join(format!("check-{}", crate::new_id())))?;
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Ends the command and all it started when it is dropped, however the wait for it ended.
pub(crate) struct Group(pub(crate) Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            engine::platform::kill_group(pid);
        }
    }
}

/// `program` behind the walls: kept from the server's data but for `scratch` and `open`, and from the sign-ins in the
/// home, with the few variables an agent gets. It ends with the server, and all it starts can be ended with it.
pub(crate) fn walled(data: &Path, scratch: &Scratch, open: &[PathBuf], program: &Path) -> anyhow::Result<tokio::process::Command> {
    let home = engine::platform::home();
    let data = std::path::absolute(data)?;
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    // In the Docker image the home is the server's data folder itself: a check then gets an empty one.
    let lost = home.as_deref().is_none_or(|h| real(h).starts_with(real(&data)));
    let mut hidden = vec![data];
    if let Some(home) = home.as_deref().filter(|_| !lost) {
        hidden.extend(SIGN_INS.iter().map(|s| home.join(s)));
    }
    let open = std::iter::once(&scratch.0).chain(open).cloned().collect();
    let walls = engine::walls::Walls { hidden, open, readable: vec![] };
    let mut command = engine::walls::command(program, &walls).context("a command cannot be kept from the server's data on this computer")?;
    command.env_clear().envs(engine::passed_env()).env("TERM", "dumb").env("NO_COLOR", "1").env("TMPDIR", &scratch.0);
    if lost {
        command.env("HOME", &scratch.0);
    }
    command.stdin(std::process::Stdio::null());
    engine::platform::own_group(command.kill_on_drop(true));
    Ok(command)
}

fn command(app: &App, scratch: &Scratch, dir: &Path, script: &str) -> anyhow::Result<tokio::process::Command> {
    // A task's own copy of the project is kept in the server's data, and is the one thing there its checks are about.
    let own = crate::task_worktrees::around(&app.config.data_dir, dir);
    let mut command = walled(&app.config.data_dir, scratch, own.as_slice(), Path::new("/bin/sh"))?;
    command.arg("-c").arg(script).current_dir(dir);
    Ok(command)
}

/// Runs `script` in `dir` for at most `limit`. Dropping the call ends the command. Fails when it could not be started.
pub(super) async fn run(app: &App, scratch: &Scratch, dir: &Path, script: &str, limit: Duration) -> anyhow::Result<Ran> {
    let mut command = command(app, scratch, dir, script)?;
    let (mut read, write) = std::io::pipe()?;
    command.stdout(write.try_clone()?).stderr(write);
    let started = Instant::now();
    let child = engine::platform::spawn_tied(&mut command);
    // The command holds the pipe's other end too: with it open here the reader would never reach the end.
    drop(command);
    let mut child = child.context("the command did not start")?;
    let group = Group(child.id());
    let tail = Arc::new(Mutex::new(Vec::new()));
    let (done, ended) = tokio::sync::oneshot::channel();
    let into = tail.clone();
    // A thread of its own: something that left the group could hold the pipe open past the end, and a thread that waits
    // for it for ever is no loss to anyone.
    std::thread::Builder::new().name("check-output".into()).spawn(move || {
        let mut buffer = [0u8; 8192];
        while let Ok(n) = read.read(&mut buffer) {
            if n == 0 {
                break;
            }
            let mut tail = into.lock().unwrap_or_else(PoisonError::into_inner);
            tail.extend_from_slice(buffer.get(..n).unwrap_or_default());
            if tail.len() > 2 * READ_MAX {
                let over = tail.len() - READ_MAX;
                tail.drain(..over);
            }
        }
        let _ = done.send(());
    })?;
    let status = match tokio::time::timeout(limit, child.wait()).await {
        Ok(status) => Some(status?),
        Err(_) => None,
    };
    let ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    drop(group);
    let _ = tokio::time::timeout(LAST_WORDS, ended).await;
    let output = shown(&tail.lock().unwrap_or_else(PoisonError::into_inner));
    Ok(Ran { code: status.and_then(|s| s.code()), timed_out: status.is_none(), ms, output })
}

/// The end of what a command printed, as it is kept: without colours, the steps of a progress bar and what looks like
/// a key.
fn shown(printed: &[u8]) -> String {
    let text = String::from_utf8_lossy(printed);
    let lines: Vec<String> = text.lines().map(|l| engine::output::plain(l.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default())).collect();
    let text = engine::output::without_secrets(&lines.join("\n"));
    let text = engine::unseen::clean(text.trim());
    let count = text.chars().count();
    if count <= KEPT { text.into_owned() } else { format!("…{}", text.chars().skip(count - KEPT).collect::<String>()) }
}

/// The commit `dir` is on and a digest of all that was changed since, files git does not know yet included; nothing
/// where it is no git repository. Git runs behind the same walls, since a repository's settings can name programs.
pub(super) async fn standing(app: &App, scratch: &Scratch, dir: &Path) -> (Option<String>, Option<String>) {
    const SCRIPT: &str = "git rev-parse HEAD 2>/dev/null || exit 1\n\
        { git diff HEAD --binary --no-ext-diff --no-textconv; git ls-files -o --exclude-standard; \
        git ls-files -o --exclude-standard | git hash-object --stdin-paths --no-filters; } 2>/dev/null | git hash-object --stdin\n\
        printf '' | git hash-object --stdin";
    let Ok(ran) = run(app, scratch, dir, SCRIPT, Duration::from_secs(GIT_SECONDS)).await else { return (None, None) };
    let mut lines = ran.output.lines().map(str::to_owned);
    match (ran.code, lines.next(), lines.next(), lines.next()) {
        (Some(0), Some(base), Some(changes), Some(nothing)) => (Some(base), Some(changes).filter(|c| *c != nothing)),
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_the_end_without_colours_progress_and_keys() {
        assert_eq!(shown(b"\x1b[31mred\x1b[0m\n 10%\r 50%\r100%\r\nend\n"), "red\n100%\nend");
        let said = shown(b"API_KEY=sk-ant-REDACTED\n");
        assert!(!said.contains("abcdefghijkl"), "{said}");
        let long = shown("x".repeat(3 * KEPT).as_bytes());
        assert!(long.starts_with('…') && long.chars().count() == KEPT + 1);
    }
}
