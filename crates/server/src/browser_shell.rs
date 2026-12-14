//! The headless Chrome a bot browses in on the desktop app's own server, so a page it opens does not wake its whole
//! computer, and the one a page is looked at with there (`apps::preview`). Google's Chrome for Testing headless shell, pinned by version and digest, is downloaded into the data
//! folder the first time a bot needs a browser, once for all of them, and checked again at each start. It is a plain
//! program, not an `.app`, so it puts nothing in the Dock.
//!
//! Only macOS is pinned: the server's image carries its own Chromium, and the desktop app runs only there. Until the
//! download is done, or where it failed, a bot browses in the Chrome on its computer as before.

use crate::App;
use crate::browser::{Unavailable, find_binary};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::watch;

const NAME: &str = "chrome-headless-shell";
const VERSION: &str = "159.0.8154.59";

/// By the platform as `runtimes` names it: Chrome for Testing's name for it, and the zip's SHA-256. The digests were
/// taken from the downloads, whose MD5 matched the one Google's storage keeps for each file.
const BUILDS: [(&str, &str, &str); 2] = [
    ("darwin-arm64", "mac-arm64", "ecc6d4de24a3b0319fd1c6b7c284d05c6798ce4649c4b74a7d657fd6ad1b4c3b"),
    ("darwin-x64", "mac-x64", "a4d6ed656087e7465f2a72a59878680497b3b1771c38fa10292b576bd0bc6566"),
];

/// How long a step waits for the download before it browses on the computer instead. The download goes on after.
const WAIT: Duration = Duration::from_secs(90);

/// How long after a failed download the next step tries again.
const AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Fetching(watch::Receiver<bool>),
    Ready(PathBuf),
    Failed(Instant),
}

/// One download of a pinned program, shared by every bot that needs it: the headless shell, or the app's engine
/// (`engine_install`).
#[derive(Default)]
pub struct Shell(Mutex<State>);

/// The shell pinned for this machine, and where it goes in the data folder; none where nothing is pinned.
pub(crate) fn pinned(data_dir: &std::path::Path) -> Option<runtimes::Pinned> {
    let platform = runtimes::platform()?;
    let (_, cft, sha256) = BUILDS.iter().find(|(p, _, _)| *p == platform)?;
    let root = format!("{NAME}-{cft}");
    let dir = std::path::absolute(data_dir).ok()?.join(runtimes::DIR).join(NAME).join(format!("{VERSION}-{platform}"));
    Some(runtimes::Pinned {
        name: NAME.to_owned(),
        version: VERSION.to_owned(),
        platform: platform.to_owned(),
        artifact: runtimes::Artifact {
            url: format!("https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{cft}/{root}.zip"),
            sha256: Some((*sha256).to_owned()),
            sha512: None,
            executable: format!("{root}/{NAME}"),
            root,
            package: None,
        },
        dir,
    })
}

/// Whether a shell is pinned for this machine, so a browser can be had here even with none installed.
pub(crate) fn pinned_here() -> bool {
    runtimes::platform().is_some_and(|platform| BUILDS.iter().any(|(p, _, _)| *p == platform))
}

/// The browser program to start here: the one the person named in `OPENRUSTBOT_CHROMIUM`, else the pinned shell once
/// it is installed, else a headless one found on the machine, else the pinned shell downloaded now, waited for a while.
/// One found is taken before a download so that a machine that has one fetches nothing; once the shell is installed it
/// comes first, as its version is known.
pub(crate) async fn binary(app: &App) -> Result<PathBuf, Unavailable> {
    if named() || !pinned_here() {
        return find_binary();
    }
    if installed(app)
        && let Some(shell) = ready(app, WAIT).await
    {
        return Ok(shell);
    }
    match find_binary() {
        Ok(found) => Ok(found),
        Err(why) => ready(app, WAIT).await.ok_or(why),
    }
}

/// Whether a bot can browse here now, without waiting: a browser is named, installed or found. Starts nothing.
pub(crate) fn found_here(app: &App) -> bool {
    named() || installed(app) || find_binary().is_ok()
}

/// [`found_here`], starting the download where no browser is; it says no until that is done.
pub(crate) fn here_now(app: &App) -> bool {
    if found_here(app) {
        return true;
    }
    if pinned_here() {
        drop(start(app));
    }
    false
}

/// Waits a while for the download where a bot has no browser here yet, so its first page need not wake its computer.
pub(crate) async fn prepare(app: &App) {
    if !here_now(app) {
        let _ = ready(app, WAIT).await;
    }
}

fn named() -> bool {
    std::env::var_os(crate::browser::ENV).is_some_and(|v| !v.is_empty())
}

/// Whether the shell is installed, or was by an earlier start: its install is then only checked, not downloaded.
fn installed(app: &App) -> bool {
    if matches!(*app.browsers.shell.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner), State::Ready(_)) {
        return true;
    }
    pinned(&app.config.data_dir).is_some_and(|p| p.dir.join(runtimes::MARKER).is_file())
}

/// The shell once it is installed, starting its download unless one runs or failed lately; none if it is not there
/// within `wait`.
async fn ready(app: &App, wait: Duration) -> Option<PathBuf> {
    let pinned = pinned(&app.config.data_dir)?;
    ready_on(&app.browsers.shell, pinned, wait).await
}

fn start(app: &App) -> Option<watch::Receiver<bool>> {
    let pinned = pinned(&app.config.data_dir)?;
    begin(&app.browsers.shell, pinned)
}

/// The download under way, started unless one runs; none when the shell is there or failed lately.
fn begin(shell: &std::sync::Arc<Shell>, pinned: runtimes::Pinned) -> Option<watch::Receiver<bool>> {
    let mut state = shell.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match &*state {
        State::Ready(_) => None,
        State::Failed(at) if at.elapsed() < AGAIN_AFTER => None,
        State::Fetching(done) => Some(done.clone()),
        State::Idle | State::Failed(_) => {
            let (tell, done) = watch::channel(false);
            *state = State::Fetching(done.clone());
            tokio::spawn(fetch(shell.clone(), pinned, tell));
            Some(done)
        }
    }
}

/// The program's executable once it is installed, starting its download unless one runs or failed lately; none if it
/// is not there within `wait`.
pub(crate) async fn ready_on(shell: &std::sync::Arc<Shell>, pinned: runtimes::Pinned, wait: Duration) -> Option<PathBuf> {
    if let Some(mut done) = begin(shell, pinned) {
        let _ = tokio::time::timeout(wait, done.wait_for(|done| *done)).await;
    }
    match &*shell.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
        State::Ready(p) => Some(p.clone()),
        _ => None,
    }
}

async fn fetch(shell: std::sync::Arc<Shell>, pinned: runtimes::Pinned, tell: watch::Sender<bool>) {
    let got = match runtimes::client() {
        Ok(client) => runtimes::ensure(&client, &pinned, runtimes::Limits::default()).await,
        Err(e) => Err(e),
    };
    let now = match got {
        Ok(exe) => {
            forget_others(&pinned.dir);
            State::Ready(exe)
        }
        Err(e) => {
            tracing::warn!(name = %pinned.name, version = %pinned.version, "could not be installed; bots browse without it for now: {e:#}");
            State::Failed(Instant::now())
        }
    };
    *shell.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = now;
    let _ = tell.send(true);
}

/// Removes the installs of earlier versions: a browser is not pinned back, and each takes some 200 MB.
fn forget_others(current: &std::path::Path) {
    let (Some(base), Some(name)) = (current.parent(), current.file_name()) else { return };
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        let other = entry.file_name();
        if other != name
            && !other.to_string_lossy().starts_with('.')
            && entry.path().is_dir()
            && let Err(e) = std::fs::remove_dir_all(entry.path())
        {
            tracing::warn!(dir = %entry.path().display(), "an earlier headless browser could not be removed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_pinned_for_both_macs_with_a_digest_each() {
        for (platform, cft, sha256) in BUILDS {
            assert!(platform.starts_with("darwin-"), "{platform}");
            assert!(cft.starts_with("mac-"), "{cft}");
            assert_eq!(sha256.len(), 64);
            assert!(sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{sha256}");
        }
        if let Some(p) = pinned(std::path::Path::new("/data")) {
            assert!(p.artifact.url.starts_with("https://storage.googleapis.com/chrome-for-testing-public/"));
            assert!(p.artifact.url.ends_with(".zip"));
            assert!(p.executable().starts_with("/data/runtimes/chrome-headless-shell/"));
            assert!(p.executable().ends_with(format!("{}/{NAME}", p.artifact.root)));
        }
    }

    #[tokio::test]
    async fn bots_that_need_the_shell_at_once_share_one_download() {
        use sha2::Digest;
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut h = tar::Header::new_gnu();
        let program = b"#!/bin/sh\necho shell\n";
        h.set_size(program.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        tar.append_data(&mut h, "shell/run", &program[..]).unwrap();
        let body = tar.into_inner().unwrap().finish().unwrap();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (counted, served) = (hits.clone(), body.clone());
        let route = axum::routing::get(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let served = served.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(200)).await;
                served
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/shell.tar.gz", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/shell.tar.gz", route)).await.unwrap() });
        let data = tempfile::tempdir().unwrap();
        let pinned = runtimes::Pinned {
            name: NAME.to_owned(),
            version: "1".into(),
            platform: "test".into(),
            artifact: runtimes::Artifact {
                url,
                sha256: Some(sha2::Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect()),
                sha512: None,
                root: "shell".into(),
                executable: "shell/run".into(),
                package: None,
            },
            dir: data.path().join("runtimes/chrome-headless-shell/1-test"),
        };
        let shell = std::sync::Arc::new(Shell::default());
        let wait = Duration::from_secs(20);
        let (a, b) = tokio::join!(ready_on(&shell, pinned.clone(), wait), ready_on(&shell, pinned.clone(), wait));
        assert_eq!(a, Some(pinned.executable()));
        assert_eq!(b, a);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "one download for both");
        assert_eq!(ready_on(&shell, pinned.clone(), Duration::ZERO).await, a, "and none after");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    #[ignore = "downloads about 100 MB from Google"]
    async fn the_pinned_shell_downloads_checks_out_and_runs() {
        let data = tempfile::tempdir().unwrap();
        let Some(p) = pinned(data.path()) else { return };
        let earlier = p.dir.with_file_name("158.0.0.0-earlier");
        std::fs::create_dir_all(&earlier).unwrap();
        let exe = runtimes::ensure(&runtimes::client().unwrap(), &p, runtimes::Limits::default()).await.unwrap();
        forget_others(&p.dir);
        assert!(!earlier.exists() && p.dir.is_dir(), "only the pinned version is kept");
        assert!(p.dir.join(runtimes::MARKER).is_file());
        let out = std::process::Command::new(&exe).arg("--version").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains(VERSION), "{said}");
    }
}
