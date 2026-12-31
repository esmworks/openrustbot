//! Local mode: the desktop app runs the server on this computer as a process of its own, so the bots go on when
//! the window closes or the app fails. A server already running on the data folder is joined, never doubled.
//!
//! A running server names itself in `<data>/server.json` (its pid and port). That file is only a hint: the
//! server counts as running when its port answers with the folder's access key.

mod scripts;

use crate::{Api, Endpoint};
use anyhow::{Context, bail};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// What the server is told so it marks itself as the desktop's (`server::STARTED_BY_DESKTOP`).
const STARTED_BY_DESKTOP: &str = "OPENRUSTBOT_STARTED_BY_DESKTOP";

/// How long a starting server has to answer.
pub const START_WAIT: Duration = Duration::from_secs(30);

/// The server the app talks to in local mode.
#[derive(Debug)]
pub struct Local {
    pub endpoint: Endpoint,
    /// The server's pid when the desktop app started it, now or before it was last closed; quitting the app
    /// stops it. A server started by hand goes on.
    pub stop_on_quit: Option<u32>,
}

/// What `server.json` says, if it names a process that runs.
fn mark(data_dir: &Path) -> Option<protocol::LocalServer> {
    let mark: protocol::LocalServer = serde_json::from_slice(&std::fs::read(data_dir.join(protocol::LOCAL_SERVER_FILE)).ok()?).ok()?;
    alive(mark.pid).then_some(mark)
}

pub use crate::process::{alive, stop};

/// The pid of the server running on `data_dir`, as its `server.json` names it.
pub fn pid(data_dir: &Path) -> Option<u32> {
    mark(data_dir).map(|m| m.pid)
}

/// The server running on `data_dir`, if one answers there with the folder's key.
pub async fn running(data_dir: &Path) -> Option<Endpoint> {
    joined(data_dir).await.map(|l| l.endpoint)
}

/// The server running on `data_dir`, and whether quitting the app stops it.
pub async fn joined(data_dir: &Path) -> Option<Local> {
    match ask(data_dir, ASK_WITHIN).await {
        Asked::Joined(local) => Some(local),
        Asked::Silent(_) | Asked::Nothing => None,
    }
}

/// How long the server named in `server.json` is given to answer when it is looked for.
const ASK_WITHIN: Duration = Duration::from_secs(3);

/// What asking the server named in a data folder's `server.json` found.
enum Asked {
    Joined(Local),
    /// The server's own process runs there but gave no answer in time, or an error: busy, still starting, or hung.
    /// It is not gone, so a second server would only stop on the folder's lock.
    Silent(u32),
    /// No server to join: none runs, or what has its port is another program.
    Nothing,
}

/// The key the server on `data_dir` gives programs on its machine, which goes on opening it when the access key is
/// changed or asked for together with a code; the access key of a server too old to give one.
pub fn key(data_dir: &Path) -> Option<String> {
    [protocol::LOCAL_KEY_FILE, "access-key"].iter().find_map(|name| std::fs::read_to_string(data_dir.join(name)).ok()).map(|key| key.trim().to_owned())
}

async fn ask(data_dir: &Path, within: Duration) -> Asked {
    let Some(mark) = mark(data_dir) else { return Asked::Nothing };
    let Some(key) = key(data_dir) else { return Asked::Nothing };
    let endpoint = Endpoint { base: format!("http://127.0.0.1:{}", mark.port), key };
    match tokio::time::timeout(within, state_status(&Api::new(endpoint.clone()))).await {
        Ok(Ok(status)) if status.is_success() => Asked::Joined(Local { endpoint, stop_on_quit: mark.desktop.then_some(mark.pid) }),
        // Another program may have the port by now; it does not know the key.
        Ok(Ok(reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN)) => Asked::Nothing,
        _ if is_server(mark.pid) => Asked::Silent(mark.pid),
        _ => Asked::Nothing,
    }
}

/// How the server answers when asked for its state. Its state is not read: an app older or newer than the server may
/// not read it, and the server serves all the same.
async fn state_status(api: &Api) -> anyhow::Result<reqwest::StatusCode> {
    Ok(api.sent(api.http.get(api.url("/api/state"))).await?.status())
}

/// Waits for the server `pid`, whose process runs on the folder but has not answered, as long as a starting server is
/// waited for ([`Waiting`]). Its local once it answers; none when its process ended meanwhile.
async fn wait_for(data_dir: &Path, pid: u32) -> anyhow::Result<Option<Local>> {
    let mut waiting = Waiting::new(data_dir, START_WAIT);
    loop {
        match ask(data_dir, ASK_WITHIN).await {
            Asked::Joined(local) => return Ok(Some(local)),
            Asked::Nothing if !alive(pid) => return Ok(None),
            _ if waiting.over() => {
                bail!("the server ({pid}) runs on {} but does not answer; see {}", data_dir.display(), data_dir.join("server.log").display())
            }
            _ => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

/// Whether the last server on `data_dir` crashed: its `server.json` is still there but names a process that is
/// gone, or one another program has by now. A server stopped on request takes the file away, so it is not taken for a
/// crash.
pub fn crashed(data_dir: &Path) -> bool {
    std::fs::read(data_dir.join(protocol::LOCAL_SERVER_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<protocol::LocalServer>(&b).ok())
        .is_some_and(|mark| !is_server(mark.pid))
}

/// How the server on a data folder is doing, for an app that watches it.
#[derive(Debug, PartialEq, Eq)]
pub enum Health {
    /// It answered, an error included: it serves.
    Answers,
    /// Its process runs but did not answer in time, or does not take connections: it hangs, or is too busy.
    Silent(u32),
    /// No server process runs there.
    Gone,
}

/// Asks the server on `data_dir` for its state and waits `within` for an answer.
pub async fn health(data_dir: &Path, within: Duration) -> Health {
    let Some(mark) = mark(data_dir) else { return Health::Gone };
    // A pid named in an old file may belong to another program by now; that one is never taken for the server.
    if !is_server(mark.pid) {
        return Health::Gone;
    }
    // Without the key it cannot be asked; that is no sign of a hang, so it is not ended for it.
    let Some(key) = key(data_dir) else { return Health::Answers };
    let api = Api::new(Endpoint { base: format!("http://127.0.0.1:{}", mark.port), key });
    match tokio::time::timeout(within, state_status(&api)).await {
        // Any answer, an error status or a state this app cannot read included, comes from a server that serves.
        Ok(Ok(_)) => Health::Answers,
        _ => Health::Silent(mark.pid),
    }
}

/// Whether `pid` runs the server program: under the name it is installed with, or as the program this app starts
/// ([`server_bin`]), which `OPENRUSTBOT_SERVER_BIN` may name otherwise, through a link or not.
fn is_server(pid: u32) -> bool {
    let Some(name) = crate::process::program_name(pid) else { return false };
    name == "openrustbot-server" || server_names().contains(&name)
}

fn server_names() -> Vec<String> {
    let bin = server_bin();
    let real = std::fs::canonicalize(&bin).ok();
    [Some(bin), real].into_iter().flatten().filter_map(|path| program_of(&path)).collect()
}

/// A program file's name as [`crate::process::program_name`] gives it: without `.exe`.
fn program_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(std::env::consts::EXE_SUFFIX).unwrap_or(name).to_owned())
}

/// Ends the server `pid` that stopped answering and starts `server_bin` in its place. It is asked to stop first,
/// so a server that only answers slowly still saves its running turns; one that does not stop is killed.
pub async fn replace(data_dir: &Path, pid: u32, server_bin: &Path, extra: &[&str]) -> anyhow::Result<Local> {
    if is_server(pid) && !end(data_dir, pid).await {
        bail!("the server ({pid}) does not stop");
    }
    join_or_start(data_dir, server_bin, extra).await
}

/// Ends the server `pid` on `data_dir`: it is asked to stop first, so it saves its running turns, and killed when it
/// has not stopped in a while, a hung one included. Whether it ended.
async fn end(data_dir: &Path, pid: u32) -> bool {
    stop(pid);
    if ended_within(pid, Duration::from_secs(10)).await {
        return true;
    }
    crate::process::kill(pid);
    let ended = ended_within(pid, Duration::from_secs(5)).await;
    // Killed, it could not end the browsers it started, which would hold their profiles from the next server.
    crate::process::end_browsers(&data_dir.join("browsers"));
    ended
}

async fn ended_within(pid: u32, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while alive(pid) {
        if Instant::now() > deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

/// Where the server on `data_dir` is, for an app whose connection dropped.
#[derive(Debug)]
pub enum Found {
    Running(Local),
    /// The last one crashed and this one was started in its place.
    Restarted(Local),
    /// None runs, and the last one was stopped on request (or never ran): starting one now would undo the stop.
    Stopped,
}

/// The server running on `data_dir`; when the last one crashed, `server_bin` is started in its place (with
/// `extra` arguments), as the app does when it opens.
pub async fn find_or_restart(data_dir: &Path, server_bin: &Path, extra: &[&str]) -> anyhow::Result<Found> {
    match ask(data_dir, ASK_WITHIN).await {
        Asked::Joined(local) => return Ok(Found::Running(local)),
        // It runs, only slowly; it is neither stopped nor crashed.
        Asked::Silent(pid) => {
            if let Some(local) = wait_for(data_dir, pid).await? {
                return Ok(Found::Running(local));
            }
        }
        Asked::Nothing => {}
    }
    if !crashed(data_dir) {
        return Ok(Found::Stopped);
    }
    join_or_start(data_dir, server_bin, extra).await.map(Found::Restarted)
}

/// The server would not open the folder's data: a newer version saved it.
#[derive(Debug)]
pub struct NewerData;

impl std::fmt::Display for NewerData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the data was saved by a newer version")
    }
}

impl std::error::Error for NewerData {}

/// Joins the server running on `data_dir`, or starts `server_bin` on it (with `extra` arguments) and waits until
/// it answers. The server runs in a process group of its own, writing to `<data>/server.log`, so it outlives
/// this app.
pub async fn join_or_start(data_dir: &Path, server_bin: &Path, extra: &[&str]) -> anyhow::Result<Local> {
    match ask(data_dir, ASK_WITHIN).await {
        Asked::Joined(local) => return Ok(local),
        // A second server would only stop on the folder's lock, so the one there is waited for.
        Asked::Silent(pid) => {
            if let Some(local) = wait_for(data_dir, pid).await? {
                return Ok(local);
            }
        }
        Asked::Nothing => {}
    }
    // Said plainly rather than as the system's "No such file or directory" after the path.
    if server_bin.is_absolute() && !server_bin.exists() {
        bail!(
            "the server program is missing: {} (a development build needs `cargo build --bin openrustbot-server` in its checkout, or OPENRUSTBOT_SERVER_BIN)",
            server_bin.display()
        );
    }
    std::fs::create_dir_all(data_dir).with_context(|| format!("cannot make {}", data_dir.display()))?;
    let log_path = data_dir.join("server.log");
    let log = std::fs::OpenOptions::new().create(true).append(true).open(&log_path)?;
    let before = log.metadata().map_or(0, |m| m.len());
    let mut command = Command::new(server_bin);
    // The person's shell's search path, so the server finds the agents and tools installed for them.
    let path = tokio::task::spawn_blocking(|| crate::login_path::widened(std::env::var_os("PATH"))).await.ok().flatten();
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command
        .arg("--data-dir")
        .arg(data_dir)
        .args(["--listen", "127.0.0.1:0"])
        .args(extra)
        .env(STARTED_BY_DESKTOP, "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    crate::process::detach(&mut command);
    let mut child = command.spawn().with_context(|| format!("cannot start {}", server_bin.display()))?;
    let pid = child.id();
    let mut waiting = Waiting::new(data_dir, START_WAIT);
    loop {
        if let Some(status) = child.try_wait()? {
            // Another app may have started one on the folder at the same moment; that one is joined.
            if let Some(local) = joined(data_dir).await {
                return Ok(local);
            }
            if status.code() == Some(protocol::NEWER_DATA_EXIT) {
                return Err(NewerData.into());
            }
            match why_stopped(&log_path, before) {
                Some(why) => bail!("{why} ({})", log_path.display()),
                None => bail!("the server stopped as it started ({status}); see {}", log_path.display()),
            }
        }
        let mine = std::fs::read(data_dir.join(protocol::LOCAL_SERVER_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<protocol::LocalServer>(&b).ok())
            .is_some_and(|m| m.pid == pid);
        if mine && let Some(local) = joined(data_dir).await {
            // It runs on after this app; while the app runs, its end is collected so it does not stay a zombie.
            reap(child);
            return Ok(local);
        }
        if waiting.over() {
            // A hung server takes no stop request; left running, it would keep the folder from every later one.
            end(data_dir, pid).await;
            reap(child);
            bail!("the server did not answer in time; see {}", log_path.display());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The most of a server's last error that is shown, in characters.
const WHY_SHOWN: usize = 600;

/// What the server gave as the reason it stopped, from what it wrote to its log past the first `before` bytes: an
/// earlier start's error may stand before them, and is not this one's.
fn why_stopped(log: &Path, before: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(log).ok()?;
    file.seek(SeekFrom::Start(before)).ok()?;
    let mut wrote = Vec::new();
    file.read_to_end(&mut wrote).ok()?;
    last_error(&String::from_utf8_lossy(&wrote))
}

/// The error a program ended with, as Rust prints one returned from `main` (`Error: …`, then its causes under
/// `Caused by:`), in one line.
fn last_error(wrote: &str) -> Option<String> {
    let lines: Vec<&str> = wrote.lines().collect();
    let at = lines.iter().rposition(|l| l.starts_with("Error: "))?;
    let said = lines.iter().skip(at).map(|l| l.strip_prefix("Error: ").unwrap_or(l).trim());
    let said = said.take_while(|l| !l.starts_with("Stack backtrace:")).filter(|l| !l.is_empty() && *l != "Caused by:");
    // Several causes are numbered, `0: …`.
    let plain = said.map(|l| l.split_once(": ").filter(|(n, _)| n.parse::<u32>().is_ok()).map_or(l, |(_, rest)| rest));
    let why: String = plain.collect::<Vec<_>>().join(": ").chars().take(WHY_SHOWN).collect();
    (!why.is_empty()).then_some(why)
}

/// How long a starting server is waited for: [`START_WAIT`], and longer while it converts its database (encrypting
/// or decrypting it, see the server's `db_seal`), which takes longer on a large one and after which it answers. That
/// time is given while the new file still changes: one a cut-short conversion left behind, or a conversion that
/// stopped moving, does not hold the wait open.
struct Waiting {
    converting: PathBuf,
    wait: Duration,
    deadline: Instant,
    seen: Option<(u64, SystemTime)>,
}

impl Waiting {
    fn new(data_dir: &Path, wait: Duration) -> Self {
        Waiting { converting: data_dir.join(protocol::DATABASE_CONVERTING_FILE), wait, deadline: Instant::now() + wait, seen: None }
    }

    /// Whether the wait is over, looked at now.
    fn over(&mut self) -> bool {
        let now = std::fs::metadata(&self.converting).ok().map(|m| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        if now.is_some() && now != self.seen {
            self.deadline = self.deadline.max(Instant::now() + self.wait);
        }
        self.seen = now;
        Instant::now() > self.deadline
    }
}

/// Waits for the end of a server this app started, on a thread of its own, so its exit is read and it does not
/// stay in the process table as a zombie until the app quits. Waiting does not end it.
fn reap(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}


/// Where the desktop keeps its local server's data when not told: the platform's place for app data.
pub fn default_data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    if cfg!(windows) {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        local.unwrap_or_else(|| home.join("AppData/Local")).join("openrustbot")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/openrustbot")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("openrustbot")
    }
}

/// The server executable: `OPENRUSTBOT_SERVER_BIN`, else `openrustbot-server` next to this program, as the bundled
/// app has it. A development build of the desktop app, which builds in `apps/desktop/target` because the desktop
/// app is a Cargo workspace of its own, also finds the server built in its checkout's `target` (`dev_server_bin`).
pub fn server_bin() -> PathBuf {
    if let Some(bin) = std::env::var_os("OPENRUSTBOT_SERVER_BIN") {
        return bin.into();
    }
    let me = std::env::current_exe().unwrap_or_default();
    let beside = me.with_file_name(server_file_name());
    if cfg!(debug_assertions) && !beside.exists() {
        return dev_server_bin(&me).filter(|bin| bin.exists()).unwrap_or(beside);
    }
    beside
}

fn server_file_name() -> String {
    format!("openrustbot-server{}", std::env::consts::EXE_SUFFIX)
}

/// For `<checkout>/apps/desktop/target/<profile>/<app>`, the server of the same checkout and build profile:
/// `<checkout>/target/<profile>/openrustbot-server`. Only that one, so a development run never starts a server
/// built from other code than its own.
fn dev_server_bin(me: &Path) -> Option<PathBuf> {
    let profile_dir = me.parent()?;
    let target = profile_dir.parent()?;
    let desktop = target.parent()?;
    let apps = desktop.parent()?;
    let names = [target.file_name()?, desktop.file_name()?, apps.file_name()?];
    if names != ["target", "desktop", "apps"] {
        return None;
    }
    Some(apps.parent()?.join("target").join(profile_dir.file_name()?).join(server_file_name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_development_desktop_finds_its_checkouts_server() {
        let me = Path::new("/src/openrustbot/apps/desktop/target/debug/openrustbot-desktop");
        let want = Path::new("/src/openrustbot/target/debug").join(server_file_name());
        assert_eq!(dev_server_bin(me), Some(want));
    }

    #[test]
    fn a_program_is_named_as_its_process_shows_it() {
        let bin = Path::new("/opt/orb/bin/orb-server").with_extension(std::env::consts::EXE_EXTENSION);
        assert_eq!(program_of(&bin).as_deref(), Some("orb-server"));
    }

    #[test]
    fn the_error_a_server_ended_with_is_told_in_one_line_with_its_causes() {
        let one = "INFO listening\nError: the key in /d/secret-key cannot be used\n\nCaused by:\n    it is zero-filled\n";
        assert_eq!(last_error(one).as_deref(), Some("the key in /d/secret-key cannot be used: it is zero-filled"));
        let more = "Error: a\n\nCaused by:\n    0: b\n    1: c: d\n\nStack backtrace:\n   0: main\n";
        assert_eq!(last_error(more).as_deref(), Some("a: b: c: d"));
        assert_eq!(last_error("INFO listening\nINFO stopping\n"), None);
        assert_eq!(last_error(&format!("Error: {}", "ğ".repeat(5000))).map(|w| w.chars().count()), Some(WHY_SHOWN));
    }

    /// The person reads why it stopped, not only that it did, and not what an earlier start stopped on.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_that_cannot_start_says_why() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("server");
        let start = async |script: &str| {
            std::fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            format!("{:#}", join_or_start(&dir.path().join("data"), &bin, &[]).await.unwrap_err())
        };
        let said = start("echo 'Error: the access key is damaged' >&2; exit 1").await;
        assert!(said.starts_with("the access key is damaged") && said.contains("server.log"), "{said}");
        let said = start("exit 3").await;
        assert!(said.starts_with("the server stopped as it started") && !said.contains("damaged"), "{said}");
    }

    #[test]
    fn a_conversion_holds_the_wait_open_only_while_its_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(protocol::DATABASE_CONVERTING_FILE);
        let wait = Duration::from_millis(300);

        // A file a cut-short conversion left behind does not keep the wait open.
        std::fs::write(&file, b"left").unwrap();
        let mut waiting = Waiting::new(dir.path(), wait);
        assert!(!waiting.over());
        std::thread::sleep(wait * 2);
        assert!(waiting.over());

        // One that grows does, past the time a start is given.
        let mut waiting = Waiting::new(dir.path(), wait);
        for n in 0..6 {
            std::fs::write(&file, vec![0u8; 10 + n]).unwrap();
            assert!(!waiting.over(), "still converting after {n} steps");
            std::thread::sleep(wait / 2);
        }
    }

    /// A server that does not take the request to stop is killed, and the browsers it started go with it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_that_does_not_stop_is_killed_with_its_browsers() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("browsers").join("bot1");
        let spawn = |script: &str, name: String| std::process::Command::new("sh").args(["-c", script, &name]).spawn().unwrap();
        // The shell tells once it ignores TERM: asked to stop before that, it would end at once and never be killed.
        let ready = dir.path().join("ready");
        let mut server = spawn(&format!("trap '' TERM; touch '{}'; while :; do sleep 1; done", ready.display()), "server".into());
        let mut browser = spawn("while :; do sleep 1; done", format!("--user-data-dir={}", profile.display()));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.exists() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(ready.exists(), "the server shell starts");
        assert!(end(dir.path(), server.id()).await, "the server ends");
        server.wait().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive(browser.id()) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!alive(browser.id()), "the browser it left ends too");
        browser.wait().unwrap();
    }

    #[test]
    fn an_installed_app_has_no_development_server() {
        assert_eq!(dev_server_bin(Path::new("/Applications/OpenRustBot.app/Contents/MacOS/openrustbot-desktop")), None);
        assert_eq!(dev_server_bin(Path::new("/src/other/target/debug/openrustbot-desktop")), None);
    }
}
