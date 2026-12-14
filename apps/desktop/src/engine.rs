//! The Chromium engine this app runs and draws, lent to this computer's own server for its bots' browser
//! (`engine_link` on the server). The app starts the engine when a bot first needs a tab, with a DevTools port it picks
//! (Chromium counts itself as automated only when left to pick the port itself), opens each bot's tab in the bot's own
//! context, and tells the server the tab's DevTools target; the server drives the tab over the port. The engine quits
//! once it has no tab, so it holds memory only while a bot browses.

use std::io::BufRead;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use browser_pane::BrowserHost;
use browser_pane::protocol::ContextKind;
use protocol::computer::{EngineAsk, EngineTell};

use crate::{Host, Incoming};

const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(60);

/// What the link and the engine's start tell the window.
pub enum Event {
    Ask(EngineAsk),
    /// The engine listens on its socket, or failed to start.
    Started(Result<(), String>),
}

#[derive(Default)]
pub struct Engine {
    link: Option<Link>,
    run: Option<Run>,
    /// Asks that wait for the engine to start.
    queued: Vec<EngineAsk>,
    /// Tabs opened for the server, waiting to be in the engine and then for their DevTools target.
    opening: Vec<Opening>,
    /// The tabs open for the server.
    tabs: Vec<u64>,
    /// Each tab's context and DevTools target, to find the tab a bot's browser shows.
    named: Vec<(u64, String, Option<String>)>,
    /// Stands in for the pane while the engine does not run, so a drawn page always has one to talk to.
    idle: Option<BrowserHost>,
    /// The person's last input on a page that the server was told of.
    told_input: Option<std::time::Instant>,
    /// The bot whose browser was asked to open again, its tab being gone from the engine.
    reopened: Option<String>,
    /// The engine bundle the server installed in the data folder and told the app to run.
    installed: Option<PathBuf>,
}

struct Opening {
    id: i64,
    tab: u64,
    request: Option<u64>,
}

struct Link {
    base: String,
    tells: tokio::sync::mpsc::UnboundedSender<EngineTell>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The engine while it runs: the program, its DevTools port, and the pane that talks to it once it listens.
struct Run {
    child: Child,
    port: u16,
    socket: PathBuf,
    profile: PathBuf,
    host: Option<BrowserHost>,
}

impl Drop for Run {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            host.shutdown_sidecar();
        }
        let ended = (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            self.child.try_wait().ok().flatten().is_some()
        });
        if !ended {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The engine program in a bundle.
fn program_in(bundle: &std::path::Path) -> Option<PathBuf> {
    let bin = bundle.join("Contents").join("MacOS").join("openrustbot-browser-engine");
    bin.is_file().then_some(bin)
}

/// The engine a development build was given to run, which the server then need not install.
fn own_engine() -> Option<&'static PathBuf> {
    static OWN: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    OWN.get_or_init(|| std::env::var_os("OPENRUSTBOT_ENGINE_APP").map(PathBuf::from).as_deref().and_then(program_in)).as_ref()
}

/// The bundle the server says it installed, taken only from the app's own data folder, where that server keeps it.
fn installed_bundle(app: &str) -> Option<PathBuf> {
    let bundle = PathBuf::from(app);
    let data = std::path::absolute(crate::local_data_dir()).ok()?;
    (bundle.is_absolute() && bundle.starts_with(&data) && !bundle.components().any(|c| c == std::path::Component::ParentDir)).then_some(bundle)
}

fn free_port() -> Option<u16> {
    std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?.local_addr().ok().map(|a| a.port())
}

impl Host {
    /// Links the engine to this computer's own server while the window is on it, and no longer once it is not. The
    /// server installs the engine the first time a bot needs a browser, and tells the app where it is.
    pub(crate) fn engine_sync(&mut self) {
        let base = self.endpoint.base.clone();
        let lend = cfg!(target_os = "macos") && self.open == crate::servers::Open::Here && self.me.is_some();
        if !lend {
            if self.engine.link.take().is_some() {
                self.engine_stop();
            }
            return;
        }
        if self.engine.link.as_ref().is_some_and(|l| l.base == base) {
            return;
        }
        self.engine_stop();
        self.engine.link = self.engine_link(base);
    }

    fn engine_link(&self, base: String) -> Option<Link> {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return None };
        let (tells, mut told) = tokio::sync::mpsc::unbounded_channel();
        let (api, inbox) = (self.api.clone(), self.inbox.clone());
        let own = own_engine().is_some();
        let task = rt.spawn(async move {
            let mut pause = RETRY_FIRST;
            loop {
                let opened = std::time::Instant::now();
                let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel();
                let forward = {
                    let (inbox, waker) = (inbox.clone(), waker.clone());
                    tokio::spawn(async move {
                        while let Some(ask) = asked.recv().await {
                            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Engine(Event::Ask(ask)));
                            waker();
                        }
                    })
                };
                if let Err(e) = api.serve_engine(asks, &mut told, own).await {
                    eprintln!("the link that lends the browser engine closed: {e:#}");
                }
                forward.abort();
                pause = if opened.elapsed() > RETRY_MOST { RETRY_FIRST } else { (pause * 2).min(RETRY_MOST) };
                tokio::time::sleep(pause).await;
            }
        });
        Some(Link { base, tells, task })
    }

    fn engine_tell(&self, tell: EngineTell) {
        if let Some(link) = &self.engine.link {
            let _ = link.tells.send(tell);
        }
    }

    pub(crate) fn engine_event(&mut self, event: Event) {
        match event {
            Event::Ask(ask) => self.engine_ask(ask),
            Event::Started(Ok(())) => {
                if let Some(run) = self.engine.run.as_mut() {
                    let mut host = BrowserHost::with_socket(run.socket.clone());
                    host.set_profile_dir(run.profile.clone());
                    if let Some(waker) = self.waker.clone() {
                        host.set_waker(waker.clone());
                        host.set_message_waker(waker);
                    }
                    run.host = Some(host);
                }
                for ask in std::mem::take(&mut self.engine.queued) {
                    self.engine_ask(ask);
                }
            }
            Event::Started(Err(why)) => {
                self.engine.run = None;
                for ask in std::mem::take(&mut self.engine.queued) {
                    if let EngineAsk::Open { id, .. } = ask {
                        self.engine_tell(EngineTell::Failed { id, why: why.clone() });
                    }
                }
            }
        }
    }

    fn engine_ask(&mut self, ask: EngineAsk) {
        match ask {
            EngineAsk::Open { id, context, url } => {
                let Some(host) = self.engine.run.as_mut().and_then(|r| r.host.as_mut()) else {
                    self.engine.queued.push(EngineAsk::Open { id, context, url });
                    if self.engine.run.is_none()
                        && let Err(why) = self.engine_start()
                    {
                        self.engine_event(Event::Started(Err(why)));
                    }
                    return;
                };
                let tab = host.open_tab_with_context(&url, Vec::new(), ContextKind::RemoteServer { server_id: context.clone(), proxy: None }, false, true);
                self.engine.tabs.push(tab);
                self.engine.named.push((tab, context, None));
                host.set_visible_tabs(&self.engine.tabs);
                self.engine.opening.push(Opening { id, tab, request: None });
            }
            EngineAsk::Close { tab } => {
                self.engine.opening.retain(|o| o.tab != tab);
                self.engine.tabs.retain(|t| *t != tab);
                self.engine.named.retain(|(t, ..)| *t != tab);
                if let Some(host) = self.engine.run.as_mut().and_then(|r| r.host.as_mut()) {
                    host.close_tab(tab);
                    host.set_visible_tabs(&self.engine.tabs);
                }
                if self.engine.tabs.is_empty() && self.engine.opening.is_empty() {
                    self.engine.run = None;
                }
            }
            EngineAsk::Use { app } => match installed_bundle(&app) {
                Some(bundle) => self.engine.installed = Some(bundle),
                None => eprintln!("the server named a browser engine outside this app's data folder: {app}"),
            },
            EngineAsk::Unknown => {}
        }
    }

    /// Starts the engine with a port of its own, and tells the window once it listens.
    fn engine_start(&mut self) -> Result<(), String> {
        let bin = own_engine().cloned().or_else(|| self.engine.installed.as_deref().and_then(program_in)).ok_or("The browser engine is not on this computer.")?;
        let port = free_port().ok_or("No free port for the browser engine.")?;
        let root = crate::local_data_dir().join("engine");
        let (socket, profile) = (root.join("engine.sock"), root.join("profile"));
        std::fs::create_dir_all(&profile).map_err(|e| format!("The browser engine's folder: {e}"))?;
        let _ = std::fs::remove_file(&socket);
        let mut child = Command::new(&bin)
            .arg("--socket")
            .arg(&socket)
            .arg("--lang")
            .arg(crate::text::current().id())
            .env("OPENCODE_BROWSER_PROFILE", &profile)
            .env("OPENCODE_BROWSER_MOCK_KEYCHAIN", "1")
            .env("OPENRUSTBOT_ENGINE_DEVTOOLS", port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("The browser engine did not start: {e}"))?;
        let stdout = child.stdout.take();
        let (inbox, waker) = (self.inbox.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let listening = stdout.is_some_and(|out| std::io::BufReader::new(out).lines().map_while(Result::ok).any(|line| line.contains("listening")));
            let started = if listening { Ok(()) } else { Err("The browser engine ended before it was ready.".to_owned()) };
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Engine(Event::Started(started)));
            if let Some(waker) = waker {
                waker();
            }
        });
        self.engine.run = Some(Run { child, port, socket, profile, host: None });
        Ok(())
    }

    /// Quits the engine and tells the server its tabs are gone.
    fn engine_stop(&mut self) {
        for tab in std::mem::take(&mut self.engine.tabs) {
            self.engine_tell(EngineTell::Closed { tab });
        }
        for opening in std::mem::take(&mut self.engine.opening) {
            self.engine_tell(EngineTell::Failed { id: opening.id, why: "The browser engine closed.".into() });
        }
        self.engine.queued.clear();
        self.engine.named.clear();
        self.engine.run = None;
    }

    /// Moves the engine's pane on, and answers the server for each tab now in the engine with its DevTools target.
    /// Says whether anything changed.
    pub(crate) fn engine_poll(&mut self) -> bool {
        self.engine_reopen();
        let Some(run) = self.engine.run.as_mut() else { return false };
        if run.child.try_wait().ok().flatten().is_some() {
            self.engine_stop();
            return true;
        }
        let port = run.port;
        let Some(host) = run.host.as_mut() else { return false };
        let changed = host.poll();
        let input = host.last_input;
        if input.is_some_and(|at| self.engine.told_input.is_none_or(|told| at.duration_since(told) > Duration::from_millis(700))) {
            self.engine.told_input = input;
            self.browser_ask(protocol::computer::BrowserAsk::Touch);
        }
        let Some(host) = self.engine.run.as_mut().and_then(|r| r.host.as_mut()) else { return changed };
        let mut tells = Vec::new();
        let named = &mut self.engine.named;
        self.engine.opening.retain_mut(|o| {
            if o.request.is_none() {
                if host.tab_open_in_engine(o.tab) {
                    match host.send_typed_cdp(o.tab, "Page.getFrameTree", serde_json::json!({}), None) {
                        Ok(request) => o.request = Some(request),
                        Err(why) => {
                            tells.push((o.tab, EngineTell::Failed { id: o.id, why }));
                            return false;
                        }
                    }
                } else if let Some(why) = host.tab(o.tab).and_then(|t| t.refusal.clone()) {
                    tells.push((o.tab, EngineTell::Failed { id: o.id, why }));
                    return false;
                }
                return true;
            }
            let Some(answer) = o.request.and_then(|r| host.take_cdp_response(r)) else { return true };
            let target = answer.ok().and_then(|tree| tree.pointer("/frameTree/frame/id").and_then(|v| v.as_str()).map(str::to_owned));
            if let (Some(target), Some(named)) = (&target, named.iter_mut().find(|(t, ..)| *t == o.tab)) {
                named.2 = Some(target.clone());
            }
            tells.push((o.tab, match target {
                Some(target) => EngineTell::Opened { id: o.id, tab: o.tab, target, port },
                None => EngineTell::Failed { id: o.id, why: "The tab gave no DevTools target.".into() },
            }));
            false
        });
        for (tab, tell) in tells {
            if matches!(tell, EngineTell::Failed { .. }) {
                self.engine_ask(EngineAsk::Close { tab });
            }
            self.engine_tell(tell);
        }
        changed
    }
}

impl Host {
    /// Opens the watched bot's browser again in the engine when its tab is gone (the engine quit with the app, or when
    /// idle), at the address it showed, so the screen shows the page rather than waiting for the bot's next step.
    fn engine_reopen(&mut self) {
        let watched = self.desk.browser && self.desk.watched.watching && self.engine.lends();
        let Some(bot) = self.desk.full.clone().filter(|_| watched) else {
            self.engine.reopened = None;
            return;
        };
        let view = self.desk.watched.view.as_ref();
        if self.engine.tab_of(&bot, view.map(|v| v.shown.as_str())).is_some() {
            self.engine.reopened = None;
            return;
        }
        if self.engine.reopened.as_deref() == Some(bot.as_str()) {
            return;
        }
        let address = view.and_then(|v| v.tabs.iter().find(|t| t.id == v.shown)).map(|t| t.url.clone()).filter(|url| !url.is_empty() && url != "about:blank");
        self.engine.reopened = Some(bot);
        self.browser_ask(match address {
            Some(address) => protocol::computer::BrowserAsk::Open { address },
            None => protocol::computer::BrowserAsk::Reload,
        });
    }
}

impl Engine {
    /// Whether this app lends its engine to the server the window is on: the bots' browser there is drawn by it.
    pub(crate) fn lends(&self) -> bool {
        self.link.is_some() && (self.installed.is_some() || own_engine().is_some())
    }

    /// The engine's tab the bot's browser shows: the one whose DevTools target the server shows, else the bot's
    /// newest.
    pub(crate) fn tab_of(&self, bot: &str, shown: Option<&str>) -> Option<u64> {
        let host = self.run.as_ref()?.host.as_ref()?;
        let bots = self.named.iter().filter(|(_, context, _)| context == bot || context.strip_prefix(bot).is_some_and(|rest| rest.starts_with('-')));
        let mut newest = None;
        for (tab, _, target) in bots {
            if host.tab(*tab).is_none() {
                continue;
            }
            if shown.is_some() && target.as_deref() == shown {
                return Some(*tab);
            }
            newest = Some(*tab);
        }
        newest
    }

    /// The pane that talks to the engine, or a stand-in while it does not run.
    pub(crate) fn host_mut(&mut self) -> &mut BrowserHost {
        match self.run.as_mut().and_then(|r| r.host.as_mut()) {
            Some(host) => host,
            None => self.idle.get_or_insert_with(BrowserHost::new),
        }
    }

    pub(crate) fn host(&self) -> Option<&BrowserHost> {
        self.run.as_ref()?.host.as_ref()
    }
}
