//! A computer of a bot's own: a Docker container the server keeps for it, or a kulube virtual machine, which takes the
//! same commands. Made from the server's desktop image it is a Linux desktop (screen, browser, terminal) the owner
//! watches and takes over from the app, and the bot uses through the `computer_*` tools: commands, files, and the
//! screen with its mouse and keyboard. Docker is driven through its command line, so a remote Docker context works as
//! well as a local daemon. The container is made when the bot first needs it or the owner wakes it, keeps the bot's files in a named volume, is put to sleep when nobody
//! used it for a while and when the server stops, and is removed when the owner takes the computer away. Nothing of the
//! server's disk and not the Docker socket is ever given to it.

pub mod browser_link;
pub mod desk;
pub mod image;
pub mod keys;
pub mod pipe;
pub mod pool;
pub mod rfb_filter;
pub mod screen;
pub mod screen_tools;
pub mod sleep;
pub(crate) mod step_command;
pub mod tools;

use crate::App;
use anyhow::{Context, bail};
use i18n::{Key, Locale, Text};
use protocol::ComputerPhase;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::Mutex;

pub use tools::{call, enabled, is_tool, offered};

/// The environment variable naming the docker program to run.
pub const ENV: &str = "OPENRUSTBOT_DOCKER";
/// A computer nobody used for this long is stopped, on a server elsewhere than the desktop app's (see `sleep`).
pub const IDLE: Duration = Duration::from_secs(30 * 60);
/// What a command is given by default, and the most it may ask for.
pub(crate) const RUN_DEFAULT: u64 = 120;
pub(crate) const RUN_MAX: u64 = 900;
/// Docker's own housekeeping calls, and making a computer (which may pull an image).
pub(crate) const QUICK: Duration = Duration::from_secs(60);
pub(crate) const CREATE: Duration = Duration::from_secs(600);
/// How much of a command's output, a file read or a file written is kept or taken.
pub(crate) const OUT_MAX: usize = 12_000;
pub(crate) const READ_MAX: usize = 200_000;
pub(crate) const WRITE_MAX: usize = 2 << 20;

// ---- Finding docker -------------------------------------------------------------------------------------------

/// Why docker cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    NotFound,
    /// `OPENRUSTBOT_DOCKER` names a path that is not a file.
    Missing(PathBuf),
    /// Docker is there, but its daemon does not answer.
    Down(String),
}

impl Unavailable {
    pub fn text(&self) -> Text {
        match self {
            Unavailable::NotFound => Key::ComputerNotFound.into(),
            Unavailable::Missing(p) => {
                Text::with(Key::ComputerMissing, [("path", p.display().to_string())])
            }
            Unavailable::Down(why) => Text::with(Key::ComputerDown, [("why", why.clone())]),
        }
    }
}

/// The program to run: the one `OPENRUSTBOT_DOCKER` names, else `kulube` on `PATH` or where kulube installs itself
/// (`installed`), else `docker` on `PATH`. kulube runs each computer in a virtual machine of its own and takes docker's
/// commands; someone who installed it means it to be used. An app opened from the Finder gets a short `PATH`, so the
/// place kulube installs to is looked at too.
fn find_docker(
    given: Option<std::ffi::OsString>,
    path: Option<std::ffi::OsString>,
    installed: Option<PathBuf>,
) -> Result<PathBuf, Unavailable> {
    if let Some(given) = given.filter(|g| !g.is_empty()) {
        let p = PathBuf::from(given);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(Unavailable::Missing(p))
        };
    }
    let dirs: Vec<PathBuf> = path
        .as_deref()
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    let on_path = |program: &str| dirs.iter().map(|d| d.join(engine::platform::program_name(program))).find(|c| runs(c));
    on_path("kulube")
        .or_else(|| installed.filter(|p| runs(p)))
        .or_else(|| on_path("docker"))
        .ok_or(Unavailable::NotFound)
}

/// Where kulube's release archive is unpacked: `bin` in kulube's data folder, the program with its agent and kernel
/// beside it.
fn kulube_installed() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let data = kulube_data(var("KULUBE_HOME"), engine::platform::home(), var("XDG_DATA_HOME"), var("LOCALAPPDATA"))?;
    Some(data.join("bin").join(engine::platform::program_name("kulube")))
}

/// kulube's data folder: `KULUBE_HOME`, else the place the system keeps an application's data in.
fn kulube_data(own: Option<PathBuf>, home: Option<PathBuf>, xdg_data: Option<PathBuf>, local_app_data: Option<PathBuf>) -> Option<PathBuf> {
    if own.is_some() {
        return own;
    }
    let folder = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support")
    } else if cfg!(windows) {
        local_app_data?
    } else {
        xdg_data.or_else(|| home.map(|h| h.join(".local/share")))?
    };
    Some(folder.join("kulube"))
}

fn is_kulube(bin: &Path) -> bool {
    bin.file_stem().is_some_and(|name| name == "kulube")
}

/// The memory of a desktop. Docker's `--memory` is a ceiling the container grows into; a virtual machine's memory
/// fills with the guest's page cache and stays taken from the host, so kulube gets what a desktop needs and no more.
fn desktop_memory(bin: &Path) -> &'static str {
    if is_kulube(bin) { "2g" } else { "4g" }
}

fn runs(p: &Path) -> bool {
    engine::platform::runs(p)
}

/// An image name docker takes as a name and not as one of its own options.
pub fn valid_image(image: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | ':' | '@' | '-');
    (1..=200).contains(&image.len()) && image.chars().all(ok) && !image.starts_with(['-', '/'])
}

fn valid_bot_id(bot: &str) -> bool {
    !bot.is_empty()
        && bot
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn container_name(bot: &str) -> anyhow::Result<String> {
    if !valid_bot_id(bot) {
        bail!("This bot has no usable id.");
    }
    Ok(format!("openrustbot-{bot}"))
}

fn volume_name(bot: &str) -> String {
    format!("openrustbot-{bot}-home")
}

// ---- Running docker ----------------------------------------------------------------------------------------------

/// How much of a stream to keep: its end, or its beginning.
#[derive(Clone, Copy)]
enum Keep {
    Tail(usize),
    Head(usize),
}

#[derive(Default)]
struct Collected {
    bytes: Vec<u8>,
    /// How many bytes were read and not kept.
    dropped: usize,
}

impl Collected {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// Reads to the end into `into`, keeping only what `keep` says, so a command that prints for ever costs no memory and
/// what was read is there even when the reading is given up.
async fn collect_into(
    mut from: impl AsyncRead + Unpin,
    keep: Keep,
    into: Arc<StdMutex<Collected>>,
) {
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let Some(read) = buf.get(..n) else { break };
        let mut got = into.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match keep {
            Keep::Head(max) => {
                let room = max.saturating_sub(got.bytes.len()).min(n);
                got.bytes.extend_from_slice(read.get(..room).unwrap_or(read));
                got.dropped += n - room;
            }
            Keep::Tail(max) => {
                got.bytes.extend_from_slice(read);
                if got.bytes.len() > max * 2 {
                    let cut = got.bytes.len() - max;
                    got.bytes.drain(..cut);
                    got.dropped += cut;
                }
            }
        }
    }
    if let Keep::Tail(max) = keep {
        let mut got = into.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if got.bytes.len() > max {
            let cut = got.bytes.len() - max;
            got.bytes.drain(..cut);
            got.dropped += cut;
        }
    }
}

fn taken(from: &Arc<StdMutex<Collected>>) -> Collected {
    std::mem::take(&mut *from.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

struct Out {
    /// None when the program was killed.
    code: Option<i32>,
    stdout: Collected,
    stderr: Collected,
    timed_out: bool,
}

impl Out {
    fn ok(&self) -> bool {
        self.code == Some(0) && !self.timed_out
    }
}

struct Run {
    bin: PathBuf,
    args: Vec<String>,
    stdin: Option<Vec<u8>>,
    limit: Duration,
    out: Keep,
    err: Keep,
    /// Set on docker's own client, never written on its command line, where any process on the host can read it.
    env: Vec<(String, String)>,
}

impl Run {
    fn new(bin: &Path, args: &[&str], limit: Duration) -> Self {
        Run {
            bin: bin.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            stdin: None,
            limit,
            out: Keep::Tail(OUT_MAX),
            err: Keep::Tail(OUT_MAX),
            env: vec![],
        }
    }

    async fn go(self) -> anyhow::Result<Out> {
        let mut command = Command::new(&self.bin);
        command.envs(self.env.iter().map(|(k, v)| (k, v)));
        command
            .args(&self.args)
            .kill_on_drop(true)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        command.stdin(if self.stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        });
        let mut child = command
            .spawn()
            .with_context(|| format!("Cannot start {}", self.bin.display()))?;
        if let (Some(data), Some(mut stdin)) = (self.stdin, child.stdin.take()) {
            // A command that ends before it reads everything closes the pipe; that is its answer, not an error.
            tokio::spawn(async move {
                let _ = stdin.write_all(&data).await;
                let _ = stdin.shutdown().await;
            });
        }
        let (stdout, stderr) = (
            Arc::new(StdMutex::new(Collected::default())),
            Arc::new(StdMutex::new(Collected::default())),
        );
        let out = tokio::spawn(collect_into(
            child.stdout.take().context("no output")?,
            self.out,
            stdout.clone(),
        ));
        let err = tokio::spawn(collect_into(
            child.stderr.take().context("no output")?,
            self.err,
            stderr.clone(),
        ));
        let waited = tokio::time::timeout(self.limit, child.wait()).await;
        let timed_out = waited.is_err();
        let code = match waited {
            Ok(status) => status?.code(),
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                None
            }
        };
        // What was read before the end is kept; a stream something else still holds open is not waited for.
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        let _ = tokio::time::timeout_at(end, async {
            let _ = tokio::join!(out, err);
        })
        .await;
        Ok(Out {
            code,
            stdout: taken(&stdout),
            stderr: taken(&stderr),
            timed_out,
        })
    }
}

/// The last lines docker said, in a few words.
fn brief(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines.iter().skip(lines.len().saturating_sub(3)).copied().collect::<Vec<_>>().join(" | ");
    let cut: String = joined.chars().take(400).collect();
    if cut.is_empty() {
        "no message".into()
    } else {
        cut
    }
}

// ---- Computers of the bots ----------------------------------------------------------------------------------------

/// How long a bot's step waits for the computer's image to be built before it is told to come back: within the
/// engines' own limit on one tool call.
const BUILD_WAIT: Duration = Duration::from_secs(8 * 60);
/// How long a desktop's screen is given to come up after its container started.
const SCREEN_UP: Duration = Duration::from_secs(30);

/// The computers of the bots, as far as this server knows them.
pub struct Computers {
    docker: StdMutex<Option<PathBuf>>,
    /// One start at a time per bot.
    starts: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    desks: StdMutex<HashMap<String, desk::Desk>>,
    /// The viewers whose screen of each bot's computer is open now.
    screens: StdMutex<HashMap<String, Vec<String>>>,
    /// Goes up whenever a computer changes; steps waiting for control read it.
    changed: tokio::sync::watch::Sender<u64>,
    /// The screens each chat's bot looked at lately, to stop a bot going round in circles.
    watches: StdMutex<HashMap<String, screen_tools::ScreenWatch>>,
    /// The security-key link of each bot's computer that is the one asked; an older one ends.
    pub(super) key_links: keys::Links,
    pub image: image::Image,
    /// Whether docker answered, and when it was asked (see `usable`).
    usable: StdMutex<Option<(Instant, bool)>>,
    /// Each computer's way out through its owner's computer, open while the server runs (`browser_exit`).
    exit_doors: StdMutex<HashMap<String, egress::socks::Door>>,
    /// How many may be awake at once when it was set here (`pool`).
    most: StdMutex<Option<usize>>,
    /// One start at a time counts the computers awake and makes room (`pool`).
    room: Mutex<()>,
}

/// How long `usable` trusts docker's last answer.
const USABLE_FOR: Duration = Duration::from_secs(60);

impl Default for Computers {
    fn default() -> Self {
        Computers {
            docker: Default::default(),
            starts: Default::default(),
            desks: Default::default(),
            screens: Default::default(),
            changed: tokio::sync::watch::Sender::new(0),
            watches: Default::default(),
            key_links: Default::default(),
            image: Default::default(),
            usable: Default::default(),
            exit_doors: Default::default(),
            most: Default::default(),
            room: Default::default(),
        }
    }
}

/// How long a start may wait for the image to be built.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Patience {
    /// A bot's step: told to come back when the first build takes long.
    Step,
    /// The owner woke it: as long as the build takes.
    Wake,
}

impl Computers {
    /// Uses this docker program instead of looking one up (the setting that stands for `OPENRUSTBOT_DOCKER`).
    pub fn use_docker(&self, program: PathBuf) {
        *self.docker.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(program);
        *self.usable.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Looks the docker program up again, as when the server started.
    pub fn find_docker_again(&self) {
        *self.docker.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self.usable.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Whether computers can run on this server, asked of docker at most once a minute. Every bot has a computer
    /// wherever one can run; where none can, its bots are given no computer tools that would only fail, and browse
    /// with the server's own browser as before.
    pub async fn usable(&self) -> bool {
        if let Some((at, ok)) = *self.usable.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            && at.elapsed() < USABLE_FOR
        {
            return ok;
        }
        let ok = self.status(Locale::En).await.available;
        *self.usable.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), ok));
        ok
    }

    fn binary(&self) -> Result<PathBuf, Unavailable> {
        let given = self.docker.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().map(Into::into).or_else(|| std::env::var_os(ENV));
        find_docker(given, std::env::var_os("PATH"), kulube_installed())
    }

    pub(crate) fn bin(&self) -> anyhow::Result<PathBuf> {
        self.binary().map_err(|why| anyhow::anyhow!("{}", why.text().render(Locale::En)))
    }

    async fn start_lock(&self, bot: &str) -> Arc<Mutex<()>> {
        self.starts.lock().await.entry(bot.to_owned()).or_default().clone()
    }

    /// Whether docker is there and answers, for the bot page.
    pub async fn status(&self, locale: Locale) -> protocol::ComputerStatus {
        let default_image = image::TAG.clone();
        let bin = match self.binary() {
            Ok(b) => b,
            Err(why) => {
                return protocol::ComputerStatus { available: false, binary: None, reason: Some(why.text().render(locale)), default_image, sleep_minutes: None };
            }
        };
        let shown = Some(bin.display().to_string());
        let answered = Run::new(&bin, &["version", "--format", "{{.Server.Version}}"], Duration::from_secs(10)).go().await;
        let down = match answered {
            Ok(out) if out.ok() => {
                return protocol::ComputerStatus { available: true, binary: shown, reason: None, default_image, sleep_minutes: None };
            }
            Ok(out) if out.timed_out => "no answer in 10 seconds".to_owned(),
            Ok(out) => brief(&out.stderr.text()),
            Err(e) => e.to_string(),
        };
        protocol::ComputerStatus { available: false, binary: shown, reason: Some(Unavailable::Down(down).text().render(locale)), default_image, sleep_minutes: None }
    }

    /// Makes sure the bot's container exists and runs, and gives its name.
    pub(crate) async fn ensure(&self, app: &App, bot: &str, patience: Patience) -> anyhow::Result<String> {
        let name = container_name(bot)?;
        let lock = self.start_lock(bot).await;
        let _one = lock.lock().await;
        self.touch(bot);
        if self.is_running(bot) {
            return Ok(name);
        }
        {
            let _room = self.room.lock().await;
            if let Ok(bin) = self.bin()
                && let Some(most) = pool::most(app, self, &bin)
                && let Err(e) = self.make_room(app, bot, most).await
            {
                self.set_status(app, bot, ComputerPhase::Off, Some(format!("{e:#}")));
                return Err(e);
            }
            self.set_status(app, bot, ComputerPhase::Starting, None);
        }
        let mut up = self.bring_up(app, bot, &name, patience).await;
        if let Err(e) = &up
            && pool::service_full(e)
            && self.sleep_one(app, bot).await
        {
            up = self.bring_up(app, bot, &name, patience).await;
        }
        match up {
            Ok(desktop) => {
                self.with_desk(bot, |d| d.desktop = Some(desktop));
                self.set_status(app, bot, ComputerPhase::Running, None);
                Ok(name)
            }
            Err(e) => {
                self.set_status(app, bot, ComputerPhase::Off, Some(format!("{e:#}")));
                Err(e)
            }
        }
    }

    /// Starts the computer in the background, for the owner who woke it from the app.
    pub fn wake(app: &Arc<App>, bot: &str) {
        let (app, bot) = (app.clone(), bot.to_owned());
        tokio::spawn(async move {
            if let Err(e) = app.computers.ensure(&app, &bot, Patience::Wake).await {
                tracing::info!(bot, "the computer did not wake: {e:#}");
            }
        });
    }

    /// Makes or starts the container; says whether it has the desktop.
    async fn bring_up(&self, app: &App, bot: &str, name: &str, patience: Patience) -> anyhow::Result<bool> {
        let bin = self.bin()?;
        let (owner, image) = match app.hub.bot(bot).await? {
            Some((owner, b)) => (owner, b.computer_image.filter(|i| !i.trim().is_empty()).unwrap_or_else(|| image::TAG.clone())),
            None => bail!("This bot is gone."),
        };
        if !valid_image(&image) {
            bail!("{image:?} is not an image name.");
        }
        if image == *image::TAG && !self.image.begin(&bin).await {
            // The owner's app shows that the first build is under way.
            self.changed(app, bot);
            let wait = match patience {
                Patience::Step => Some(BUILD_WAIT),
                Patience::Wake => None,
            };
            self.image.ready(&bin, wait).await?;
        }
        let exit = self.exit_folder(app, &bin, bot, &owner);
        let exit = exit.as_deref();
        let seen = Run::new(&bin, &["inspect", "--type", "container", "--format", "{{.State.Running}} {{.Config.Image}}", name], QUICK).go().await?;
        let stderr = seen.stderr.text();
        if seen.ok() {
            let text = seen.stdout.text();
            let (running, current) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
            if current != image {
                // Another image (the owner chose one, or the server's desktop changed); the files are in the volume and stay.
                self.docker_ok(&bin, &["rm", "-f", name], QUICK, "The old computer could not be removed").await?;
                self.create(app, &bin, bot, &owner, name, &image, exit).await?;
            } else if running != "true" {
                self.docker_ok(&bin, &["start", name], QUICK, "The computer could not be started again").await?;
            }
        } else if !seen.timed_out && stderr.contains("No such") {
            self.create(app, &bin, bot, &owner, name, &image, exit).await?;
        } else if seen.timed_out {
            bail!("{}", Unavailable::Down("no answer in 60 seconds".into()).text().render(Locale::En));
        } else {
            bail!("{}", Unavailable::Down(brief(&stderr)).text().render(Locale::En));
        }
        let desktop = has_desktop(&bin, &image).await;
        if desktop {
            screen_up(&bin, name).await?;
        }
        Ok(desktop)
    }

    /// The folder of the bot's computer's way out through its owner's computer, its socket opened once a server run:
    /// on a server elsewhere that drives Docker itself. The desktop app's own server leaves from the person's computer
    /// already, the computer service gives its computers their own (`apps/computer`), and kulube's virtual machines
    /// cannot reach a socket of this machine's. None there, or when the socket could not be made.
    fn exit_folder(&self, app: &App, bin: &Path, bot: &str, owner: &str) -> Option<PathBuf> {
        let service = bin.file_stem().is_some_and(|n| n == "orb-docker") || std::env::var_os(crate::exit_link::COMPUTER_SOCKET_ENV).is_some();
        if app.config.local || is_kulube(bin) || service {
            return None;
        }
        let folder = app.config.data_dir.join("computer-exits").join(bot);
        let mut doors = self.exit_doors.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !doors.contains_key(bot) {
            let Some(door) = crate::browser_exit::computer_door(app.exits.clone(), owner.to_owned(), &folder) else {
                tracing::warn!(bot, path = %folder.display(), "the computer's browser cannot be offered the way out through its owner's computer");
                return None;
            };
            doors.insert(bot.to_owned(), door);
        }
        Some(folder)
    }

    async fn docker_ok(&self, bin: &Path, args: &[&str], limit: Duration, said: &str) -> anyhow::Result<Out> {
        let out = Run::new(bin, args, limit).go().await?;
        if out.timed_out {
            bail!("{said}: docker did not answer in {} seconds.", limit.as_secs());
        }
        if !out.ok() {
            bail!("{said}: {}", brief(&out.stderr.text()));
        }
        Ok(out)
    }

    /// A new container with the limits and nothing of the host in it: no mounts but the bot's own volume and, for a
    /// desktop, the read-only folder of its way out (`exit`), no privileges, and not the Docker socket. A desktop gets room for its browser (its shared memory, more processes)
    /// and the owner's language and the server's time zone for its menus and clock; another image only sleeps until a
    /// command comes.
    ///
    /// `exit` is the folder of the computer's way out through its owner's computer, given to a desktop alone.
    #[allow(clippy::too_many_arguments)]
    async fn create(&self, app: &App, bin: &Path, bot: &str, owner: &str, name: &str, image: &str, exit: Option<&Path>) -> anyhow::Result<()> {
        let desktop = has_desktop(bin, image).await;
        let label = format!("openrustbot.bot={bot}");
        let volume = format!("{}:/root", volume_name(bot));
        let lang = format!("LANG={}", match app.locale_of(owner) {
            Locale::Tr => "tr_TR.UTF-8",
            _ => "en_US.UTF-8",
        });
        let zone = format!("TZ={}", zone_for(app, owner).await);
        let mut args: Vec<&str> = vec!["run", "-d", "--name", name, "--label", &label, "--init", "--network", "bridge", "-v", &volume];
        let exit_args = exit.filter(|_| desktop).map(crate::browser_exit::computer_args);
        if let Some(exit_args) = &exit_args {
            args.extend(exit_args.iter().map(String::as_str));
        }
        if desktop {
            // A fixed host name: the browser's profile lock names the host, and a computer made again must still open it.
            args.extend(["--hostname", "computer", "--memory", desktop_memory(bin), "--cpus", "2", "--pids-limit", "4096", "--shm-size", "1g", "-e", &lang, "-e", &zone, image]);
        } else {
            args.extend(["--memory", "1g", "--cpus", "1", "--pids-limit", "256", image, "sleep", "infinity"]);
        }
        let out = Run::new(bin, &args, CREATE).go().await?;
        if out.timed_out {
            // A half-made container (or a pull still running) is no use to anybody.
            let _ = Run::new(bin, &["rm", "-f", name], QUICK).go().await;
            bail!("The computer was not ready in {} seconds; is {image} being downloaded very slowly?", CREATE.as_secs());
        }
        if !out.ok() {
            bail!("The computer could not be made from {image}: {}", brief(&out.stderr.text()));
        }
        Ok(())
    }

    /// Stops the bot's container, keeping it and its files.
    pub async fn stop(&self, app: &App, bot: &str) {
        let lock = self.start_lock(bot).await;
        let _one = lock.lock().await;
        self.stop_running(app, bot).await;
    }

    async fn stop_running(&self, app: &App, bot: &str) {
        if !self.is_running(bot) {
            return;
        }
        self.set_status(app, bot, ComputerPhase::Off, None);
        if let (Ok(bin), Ok(name)) = (self.bin(), container_name(bot)) {
            let _ = Run::new(&bin, &["stop", "--time", "3", &name], QUICK).go().await;
        }
    }

    /// Puts to sleep the computers nobody has used for `idle` (see `sleepy`).
    pub async fn stop_idle(&self, app: &App, idle: Duration) {
        let bots: Vec<String> = self.desks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect();
        for bot in bots {
            self.forget_ended_jobs(&bot, idle).await;
            if !self.sleepy(&bot, idle) {
                continue;
            }
            // One being started now is not idle.
            let lock = self.start_lock(&bot).await;
            let Ok(_one) = lock.try_lock() else { continue };
            if self.sleepy(&bot, idle) {
                tracing::info!(bot, "the computer was left alone for {} minutes and is put to sleep", idle.as_secs() / 60);
                self.stop_running(app, &bot).await;
            }
        }
    }

    /// A background command keeps the computer awake until the bot reads that it ended; one the bot never asks about
    /// again would hold an idle computer awake for hours after it ended. Asks the computer about those still holding it.
    async fn forget_ended_jobs(&self, bot: &str, idle: Duration) {
        let jobs = self.jobs_holding(bot, idle);
        if jobs.is_empty() {
            return;
        }
        let (Ok(bin), Ok(name)) = (self.bin(), container_name(bot)) else { return };
        for job in jobs {
            let Ok(out) = Run::new(&bin, &["exec", &name, "orb-job", "status", &job], QUICK).go().await else { continue };
            let gone = out.code == Some(3);
            if gone || (out.ok() && out.stdout.text().starts_with("exit")) {
                self.job_ended(bot, &job);
            }
        }
    }

    /// Takes on the computers of this server's bots that run though this server did not start them: a server that was
    /// killed or crashed left them on, and nothing else would ever put them to sleep. Another server's computers on
    /// the same Docker are not its bots' and are left alone.
    pub async fn take_on_leftovers(&self, app: &App) {
        let Ok(bin) = self.bin() else { return };
        let bots: Vec<String> = match sqlx::query_scalar("SELECT id FROM bots").fetch_all(&app.hub.read).await {
            Ok(bots) => bots,
            Err(e) => {
                tracing::warn!("the bots with a computer could not be listed: {e:#}");
                return;
            }
        };
        for bot in bots {
            let Ok(name) = container_name(&bot) else { continue };
            if !self.never_seen(&bot) {
                continue;
            }
            let lock = self.start_lock(&bot).await;
            let Ok(_one) = lock.try_lock() else { continue };
            let Ok(seen) = Run::new(&bin, &["inspect", "--type", "container", "--format", "{{.State.Running}} {{.Config.Image}}", &name], QUICK).go().await else {
                continue;
            };
            let text = seen.stdout.text();
            let Some(("true", image)) = text.trim().split_once(' ') else { continue };
            if !seen.ok() || !self.never_seen(&bot) {
                continue;
            }
            let desktop = has_desktop(&bin, image).await;
            tracing::info!(bot, "the computer was found running from before the server started");
            self.found_running(app, &bot, desktop);
        }
    }

    /// Stops every computer, when the server stops.
    pub async fn stop_all(&self, app: &App) {
        let bots: Vec<String> = self.desks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect();
        for bot in bots {
            self.stop(app, &bot).await;
        }
    }

    /// Removes the bot's container, and its files too when `files` is set. Nothing to remove is no failure.
    pub async fn remove(&self, app: &App, bot: &str, files: bool) -> anyhow::Result<()> {
        let name = container_name(bot)?;
        let lock = self.start_lock(bot).await;
        let _one = lock.lock().await;
        if self.is_running(bot) {
            self.set_status(app, bot, ComputerPhase::Off, None);
        }
        let bin = self.bin()?;
        let out = Run::new(&bin, &["rm", "--force", &name], QUICK).go().await?;
        if !out.ok() && !out.stderr.text().contains("No such") {
            bail!("The computer could not be removed: {}", brief(&out.stderr.text()));
        }
        if files {
            let volume = volume_name(bot);
            let out = Run::new(&bin, &["volume", "rm", "--force", &volume], QUICK).go().await?;
            if !out.ok() && !out.stderr.text().contains("No such") {
                bail!("The computer's files could not be removed: {}", brief(&out.stderr.text()));
            }
        }
        Ok(())
    }

    /// The container is gone or stopped behind our back: docker says so and the command never ran.
    fn forget_if_gone(&self, app: &App, bot: &str, out: &Out) -> bool {
        let said = out.stderr.text();
        let gone = !out.ok()
            && said.contains("Error response from daemon")
            && (said.contains("No such container") || said.contains("is not running") || said.contains("is paused"));
        if gone {
            self.set_status(app, bot, ComputerPhase::Off, None);
        }
        gone
    }

    /// Runs docker in the bot's container, making or restarting the container first and once more if it was gone. A
    /// step waits while a person has control, and counts as the bot at work while it runs.
    async fn in_container(&self, app: &App, bot: &str, build: impl FnMut(&Path, &str) -> Run) -> anyhow::Result<Out> {
        self.wait_hand_back(app, bot).await?;
        self.run_in(app, bot, build).await
    }

    /// As `in_container`, but not run at all (none) when a person had control and had to be waited for: a screen step
    /// was aimed at a screen they may have changed.
    async fn in_container_unless_taken(&self, app: &App, bot: &str, build: impl FnMut(&Path, &str) -> Run) -> anyhow::Result<Option<Out>> {
        if self.wait_hand_back(app, bot).await? {
            return Ok(None);
        }
        self.run_in(app, bot, build).await.map(Some)
    }

    async fn run_in(&self, app: &App, bot: &str, mut build: impl FnMut(&Path, &str) -> Run) -> anyhow::Result<Out> {
        let _busy = self.hold(app, bot);
        for attempt in 0..2 {
            let name = self.ensure(app, bot, Patience::Step).await?;
            let bin = self.bin()?;
            let out = build(&bin, &name).go().await?;
            if attempt == 0 && self.forget_if_gone(app, bot, &out) {
                continue;
            }
            self.touch(bot);
            return Ok(out);
        }
        unreachable!("the second attempt returns")
    }

    /// Kills what a command left running in the computer when docker's client was given up on: it is found by the
    /// mark it carries (`ORB_RUN=<id>`, passed as `marker`).
    async fn kill_marked(&self, bot: &str, marker: &str) {
        let Ok(name) = container_name(bot) else { return };
        let Ok(bin) = self.bin() else { return };
        let id = marker.trim_start_matches("ORB_RUN=");
        let script = r#"for p in /proc/[0-9]*; do if tr '\0' '\n' < "$p/environ" 2>/dev/null | grep -qx "ORB_RUN=$1"; then kill -KILL "${p#/proc/}" 2>/dev/null; fi; done"#;
        let _ = Run::new(&bin, &["exec", &name, "sh", "-c", script, "sh", id], QUICK).go().await;
    }

    async fn run_command(&self, app: &App, bot: &str, command: &str, seconds: u64) -> anyhow::Result<String> {
        let marker = format!("ORB_RUN={}", crate::new_id());
        let limit = Duration::from_secs(seconds);
        let out = self
            .in_container(app, bot, |bin, name| Run::new(bin, &["exec", "-w", "/root", "-e", &marker, name, "sh", "-lc", command], limit))
            .await?;
        if out.timed_out {
            self.kill_marked(bot, &marker).await;
        }
        Ok(describe(&out, seconds))
    }
}

/// Whether the image carries the desktop's label.
async fn has_desktop(bin: &Path, image: &str) -> bool {
    if image == *image::TAG {
        return true;
    }
    let format = format!("{{{{index .Config.Labels \"{}\"}}}}", image::DESKTOP_LABEL);
    Run::new(bin, &["image", "inspect", "--format", &format, image], QUICK).go().await.is_ok_and(|o| o.ok() && o.stdout.text().trim() == "1")
}

/// Waits for a desktop's screen to listen.
async fn screen_up(bin: &Path, name: &str) -> anyhow::Result<()> {
    let end = Instant::now() + SCREEN_UP;
    loop {
        let out = Run::new(bin, &["exec", name, "test", "-S", "/run/orb/vnc.sock"], QUICK).go().await?;
        if out.ok() {
            return Ok(());
        }
        if Instant::now() >= end {
            let log = Run::new(bin, &["exec", name, "tail", "-n", "5", "/run/orb/xvnc.log"], QUICK).go().await.map(|o| brief(&o.stdout.text())).unwrap_or_default();
            bail!("The computer's screen did not start in {} seconds: {log}", SCREEN_UP.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// What a command did, as the agent reads it.
fn describe(out: &Out, seconds: u64) -> String {
    let mut text = if out.timed_out {
        // Killed part way, it may have done some of its work: run again as it is, it could do that twice.
        format!(
            "The command did not finish in {seconds} seconds and was killed. Whether it did part of its work is unknown: \
             look at what it was to change (a file, a row, a message sent) before running it again."
        )
    } else {
        format!(
            "exit code: {}",
            out.code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "none (stopped by a signal)".into())
        )
    };
    for (label, stream) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
        let shown = stream.text();
        text.push_str(&format!(
            "\n{label}:\n{}",
            if shown.trim().is_empty() {
                "(empty)"
            } else {
                shown.trim_end()
            }
        ));
        if stream.dropped > 0 {
            text.push_str(&format!(
                "\n[{label}: the first {} bytes are not shown, only the last {}]",
                stream.dropped,
                stream.bytes.len()
            ));
        }
    }
    text
}

/// Closes computers that sat unused, once in a while, until the server stops. The first round also takes on those
/// left running by a server before this one.
pub fn spawn_reaper(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut first = true;
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => false,
                _ = stopping.wait_for(|s| *s) => true,
            };
            if stop {
                return;
            }
            if std::mem::take(&mut first) {
                app.computers.take_on_leftovers(&app).await;
            }
            app.computers.stop_idle(&app, sleep::after(&app).await).await;
        }
    })
}

/// The time zone a computer of `owner` keeps, so the clock its pages read goes with the address sites see: the zone of
/// the owner's own computer while its connection is the way out (see `exit_link`), else the server's chosen zone, else
/// Istanbul for a person who uses the app in Turkish (a server in a container has no zone of its own), else the
/// machine's. Read as the computer starts; its browser keeps it until it starts again.
pub(crate) async fn zone_for(app: &App, owner: &str) -> String {
    let chosen = match app.exits.zone(owner) {
        Some(zone) => Some(zone),
        None => crate::usage::setting(app, "timezone").await.ok().flatten(),
    };
    let zone = match chosen {
        Some(zone) => zone,
        None if app.locale_of(owner) == Locale::Tr => "Europe/Istanbul".to_owned(),
        None => crate::usage::settings(app).await.map(|s| s.timezone).unwrap_or_else(|_| "UTC".into()),
    };
    if !zone.is_empty() && zone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c)) { zone } else { "UTC".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_names_cannot_pass_for_docker_options() {
        for ok in [
            "debian:stable-slim",
            "ghcr.io/org/img:1.2",
            "python@sha256:abc",
            "ubuntu",
        ] {
            assert!(valid_image(ok), "{ok}");
        }
        for bad in [
            "",
            "--privileged",
            "-v",
            "a b",
            "x;y",
            "$(id)",
            "/abs",
            &"a".repeat(201),
        ] {
            assert!(!valid_image(bad), "{bad:?}");
        }
    }

    /// A program called `name` in `dir`, as the system names one (`name.exe` on Windows).
    fn program(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(engine::platform::program_name(name));
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        engine::platform::set_mode(&path, 0o755).unwrap();
        path
    }

    #[test]
    fn docker_is_the_named_program_or_the_one_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let docker = program(dir.path(), "docker");
        assert_eq!(
            find_docker(Some(docker.clone().into()), None, None),
            Ok(docker.clone())
        );
        assert_eq!(find_docker(None, Some(dir.path().into()), None), Ok(docker));
        assert!(matches!(
            find_docker(Some("/nonexistent/docker".into()), None, None),
            Err(Unavailable::Missing(_))
        ));
        assert_eq!(
            find_docker(None, Some("/nonexistent".into()), None),
            Err(Unavailable::NotFound)
        );
    }

    #[test]
    fn kulube_on_path_or_where_it_installs_comes_before_docker_and_gives_a_desktop_less_memory() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let docker = program(first.path(), "docker");
        let kulube = program(second.path(), "kulube");
        let path = std::env::join_paths([first.path(), second.path()]).unwrap();
        assert_eq!(find_docker(None, Some(path.clone()), None), Ok(kulube.clone()));
        let installed = tempfile::tempdir().unwrap();
        let unpacked = program(installed.path(), "kulube");
        let docker_only = first.path().as_os_str().to_owned();
        assert_eq!(find_docker(None, Some(docker_only.clone()), Some(unpacked.clone())), Ok(unpacked.clone()));
        assert_eq!(find_docker(None, Some(path), Some(unpacked.clone())), Ok(kulube.clone()));
        assert_eq!(find_docker(None, Some(docker_only), Some(installed.path().join("missing"))), Ok(docker.clone()));
        assert_eq!(find_docker(Some(docker.clone().into()), None, None), Ok(docker.clone()));
        assert_eq!((desktop_memory(&kulube), desktop_memory(&docker)), ("2g", "4g"));
    }

    #[test]
    fn kulube_is_looked_for_in_its_own_data_folder() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(kulube_data(p("/k"), p("/h"), p("/x"), p("/l")), p("/k"));
        let expected = if cfg!(target_os = "macos") {
            "/h/Library/Application Support/kulube"
        } else if cfg!(windows) {
            "/l/kulube"
        } else {
            "/x/kulube"
        };
        assert_eq!(kulube_data(None, p("/h"), p("/x"), p("/l")), p(expected));
        if !cfg!(target_os = "macos") && !cfg!(windows) {
            assert_eq!(kulube_data(None, p("/h"), None, None), p("/h/.local/share/kulube"));
        }
    }

    #[tokio::test]
    async fn only_the_end_of_long_output_is_kept() {
        let data: Vec<u8> = (0..100_000u32).map(|i| b'a' + (i % 26) as u8).collect();
        let into = Arc::new(StdMutex::new(Collected::default()));
        collect_into(&data[..], Keep::Tail(1000), into.clone()).await;
        let tail = taken(&into);
        assert_eq!(tail.bytes, data[data.len() - 1000..]);
        assert_eq!(tail.dropped, 99_000);
        let into = Arc::new(StdMutex::new(Collected::default()));
        collect_into(&data[..], Keep::Head(1000), into.clone()).await;
        let head = taken(&into);
        assert_eq!(head.bytes, data[..1000]);
        assert_eq!(head.dropped, 99_000);
    }
}
