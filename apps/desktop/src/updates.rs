//! The app updates itself from OpenRustBot's releases on GitHub.
//!
//! Each release carries, per system and processor, a small description of the app
//! (`openrustbot-desktop-<system>-<arch>.json`: its version, file name, SHA-256 and size) next to the packed app. The app reads the latest release's description at
//! start and every few hours. A newer version is downloaded, checked against the description, unpacked with `ditto`
//! (which keeps the links and attributes a signature covers) and taken only when it is signed by the same developer
//! as the running app, under the same bundle id, with the version the description names. The file and its
//! description come from the same place, so the checksum only catches a broken download; the signature is the check
//! that counts.
//!
//! The running app is replaced only when the person restarts into the new version or quits: the local server is
//! started from the program beside this one, so a bundle swapped while the app runs would have the old app start the
//! new server. A copy that cannot be replaced (unsigned, run from a disk image or macOS's read-only copy of a
//! download, or in a folder the person cannot write) only says a new version is out and opens its page.
//!
//! Windows and Linux copies are not signed, so nothing could tell a new version from a forged one: they only say a new
//! version is out and open its page, where the person takes it as they took this one.

use crate::panels::Loaded;
use crate::settings::{card, item};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming};
use rune::El;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Where releases are published: public, so the app reads them without signing in.
pub const RELEASES: &str = "https://github.com/esmworks/openrustbot/releases";
/// Stands in for [`RELEASES`] in a test, with the same `latest/download/…` and `download/v…/…` paths under it.
const FEED_ENV: &str = "OPENRUSTBOT_UPDATE_FEED";
const BUNDLE_ID: &str = "com.openrustbot.desktop";
/// How often a running app looks for a new release after the look at start.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How long the local server may take to stop before the update goes ahead without it.
const STOP_WITHIN: Duration = Duration::from_secs(20);

/// A release's description of the app for one processor.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

/// Why this copy is updated by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// Not signed by a developer, so there is no signature a new version could be held to.
    Unsigned,
    /// Run from a disk image or macOS's read-only copy of a download.
    Transient,
    /// The folder it is in is not the person's to write.
    NotWritable,
}

/// Whether and how this copy can be replaced.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The app at this path, signed by this team, is replaced in place.
    Here { app: PathBuf, team: String },
    ByHand(Why),
    /// Not an app bundle (a build run straight from its folder): no updates at all.
    None,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Idle,
    Checking,
    Current,
    /// A newer version is out; this copy is replaced by hand.
    ByHand(String),
    Downloading(String),
    /// Downloaded and checked; it waits for a restart or the next quit.
    Ready(String),
    Installing(String),
    Failed(String),
    /// A newer version is out, but what was downloaded was not taken, and why. Another look may bring the same file, so
    /// the page it can be taken from by hand is offered too.
    NotTaken(String, String),
}

#[derive(Default)]
pub struct Updates {
    pub stage: Stage,
    pub place: Option<Place>,
    started: bool,
    /// The person chose to restart once no bot is at work.
    pub when_idle: bool,
}

#[derive(Debug)]
pub enum Event {
    /// Time for the look every few hours.
    Due,
    Checked { place: Place, found: Result<Option<Manifest>, String>, timed: bool },
    /// The version and its checked copy.
    Downloaded(Result<(String, PathBuf), String>),
    /// The new version is in place; the app quits into it.
    Installed,
    InstallFailed(String),
}

/// A version that is ready: the app it replaces and the checked copy that replaces it. Kept here as well as on the
/// screen, so quitting installs it after the window has gone.
static STAGED: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);
static QUIT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How the app quits, for a restart into a new version.
pub fn quit_with(quit: impl Fn() + Send + Sync + 'static) {
    let _ = QUIT.set(Box::new(quit));
}

/// `1.2.3`, with or without a leading `v`; a pre-release or anything else is not taken.
pub fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Whether `offered` is a later version than `running`.
pub fn newer(offered: &str, running: &str) -> bool {
    matches!((version(offered), version(running)), (Some(a), Some(b)) if a > b)
}

/// The name of the description for a system (`std::env::consts::OS`) and processor. Installed Macs look for
/// `openrustbot-desktop-mac-<arch>.json`, so a Mac's name stays as it was.
pub fn manifest_name(os: &str, arch: &str) -> String {
    let system = if os == "macos" { "mac" } else { os };
    format!("openrustbot-desktop-{system}-{arch}.json")
}

/// How this system's app is packed: a tarball on Linux, which keeps the programs' executable bit; a zip elsewhere.
const ARCHIVE: &str = if cfg!(target_os = "linux") { ".tar.gz" } else { ".zip" };

/// Set when the app is built for a release (`package.sh`): a copy built from source has no release to follow.
const PACKAGED: bool = option_env!("OPENRUSTBOT_PACKAGED").is_some();

pub fn parse_manifest(body: &[u8]) -> Result<Manifest, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("the release's description is not JSON: {e}"))?;
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned).ok_or_else(|| format!("the release's description has no {k}"));
    let m = Manifest {
        version: text("version")?,
        name: text("name")?,
        sha256: text("sha256")?.to_ascii_lowercase(),
        size: v.get("size").and_then(|x| x.as_u64()).ok_or("the release's description has no size")?,
    };
    // The name goes into a URL and a file path; the checksum is compared as text.
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && !s.starts_with('.');
    if version(&m.version).is_none() || !plain(&m.name) || !m.name.ends_with(ARCHIVE) || m.sha256.len() != 64 || !m.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the release's description is not one this app reads".into());
    }
    Ok(m)
}

fn feed() -> String {
    std::env::var(FEED_ENV).ok().filter(|f| !f.is_empty()).unwrap_or_else(|| RELEASES.to_owned()).trim_end_matches('/').to_owned()
}

/// The page of a release, with its notes and files.
pub fn release_page(version: &str) -> String {
    format!("{RELEASES}/tag/v{version}")
}

/// The `.app` this program runs in.
fn own_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (exe.parent()?.file_name()? == "MacOS" && app.extension()? == "app").then(|| app.to_owned())
}

/// Whether the app at `path` is in a place macOS keeps it from updating itself.
pub fn transient(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.contains("/AppTranslocation/") || s.starts_with("/Volumes/")
}

/// The team that signed `app`, from `codesign`; none for an unsigned or ad hoc signed one.
fn team_of(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/codesign").arg("-dv").arg("--verbose=2").arg(app).output().ok()?;
    let said = String::from_utf8_lossy(&out.stderr);
    let team = said.lines().find_map(|l| l.strip_prefix("TeamIdentifier="))?.trim();
    (!team.is_empty() && team.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| team.to_owned())
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".openrustbot-update-probe-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn place() -> Place {
    if !cfg!(target_os = "macos") {
        return if PACKAGED { Place::ByHand(Why::Unsigned) } else { Place::None };
    }
    let Some(app) = own_app() else { return Place::None };
    if transient(&app) {
        return Place::ByHand(Why::Transient);
    }
    let Some(team) = team_of(&app) else { return Place::ByHand(Why::Unsigned) };
    if !app.parent().is_some_and(writable) {
        return Place::ByHand(Why::NotWritable);
    }
    Place::Here { app, team }
}

/// The app's own folder for a download on its way in.
fn work_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Caches").join(BUNDLE_ID).join("update")
}

fn http() -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder();
    // The feed is on the web, which some networks let out only through the proxy set for the computer.
    for (name, at) in client::local::system_proxy::variables() {
        if name == "HTTPS_PROXY" {
            builder = builder.proxy(reqwest::Proxy::https(at).map_err(|e| e.to_string())?);
        }
    }
    builder
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .user_agent(concat!("OpenRustBot-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

/// The latest release's description, when it is newer than this app.
async fn look(feed: &str) -> Result<Option<Manifest>, String> {
    let url = format!("{feed}/latest/download/{}", manifest_name(std::env::consts::OS, std::env::consts::ARCH));
    let response = http()?.get(&url).timeout(Duration::from_secs(30)).send().await.map_err(|e| t!("updates_unreachable", why = e).to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(t!("updates_no_description", status = status.as_u16()).into());
    }
    let m = parse_manifest(&response.bytes().await.map_err(|e| e.to_string())?)?;
    Ok(newer(&m.version, env!("CARGO_PKG_VERSION")).then_some(m))
}

/// Downloads the release's app from `feed` into the work folder `dir`, checks it and unpacks it; the path of the
/// checked `.app`.
async fn fetch(feed: &str, dir: &Path, m: Manifest, team: String) -> Result<PathBuf, String> {
    use sha2::Digest;
    use tokio::io::AsyncWriteExt;
    let _ = tokio::fs::remove_dir_all(dir).await;
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    let zip = dir.join(&m.name);
    let url = format!("{feed}/download/v{}/{}", m.version, m.name);
    let mut response = http()?.get(&url).send().await.map_err(|e| t!("updates_unreachable", why = e).to_string())?;
    if !response.status().is_success() {
        return Err(t!("updates_no_file", status = response.status().as_u16()).into());
    }
    let mut file = tokio::fs::File::create(&zip).await.map_err(|e| e.to_string())?;
    let mut hash = sha2::Sha256::new();
    let mut got = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        got += chunk.len() as u64;
        if got > m.size {
            return Err(t!("updates_bad_file").into());
        }
        hash.update(&chunk);
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != m.size || sum != m.sha256 {
        return Err(t!("updates_bad_file").into());
    }
    tokio::task::spawn_blocking(move || unpack_and_check(&zip, &m.version, &team)).await.map_err(|e| e.to_string())?
}

fn run(command: &mut Command) -> Result<(), String> {
    let out = command.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Unpacks the zip beside it and checks the app in it: the developer and bundle id of this app, and the version the
/// release names.
fn unpack_and_check(zip: &Path, version: &str, team: &str) -> Result<PathBuf, String> {
    let into = zip.with_extension("unpacked");
    run(Command::new("/usr/bin/ditto").arg("-x").arg("-k").arg(zip).arg(&into)).map_err(|e| t!("updates_bad_file_why", why = e).to_string())?;
    let _ = std::fs::remove_file(zip);
    let apps: Vec<PathBuf> = std::fs::read_dir(&into)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "app"))
        .collect();
    let [app] = apps.as_slice() else { return Err(t!("updates_bad_file").into()) };
    let requirement = format!("=anchor apple generic and identifier \"{BUNDLE_ID}\" and certificate leaf[subject.OU] = \"{team}\"");
    run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict", "-R"]).arg(&requirement).arg(app)).map_err(|_| t!("updates_bad_signature").to_string())?;
    let out = Command::new("/usr/bin/plutil").args(["-extract", "CFBundleShortVersionString", "raw"]).arg(app.join("Contents/Info.plist")).output().map_err(|e| e.to_string())?;
    if String::from_utf8_lossy(&out.stdout).trim() != version {
        return Err(t!("updates_bad_signature").into());
    }
    Ok(app.clone())
}

/// Puts `new` where `app` is, keeping the old one at `aside` until the new one is in; on a failure the old one goes
/// back.
pub fn swap(app: &Path, new: &Path, aside: &Path) -> std::io::Result<()> {
    std::fs::rename(app, aside)?;
    if let Err(e) = std::fs::rename(new, app) {
        let _ = std::fs::rename(aside, app);
        return Err(e);
    }
    Ok(())
}

/// Replaces the app with the checked copy. A copy on another disk than the app is first copied beside it, so the
/// swap itself is two renames. The old app is set aside in the work folder `work` until the next download.
fn install(app: &Path, staged: &Path, work: &Path) -> Result<(), String> {
    let parent = app.parent().ok_or("the app has no folder")?;
    let near = parent.join(format!(".{}.update", app.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let _ = std::fs::remove_dir_all(&near);
    // Whether the checked copy was moved (and goes back on a failure, for another try) or copied.
    let moved = std::fs::rename(staged, &near).is_ok();
    if !moved {
        run(Command::new("/usr/bin/ditto").arg(staged).arg(&near))?;
    }
    let new = near;
    let _ = std::fs::create_dir_all(work);
    let aside = work.join(format!("replaced-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&aside);
    let result = match swap(app, &new, &aside) {
        Ok(()) => Ok(()),
        // The old app may be on another disk than the work folder; it then waits beside itself.
        Err(_) => {
            let aside = parent.join(format!(".{}.replaced", app.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
            let _ = std::fs::remove_dir_all(&aside);
            let done = swap(app, &new, &aside).map_err(|e| e.to_string());
            // Only once the new app is in: after a failed swap whose way back failed too, this is the only copy.
            if done.is_ok() {
                let _ = std::fs::remove_dir_all(&aside);
            }
            done
        }
    };
    if result.is_err() {
        if moved {
            let _ = std::fs::rename(&new, staged);
        } else {
            let _ = std::fs::remove_dir_all(&new);
        }
    }
    result
}

/// Takes away the apps an update replaced, which wait in the work folder until the app has quit.
fn clear_replaced(work: &Path) {
    let Ok(entries) = std::fs::read_dir(work) else { return };
    for e in entries.flatten() {
        if e.file_name().to_string_lossy().starts_with("replaced-") && e.file_name() != format!("replaced-{}", std::process::id()).as_str() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Starts the app at `app` once this process has ended.
fn relaunch(app: &Path) {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open \"$2\"", "sh"])
        .arg(std::process::id().to_string())
        .arg(app)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Only a Mac installs updates (`place` says so elsewhere), but the app is built for Windows too, which has no
    // process groups.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let _ = command.spawn();
}

/// Called after the window has gone: a version that was ready replaces the app, which the next start opens.
pub fn install_on_quit() {
    let Some((app, staged)) = STAGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() else { return };
    if let Err(e) = install(&app, &staged, &work_dir()) {
        eprintln!("openrustbot-desktop: the update was not installed: {e}");
        // No window is left to say it in: the next start does.
        let _ = std::fs::write(failure_file(), e.to_string());
    }
}

/// Where an install tried as the app quit leaves why it failed.
fn failure_file() -> PathBuf {
    work_dir().with_file_name("last-install-failure")
}

/// Why the update tried as the app last quit was not installed, once.
pub fn failed_at_quit() -> Option<String> {
    let path = failure_file();
    let why = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    Some(why.trim().to_owned()).filter(|w| !w.is_empty())
}

/// Stops the server this app started and waits for it, so the new app starts the new server instead of joining the
/// old one.
async fn stop_local_server() {
    let Some(pid) = *crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) else { return };
    client::local::stop(pid);
    let until = std::time::Instant::now() + STOP_WITHIN;
    while client::local::alive(pid) && std::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut started = crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if *started == Some(pid) {
        *started = None;
    }
}

impl Host {
    /// The look at start, and every few hours after it. A headless check looks only at a test's own feed and never
    /// downloads.
    pub(crate) fn start_updates(&mut self) {
        if self.updates.started || (rune::is_headless() && std::env::var_os(FEED_ENV).is_none()) {
            return;
        }
        self.updates.started = true;
        self.check_updates(true);
    }

    fn check_updates(&mut self, timed: bool) {
        if matches!(self.updates.stage, Stage::Checking | Stage::Downloading(_) | Stage::Ready(_) | Stage::Installing(_)) {
            if timed {
                self.updates_due_later();
            }
            return;
        }
        self.updates.stage = Stage::Checking;
        self.spawn(async move {
            let place = tokio::task::spawn_blocking(place).await.unwrap_or(Place::None);
            clear_replaced(&work_dir());
            let found = if place == Place::None { Ok(None) } else { look(&feed()).await };
            Some(Incoming::Panel(Loaded::Updates(Event::Checked { place, found, timed })))
        });
    }

    /// Looks for an update from a menu, on the page that says what was found; Settings alone opens on the page left last.
    pub(crate) fn show_updates(&mut self) {
        self.open_settings();
        self.open_tab(crate::panels::Tab::About);
        self.check_updates_now();
    }

    pub(crate) fn check_updates_now(&mut self) {
        self.check_updates(false);
        self.rebuild();
    }

    fn updates_due_later(&mut self) {
        self.spawn(async {
            tokio::time::sleep(CHECK_EVERY).await;
            Some(Incoming::Panel(Loaded::Updates(Event::Due)))
        });
    }

    pub(crate) fn updates_event(&mut self, event: Event) {
        match event {
            Event::Due => self.check_updates(true),
            Event::Checked { place, found, timed } => {
                if timed {
                    self.updates_due_later();
                }
                self.updates.stage = match found {
                    Err(why) => Stage::Failed(why),
                    Ok(None) => Stage::Current,
                    Ok(Some(m)) => match &place {
                        Place::Here { team, .. } if !rune::is_headless() => {
                            let (version, shown, team) = (m.version.clone(), m.version.clone(), team.clone());
                            self.spawn(async move { Some(Incoming::Panel(Loaded::Updates(Event::Downloaded(fetch(&feed(), &work_dir(), m, team).await.map(|app| (version, app)))))) });
                            Stage::Downloading(shown)
                        }
                        _ => Stage::ByHand(m.version),
                    },
                };
                self.updates.place = Some(place);
            }
            Event::Downloaded(Err(why)) => self.updates.stage = not_taken(&self.updates.stage, why),
            Event::Downloaded(Ok((version, staged))) => {
                if let Some(Place::Here { app, .. }) = &self.updates.place {
                    *STAGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((app.clone(), staged));
                    self.updates.stage = Stage::Ready(version.clone());
                    self.ask_restart(&version);
                } else {
                    self.updates.stage = Stage::Failed(t!("updates_bad_file").into());
                }
            }
            Event::Installed => {
                STAGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
                if let Some(quit) = QUIT.get() {
                    quit();
                }
            }
            Event::InstallFailed(why) => {
                if let Stage::Installing(version) = &self.updates.stage {
                    self.updates.stage = Stage::Ready(version.clone());
                }
                self.say(t!("updates_install_failed", why = why), None);
            }
        }
        self.refresh_tray();
        self.rebuild();
    }

    fn ask_restart(&mut self, version: &str) {
        if self.asking.is_some() {
            return;
        }
        let busy = self.store.working() > 0;
        self.asking = Some(Ask::Yes {
            title: t!("updates_ready_title", version = version).into(),
            words: if busy { t!("updates_working_detail") } else { t!("updates_ready_detail") }.into(),
            // While bots are at work, the restart waits for them to finish.
            yes: if busy { t!("updates_restart_when_idle") } else { t!("updates_restart") },
            then: if busy { YesFor::RestartWhenIdle } else { YesFor::RestartForUpdate },
        });
    }

    /// Restarts into the update once no bot is at work, when the person chose to wait for that: when they choose it,
    /// and as each turn ends (not on a reconnect, before the running turns are told again).
    pub(crate) fn restart_if_idle(&mut self) {
        if self.updates.when_idle && self.connected && matches!(self.updates.stage, Stage::Ready(_)) && self.store.working() == 0 {
            self.updates.when_idle = false;
            self.restart_for_update();
        }
    }

    /// From the card's button: asks first when bots are at work, as the restart cuts them off; once the person chose
    /// to wait for them, the button restarts at once.
    pub(crate) fn restart_for_update_asked(&mut self) {
        if self.updates.when_idle {
            self.restart_for_update();
            return;
        }
        if let Stage::Ready(version) = self.updates.stage.clone() {
            self.ask_restart(&version);
            self.rebuild();
        }
    }

    pub(crate) fn restart_for_update(&mut self) {
        let Stage::Ready(version) = self.updates.stage.clone() else { return };
        let Some((app, staged)) = STAGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() else { return };
        self.updates.stage = Stage::Installing(version);
        self.spawn(async move {
            // Held until the app has quit: the feed must not start the server again from the new bundle meanwhile.
            let hold = crate::RESTARTING.lock().await;
            let had_server = crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some();
            stop_local_server().await;
            let installed = {
                let (app, staged) = (app.clone(), staged.clone());
                tokio::task::spawn_blocking(move || install(&app, &staged, &work_dir())).await.unwrap_or_else(|e| Err(e.to_string()))
            };
            match installed {
                Ok(()) => {
                    relaunch(&app);
                    std::mem::forget(hold);
                    Some(Incoming::Panel(Loaded::Updates(Event::Installed)))
                }
                Err(why) => {
                    if had_server {
                        let data = crate::local_data_dir();
                        if let Ok(local) = client::local::join_or_start(&data, &client::local::server_bin(), &[]).await {
                            *crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
                        }
                    }
                    drop(hold);
                    Some(Incoming::Panel(Loaded::Updates(Event::InstallFailed(why))))
                }
            }
        });
        self.rebuild();
    }

    pub(crate) fn open_update_page(&mut self) {
        let version = match &self.updates.stage {
            Stage::ByHand(v) | Stage::Downloading(v) | Stage::Ready(v) | Stage::NotTaken(v, _) => v.clone(),
            _ => return,
        };
        if let Err(e) = crate::system_open::open(&release_page(&version)) {
            self.say(format!("{e:#}"), None);
        }
    }
}

/// Where a download that was not taken leaves the updates that stood at `stage`.
fn not_taken(stage: &Stage, why: String) -> Stage {
    match stage {
        Stage::Downloading(version) => Stage::NotTaken(version.clone(), why),
        _ => Stage::Failed(why),
    }
}

/// Settings › About: what the updates are doing, under the version shown above it.
/// Over the composer while the server needs a newer app than this one: what the server asks for, and a press that
/// looks for the update. Without it the app talks on to a server that no longer understands it.
pub(crate) fn too_old_bar(s: &Host, p: &Pal) -> Option<El> {
    let wanted = s.store.needs_newer_app(env!("CARGO_PKG_VERSION"))?;
    Some(
        rune::row()
            .key("too-old-bar")
            .mx(16.0)
            .mb(8.0)
            .px(12.0)
            .py(8.0)
            .gap(10.0)
            .radius(12.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(rune::icon(&crate::shell::ARROW_UP, 16.0).color(p.muted))
            .child(
                rune::text(t!("updates_server_needs_newer", version = wanted))
                    .font(rune::TextStyle::new(13.0, 400.0))
                    .color(p.muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(button(p, "too-old-check", t!("updates_check"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.check_updates_now())),
    )
}

pub(crate) fn view(s: &Host, p: &Pal) -> El {
    let u = &s.updates;
    let why = |w: Why| match w {
        Why::Unsigned => t!("updates_why_unsigned"),
        Why::Transient => t!("updates_why_transient"),
        Why::NotWritable => t!("updates_why_not_writable"),
    };
    let check = || button(p, "updates-check", t!("updates_check"), Variant::Neutral, None, true).on_press(Host::check_updates_now);
    let page = || button(p, "updates-page", t!("updates_page"), Variant::Neutral, None, true).on_press(Host::open_update_page);
    let (said, hint, controls): (String, Option<String>, Vec<El>) = match (&u.place, &u.stage) {
        (Some(Place::None), _) => (t!("updates_not_bundle").into(), None, vec![]),
        (_, Stage::Idle) => (t!("updates_not_checked").into(), None, vec![check()]),
        (_, Stage::Checking) => (t!("updates_checking").into(), None, vec![]),
        (_, Stage::Current) => (t!("updates_current").into(), None, vec![check()]),
        (place, Stage::ByHand(v)) => (
            t!("updates_by_hand", version = v).into(),
            match place {
                Some(Place::ByHand(w)) => Some(why(*w).into()),
                _ => None,
            },
            vec![page()],
        ),
        (_, Stage::Downloading(v)) => (t!("updates_downloading", version = v).into(), None, vec![]),
        (_, Stage::Ready(v)) => (
            t!("updates_ready_title", version = v).into(),
            Some(if s.updates.when_idle { t!("updates_waiting_idle") } else { t!("updates_ready") }.into()),
            vec![button(p, "updates-restart", t!("updates_restart"), Variant::Submit, None, true).on_press(Host::restart_for_update_asked)],
        ),
        (_, Stage::Installing(v)) => (t!("updates_installing", version = v).into(), None, vec![]),
        (_, Stage::Failed(why)) => (t!("updates_failed_title").into(), Some(why.clone()), vec![check()]),
        (_, Stage::NotTaken(_, why)) => (t!("updates_failed_title").into(), Some(why.clone()), vec![check(), page()]),
    };
    card(p, "updates", Some(t!("updates_title")), None, vec![item(p, "updates-state", None, said, hint, controls)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_not_taken_keeps_the_version_so_its_page_can_be_opened() {
        assert_eq!(not_taken(&Stage::Downloading("9.9.9".into()), "bad".into()), Stage::NotTaken("9.9.9".into(), "bad".into()));
        assert_eq!(not_taken(&Stage::Checking, "bad".into()), Stage::Failed("bad".into()));
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.18.10", "0.18.9"));
        assert!(newer("v1.0.0", "0.99.99"));
        assert!(!newer("0.18.0", "0.18.0"));
        assert!(!newer("0.17.9", "0.18.0"));
        assert!(!newer("0.19.0-beta.1", "0.18.0"), "a pre-release is not offered");
        assert!(!newer("0.19", "0.18.0"));
        assert_eq!(version("1.2.3.4"), None);
    }

    #[test]
    fn a_description_is_read_and_held_to_its_shape() {
        let sum = "a".repeat(64);
        let name = format!("OpenRustBot-0.18.1-aarch64-mac{ARCHIVE}");
        let good = format!(r#"{{"version":"0.18.1","name":"{name}","sha256":"{}","size":12}}"#, sum.to_uppercase());
        let m = parse_manifest(good.as_bytes()).unwrap();
        assert_eq!(m, Manifest { version: "0.18.1".into(), name, sha256: sum.clone(), size: 12 });
        let other = if ARCHIVE == ".zip" { "x.tar.gz" } else { "x.zip" };
        for name in [format!("../x{ARCHIVE}"), format!("a/b{ARCHIVE}"), format!(".x{ARCHIVE}"), "x.dmg".into(), other.into(), String::new()] {
            let bad = format!(r#"{{"version":"0.18.1","name":"{name}","sha256":"{sum}","size":12}}"#);
            assert!(parse_manifest(bad.as_bytes()).is_err(), "{name}");
        }
        assert!(parse_manifest(format!(r#"{{"version":"0.18.1","name":"a{ARCHIVE}","sha256":"{}","size":12}}"#, "z".repeat(64)).as_bytes()).is_err());
        assert!(parse_manifest(format!(r#"{{"version":"0.18.1","name":"a{ARCHIVE}","sha256":"ab","size":12}}"#).as_bytes()).is_err());
        assert!(parse_manifest(b"not json").is_err());
    }

    #[test]
    fn each_system_has_its_own_description_and_a_mac_keeps_its_name() {
        assert_eq!(manifest_name("macos", "aarch64"), "openrustbot-desktop-mac-aarch64.json");
        assert_eq!(manifest_name("windows", "x86_64"), "openrustbot-desktop-windows-x86_64.json");
        assert_eq!(manifest_name("linux", "x86_64"), "openrustbot-desktop-linux-x86_64.json");
    }

    #[test]
    fn disk_images_and_read_only_copies_are_updated_by_hand() {
        assert!(transient(Path::new("/Volumes/OpenRustBot/OpenRustBot.app")));
        assert!(transient(Path::new("/private/var/folders/x/AppTranslocation/ABC/d/OpenRustBot.app")));
        assert!(!transient(Path::new("/Applications/OpenRustBot.app")));
        assert!(!transient(Path::new("/Users/someone/Downloads/OpenRustBot.app")));
    }

    #[test]
    fn a_swap_puts_the_new_app_in_and_a_failed_one_leaves_the_old() {
        let dir = std::env::temp_dir().join(format!("openrustbot-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (app, new, aside) = (dir.join("OpenRustBot.app"), dir.join("new.app"), dir.join("old.app"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("v"), "old").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("v"), "new").unwrap();
        swap(&app, &new, &aside).unwrap();
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(aside.join("v")).unwrap(), "old");

        // The new copy is gone: the old app comes back to its place.
        std::fs::remove_dir_all(&aside).unwrap();
        assert!(swap(&app, &dir.join("missing.app"), &aside).is_err());
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "new");
        assert!(!aside.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A zipped app with this app's bundle id and version 9.9.9, signed ad hoc, under `dir`.
    #[cfg(target_os = "macos")]
    fn adhoc_zip(dir: &Path) -> PathBuf {
        let app = dir.join("build/OpenRustBot.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/openrustbot-desktop")).unwrap();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string><key>CFBundleExecutable</key><string>openrustbot-desktop</string><key>CFBundleShortVersionString</key><string>9.9.9</string></dict></plist>"#
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        run(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&app)).unwrap();
        assert_eq!(team_of(&app), None, "an ad hoc signature names no team");
        let zip = dir.join("OpenRustBot-9.9.9-aarch64-mac.zip");
        run(Command::new("/usr/bin/ditto").args(["-c", "-k", "--keepParent"]).arg(&app).arg(&zip)).unwrap();
        zip
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openrustbot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Answers one request with `body`, as a release's file; the feed's address.
    fn serve(body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut asked = Vec::new();
            let mut buf = [0u8; 1024];
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = conn.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                asked.extend_from_slice(&buf[..n]);
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = conn.write_all(head.as_bytes());
            let _ = conn.write_all(&body);
        });
        format!("http://{at}")
    }

    fn sha256(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The download is held to the release's size and checksum before the app in it is looked at; one that passes
    /// them is still refused when its signature is not the running app's.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_download_is_checked_before_it_is_taken() {
        relay::install_default_crypto();
        let dir = scratch("fetch");
        let body = std::fs::read(adhoc_zip(&dir)).unwrap();
        let manifest = |sha256: String, size: u64| Manifest { version: "9.9.9".into(), name: "OpenRustBot-9.9.9-aarch64-mac.zip".into(), sha256, size };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let get = |m: Manifest| {
            let feed = serve(body.clone());
            rt.block_on(fetch(&feed, &dir.join("work"), m, "ABCDE12345".into()))
        };

        let signed_by_another = get(manifest(sha256(&body), body.len() as u64)).unwrap_err();
        assert_eq!(signed_by_another, t!("updates_bad_signature"), "size and checksum passed; the signature did not");
        assert_eq!(get(manifest("0".repeat(64), body.len() as u64)).unwrap_err(), t!("updates_bad_file"), "a wrong checksum");
        assert_eq!(get(manifest(sha256(&body), body.len() as u64 - 1)).unwrap_err(), t!("updates_bad_file"), "longer than the release says");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_install_replaces_the_app_and_a_failed_one_keeps_the_copy_for_another_try() {
        let dir = scratch("install");
        let (app, staged, work) = (dir.join("apps/OpenRustBot.app"), dir.join("work/x.unpacked/OpenRustBot.app"), dir.join("work"));
        for (at, v) in [(&app, "old"), (&staged, "new")] {
            std::fs::create_dir_all(at).unwrap();
            std::fs::write(at.join("v"), v).unwrap();
        }
        install(&app, &staged, &work).unwrap();
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "new");
        assert!(!staged.exists());
        assert_eq!(std::fs::read_to_string(work.join(format!("replaced-{}/v", std::process::id()))).unwrap(), "old");
        assert!(!dir.join("apps/.OpenRustBot.app.update").exists());

        // No app where it was: nothing is put there, and the checked copy waits at its place again.
        let gone = dir.join("elsewhere/OpenRustBot.app");
        std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("v"), "newer").unwrap();
        assert!(install(&gone, &staged, &work).is_err());
        assert!(!gone.exists());
        assert_eq!(std::fs::read_to_string(staged.join("v")).unwrap(), "newer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_app_not_signed_by_the_team_is_refused() {
        let dir = scratch("check");
        let zip = adhoc_zip(&dir);
        let refused = unpack_and_check(&zip, "9.9.9", "ABCDE12345").unwrap_err();
        assert_eq!(refused, t!("updates_bad_signature"));
        assert!(dir.join("OpenRustBot-9.9.9-aarch64-mac.unpacked/OpenRustBot.app/Contents/Info.plist").exists(), "it was unpacked first");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
