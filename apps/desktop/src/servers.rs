//! The servers this app can open, one at a time.
//!
//! This computer's own server is always there and comes first: it needs no key and opens without a network. Other
//! servers are added by their address and access key, or by the pairing link another server's Bağlantı page shows.
//! A pairing link is traded for a device session of this app's own, so the server can sign this computer out from
//! its device list without its key being changed. The open one is remembered for the next start.
//!
//! The list lives in `desktop-servers` beside the app's other choices, readable by this user alone because it holds
//! keys. `--servers <file>` reads and writes another one; a headless check without it reads and writes none, so a
//! scripted run never opens or changes the person's servers.

pub(crate) mod bot_setup;
pub(crate) mod linked;
pub(crate) mod list;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use client::{Api, Endpoint};
use rune::TextEdit;
use serde_json::{Value, json};

use crate::panels::{Loaded, Screen};
use crate::text::{plural, t};
use crate::{Host, Incoming};

/// How long a server has to answer before it counts as not reached.
const ANSWER_WITHIN: Duration = Duration::from_secs(15);

impl Host {
    /// Moves the window to another server once that server answers; until then the opening screen covers the one it has,
    /// which is there again if the other does not answer.
    /// This computer's server is joined, or started when it is not running. A saved server is asked who its key
    /// belongs to first, so one that is down or no longer takes the key is said, not left at "Bağlanıyor…".
    /// Leaving this computer's server does not stop it: its bots and routines go on, and coming back is quick.
    pub(crate) fn open_server(&mut self, to: Open) {
        if to == self.open || self.switching {
            return;
        }
        self.account_menu = false;
        self.servers.links.leaving(&to);
        // The window's own start moves on to the server it was left on; its opening screen is there already.
        if !crate::arriving::shown(self) && to != Open::Given {
            self.run_in_for_move();
        }
        match to {
            Open::Here => {
                let data = crate::local_data_dir();
                let headless = std::env::args().any(|a| a == "--snap");
                self.switching = true;
                self.spawn(async move {
                    let _one_at_a_time = crate::RESTARTING.lock().await;
                    let found = if headless {
                        client::local::joined(&data).await.ok_or_else(|| anyhow::anyhow!("no server runs on {}", data.display()))
                    } else {
                        client::local::join_or_start(&data, &client::local::server_bin(), &[]).await
                    };
                    Some(match found {
                        Ok(local) => {
                            crate::FAILED_RESTARTS.store(0, Ordering::Relaxed);
                            *crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
                            Incoming::Switch { endpoint: local.endpoint, open: Open::Here, local_data: Some(data), state: None }
                        }
                        Err(e) => Incoming::Panel(Loaded::ServerRefused(t!("servers_here_failed", error = format!("{e:#}")))),
                    })
                });
            }
            Open::Remote(id) => {
                let Some(remote) = self.servers.remotes.iter().find(|r| r.id == id).cloned() else { return self.stay_here() };
                self.switching = true;
                if let Some(server) = remote.relayed().map(str::to_owned) {
                    self.spawn(async move {
                        let reached = match crate::tunnel::open(server).await {
                            Ok(endpoint) => reach(&endpoint).await.map(|state| (endpoint, state)),
                            Err(why) => Err(why),
                        };
                        Some(match reached {
                            Ok((endpoint, state)) => {
                                Incoming::Switch { endpoint, open: Open::Remote(id), local_data: None, state: Some(Box::new(state)) }
                            }
                            Err(why) => Incoming::Panel(Loaded::ServerRefused(t!("servers_open_failed", name = remote.name, why = why))),
                        })
                    });
                    return;
                }
                self.spawn(async move {
                    let endpoint = Endpoint { base: remote.base.clone(), key: remote.key.clone() };
                    Some(match reach(&endpoint).await {
                        Ok(state) => Incoming::Switch { endpoint, open: Open::Remote(id), local_data: None, state: Some(Box::new(state)) },
                        Err(why) => Incoming::Panel(Loaded::ServerRefused(t!("servers_open_failed", name = remote.name, why = why))),
                    })
                });
            }
            // Given only at start; it is not in the list to be picked again.
            Open::Given => {}
        }
    }

    /// A new window on the server that answered. Only what belongs to this computer comes along (the look, the
    /// zoom, the list's width); the last server's people, bots, chats and open requests go with its window.
    pub(crate) fn switch_to(&mut self, endpoint: Endpoint, open: Open, local_data: Option<PathBuf>, state: Option<Box<protocol::ServerState>>) {
        let Some(waker) = self.waker.clone() else { return };
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
        let mut servers = std::mem::take(&mut self.servers);
        servers.open = match &open {
            Open::Remote(id) => Some(id.clone()),
            _ => None,
        };
        let forgotten = self.forget_on_leave.take().and_then(|id| {
            let name = servers.remotes.iter().find(|r| r.id == id)?.name.clone();
            servers.remove(&id).then_some((id, name))
        });
        let forgotten = forgotten.map(|(id, name)| {
            crate::kept_words::forget_server(&id);
            servers.links.forget(&id);
            name
        });
        let saved = servers.save();
        // A tunnel through openrustbot.com is for the server it goes to; any other one does without it.
        if !servers.relayed(&open) {
            crate::tunnel::close();
        }
        let mut fresh = Host::with(endpoint, local_data, Vec::new(), servers, open.clone());
        fresh.knobs = std::mem::take(&mut self.knobs);
        fresh.prefs = self.prefs.clone();
        fresh.dark = self.dark;
        fresh.follow_system = self.follow_system;
        fresh.clock = self.clock;
        // The opening screen goes on over the new window until the server has sent what it shows.
        fresh.arriving = self.arriving;
        fresh.moving_since = self.moving_since;
        // At the app's start nobody asked for a move, so none is told of.
        let opening = self.arriving && self.moving_since.is_none();
        *self = fresh;
        self.first_state = state;
        crate::setup(self, waker);
        let name = self.server_name(&open);
        match (saved, forgotten) {
            (Ok(()), Some(gone)) => self.say(t!("servers_forgotten", name = gone), None),
            (Err(e), Some(gone)) => self.say(t!("servers_forgotten_unsaved", name = gone, error = e), None),
            (Ok(()), None) if !opening => self.say(t!("servers_opened", name = name), None),
            (Ok(()), None) => {}
            (Err(e), None) => self.say(t!("servers_opened_unsaved", name = name, error = e), None),
        }
    }

    /// A server as the lists name it.
    pub(crate) fn server_name(&self, which: &Open) -> String {
        match which {
            Open::Here => t!("servers_this_computer").into(),
            Open::Remote(id) => self.servers.remotes.iter().find(|r| &r.id == id).map_or_else(|| t!("servers_server").into(), |r| r.name.clone()),
            Open::Given => name_of(&self.endpoint.base),
        }
    }

    pub(crate) fn open_server_form(&mut self) {
        self.settings.server_form = true;
        self.settings.server_address = TextEdit::new("");
        self.settings.server_key = TextEdit::new("").secure();
        self.settings.server_code = None;
    }

    /// Checks what the form was given against the server and saves it when the server takes it.
    pub(crate) fn add_server(&mut self) {
        if self.settings.server_busy {
            return;
        }
        let given = match read_given(&self.settings.server_address.text, &self.settings.server_key.text) {
            Ok(given) => given,
            Err(why) => {
                self.said = Some(why);
                return;
            }
        };
        let code = self.settings.server_code.as_ref().map(|c| c.text.trim().to_owned()).filter(|c| !c.is_empty());
        self.settings.server_busy = true;
        self.said = None;
        self.spawn(async move {
            Some(Incoming::Panel(match add(given, code).await {
                Ok((remote, me)) => Loaded::ServerAdded(remote, me),
                Err(NotAdded::WantsCode) => Loaded::ServerWantsCode,
                Err(NotAdded::Because(why)) => Loaded::ServerRefused(why),
            }))
        });
    }

    pub(crate) fn server_added(&mut self, remote: Remote, me: String) {
        self.settings.server_busy = false;
        let name = remote.name.clone();
        self.servers.add(remote);
        self.settings.server_form = false;
        self.settings.server_code = None;
        self.settings.server_address = TextEdit::new("");
        self.settings.server_key = TextEdit::new("").secure();
        self.said = Some(match self.servers.save() {
            Ok(()) => t!("servers_added", name = name, me = me),
            Err(e) => t!("servers_added_unsaved", name = name, error = e),
        });
    }

    /// The key is right, but the server asks for a code beside it: the form gets a field for it.
    pub(crate) fn server_wants_code(&mut self) {
        self.settings.server_busy = false;
        self.settings.server_code.get_or_insert_with(|| TextEdit::new(""));
        self.said = Some(t!("factor_server_wants_code").into());
    }

    pub(crate) fn server_refused(&mut self, why: String) {
        // A tunnel opened for a server that then did not answer is not left running behind another.
        if !self.servers.relayed(&self.open) {
            crate::tunnel::close();
        }
        self.settings.server_busy = false;
        self.switching = false;
        // A window still opening shows what it has, with this note.
        self.stay_here();
        self.servers.links.stayed();
        self.forget_on_leave = None;
        // The settings page says it at its top; from the person's menu it comes as a note at the bottom.
        if self.screen == Screen::Settings {
            self.said = Some(why);
        } else {
            self.say(why, None);
        }
    }

    /// Forgets a saved server. The open one is left first for this computer's server, so the window always has a
    /// server behind it and one that no longer answers can still be taken off the list.
    pub(crate) fn forget_server(&mut self, id: &str) {
        if self.servers.open.as_deref() == Some(id) {
            if !self.switching {
                self.forget_on_leave = Some(id.to_owned());
                self.open_server(Open::Here);
            }
            return;
        }
        let name = self.server_name(&Open::Remote(id.to_owned()));
        if !self.servers.remove(id) {
            return;
        }
        crate::kept_words::forget_server(id);
        self.servers.links.forget(id);
        self.said = Some(match self.servers.save() {
            Ok(()) => t!("servers_forgotten", name = name),
            Err(e) => t!("servers_forgotten_unsaved", name = name, error = e),
        });
    }
}

impl Host {
    /// Asks whether this computer's server runs, for its row in the list of servers.
    pub(crate) fn check_here(&self) {
        let data = crate::local_data_dir();
        self.spawn(async move { Some(Incoming::Panel(Loaded::HereRunning(client::local::running(&data).await.is_some(), None))) });
    }
}

/// Why a server was not added.
enum NotAdded {
    /// It asks for a code of the owner's authenticator app beside the access key.
    WantsCode,
    Because(String),
}

impl From<String> for NotAdded {
    fn from(why: String) -> Self {
        NotAdded::Because(why)
    }
}

/// Trades a pairing code, or the access key with a code of the authenticator app, for this app's own session, then asks the server who the key is for.
async fn add(given: Given, code: Option<String>) -> Result<(Remote, String), NotAdded> {
    let (base, key) = match given {
        Given::Key { base, key } => key_for(base, key, code).await?,
        Given::Pair { base, code } => {
            let api = Api::new(Endpoint { base: base.clone(), key: String::new() }).with_language(crate::text::current().id());
            match tokio::time::timeout(ANSWER_WITHIN, api.pair_device(&code, &device_name())).await {
                Ok(Ok(token)) => (base, token.token),
                Ok(Err(e)) if refused(&e) => {
                    return Err(t!("servers_pair_refused", name = name_of(&base), error = format!("{e:#}")).into());
                }
                Ok(Err(e)) => return Err(t!("servers_failed_because", name = name_of(&base), why = why(&e)).into()),
                Err(_) => return Err(plural!("servers_no_answer", ANSWER_WITHIN.as_secs(), name = name_of(&base)).into()),
            }
        }
    };
    let me = reach(&Endpoint { base: base.clone(), key: key.clone() })
        .await
        .map(|state| state.me.name)
        .map_err(|why| t!("servers_not_added", name = name_of(&base), why = why))?;
    let id = format!("s{:x}", crate::now_ms());
    Ok((Remote { id, name: name_of(&base), base, key }, me))
}

/// The key this app keeps for the server: a session of its own the access key is traded for, with a code where the server
/// asks for one beside it. So a change of the access key does not shut this app out, and its access can be ended alone.
async fn key_for(base: String, key: String, code: Option<String>) -> Result<(String, String), NotAdded> {
    let api = Api::new(Endpoint { base: base.clone(), key: String::new() }).with_language(crate::text::current().id());
    match tokio::time::timeout(ANSWER_WITHIN, api.session_with_key(&key, code.clone(), &device_name())).await {
        Ok(Ok(token)) => Ok((base, token.token)),
        Ok(Err(e)) if client::code_needed(&e) => Err(NotAdded::WantsCode),
        Ok(Err(e)) if code.is_some() => Err(format!("{e:#}").into()),
        // A server too old to trade it takes the key itself; what else is wrong shows as its state is read next.
        Ok(Err(_)) => Ok((base, key)),
        Err(_) => Err(plural!("servers_no_answer", ANSWER_WITHIN.as_secs(), name = name_of(&base)).into()),
    }
}

/// What the server answers for the key's person, or why it gave nothing, in words for the person. The window that
/// moves to the server starts from this answer rather than asking for it again.
async fn reach(endpoint: &Endpoint) -> Result<protocol::ServerState, String> {
    let api = Api::new(endpoint.clone()).with_language(crate::text::current().id());
    match tokio::time::timeout(ANSWER_WITHIN, api.state()).await {
        Ok(Ok(state)) => Ok(state),
        Ok(Err(e)) => Err(why(&e)),
        Err(_) => Err(plural!("servers_reach_timeout", ANSWER_WITHIN.as_secs())),
    }
}

/// Whether the server answered and turned the key or code down, rather than not being reached.
fn refused(e: &anyhow::Error) -> bool {
    let text = format!("{e:#}");
    text.contains("(401") || text.contains("(403")
}

fn why(e: &anyhow::Error) -> String {
    let text = format!("{e:#}");
    if refused(e) {
        t!("servers_why_refused", detail = text)
    } else if answered(&text) {
        t!("servers_why_error", detail = text)
    } else {
        t!("servers_why_unreachable", detail = text)
    }
}

/// The client names an HTTP status the server gave as `(NNN Reason)`; a failure without one never reached it.
fn answered(text: &str) -> bool {
    text.match_indices('(').any(|(at, _)| matches!(text.as_bytes().get(at + 1..), Some([a, b, c, b' ', ..]) if a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit())) || text.contains("the server answered")
}

/// How the server lists this computer among its signed-in devices.
pub(crate) fn device_name() -> String {
    let asked = || {
        let mut command = if cfg!(target_os = "macos") {
            let mut c = std::process::Command::new("scutil");
            c.args(["--get", "ComputerName"]);
            c
        } else {
            std::process::Command::new("hostname")
        };
        command.output().ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8(o.stdout).ok())
    };
    let computer = if cfg!(windows) { std::env::var("COMPUTERNAME").ok() } else { asked() }
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match computer {
        Some(c) => format!("OpenRustBot masaüstü · {c}"),
        None => "OpenRustBot masaüstü".into(),
    }
}

/// Which server the window is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// This computer's own.
    Here,
    /// A saved one, by its id.
    Remote(String),
    /// The one `OPENRUSTBOT_URL` gave at start, which is not in the list.
    Given,
}

/// A server other than this computer's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub id: String,
    /// Shown in the lists: the address without its scheme.
    pub name: String,
    /// `https://bot.example.com`, without a trailing slash.
    pub base: String,
    /// The server's access key, or the token of this app's device session there.
    pub key: String,
}

impl Remote {
    /// The openrustbot.com id of a server reached through the relay, which is kept in place of an address.
    pub fn relayed(&self) -> Option<&str> {
        self.base.strip_prefix(crate::openrustbot::RELAYED)
    }

    /// Where the lists say the server is.
    pub fn shown_address(&self) -> String {
        if self.relayed().is_some() { t!("openrustbot_relayed_address").into() } else { self.base.clone() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Servers {
    pub remotes: Vec<Remote>,
    /// The remote open now; `None` for this computer's server.
    pub open: Option<String>,
    /// Which of them have the same bot; kept in a file of its own.
    pub(crate) links: linked::Links,
}

impl Servers {
    /// The list as `render` wrote it. A broken file gives an empty list, which opens this computer's server, and a
    /// remembered choice that names no saved server does the same.
    pub fn parse(saved: &str) -> Self {
        let Ok(saved) = serde_json::from_str::<Value>(saved) else { return Self::default() };
        let field = |v: &Value, name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
        let remotes: Vec<Remote> = saved
            .get("remotes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| {
                Some(Remote { id: field(r, "id")?, name: field(r, "name")?, base: field(r, "base")?, key: field(r, "key")? })
            })
            .collect();
        let open = field(&saved, "open").filter(|id| remotes.iter().any(|r| &r.id == id));
        Self { remotes, open, links: Default::default() }
    }

    pub fn render(&self) -> String {
        let remotes: Vec<Value> =
            self.remotes.iter().map(|r| json!({ "id": r.id, "name": r.name, "base": r.base, "key": r.key })).collect();
        let mut out = serde_json::to_string_pretty(&json!({ "open": self.open, "remotes": remotes })).unwrap_or_default();
        out.push('\n');
        out
    }

    /// The servers saved on this computer; none when nothing is saved or a headless check gave no file.
    pub fn load() -> Self {
        let list = file().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| Self::parse(&s)).unwrap_or_default();
        Self { links: linked::Links::load(), ..list }
    }

    /// Writes the list readable by this user alone, whole or not at all.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = file() else { return Ok(()) };
        write_private(&file, &self.render())
    }

    /// Whether `open` is a saved server reached through openrustbot.com.
    pub fn relayed(&self, open: &Open) -> bool {
        self.relayed_id(open).is_some()
    }

    /// The openrustbot.com id of `open`, when it is a saved server reached through openrustbot.com.
    pub fn relayed_id(&self, open: &Open) -> Option<String> {
        let Open::Remote(id) = open else { return None };
        self.remotes.iter().find(|r| &r.id == id)?.relayed().map(str::to_owned)
    }

    pub fn opened(&self) -> Option<&Remote> {
        let id = self.open.as_deref()?;
        self.remotes.iter().find(|r| r.id == id)
    }

    /// Adds a server, or gives one already saved at that address its new key under the same id; the id kept.
    pub fn add(&mut self, remote: Remote) -> String {
        if let Some(had) = self.remotes.iter_mut().find(|r| r.base == remote.base) {
            had.key = remote.key;
            had.name = remote.name;
            return had.id.clone();
        }
        let id = remote.id.clone();
        self.remotes.push(remote);
        id
    }

    /// Forgets a server; the open one is never removed, so the window always has a server behind it.
    pub fn remove(&mut self, id: &str) -> bool {
        if self.open.as_deref() == Some(id) {
            return false;
        }
        let before = self.remotes.len();
        self.remotes.retain(|r| r.id != id);
        self.remotes.len() != before
    }
}

/// Writes `text` to `file` readable by this user alone, whole or not at all, since it holds keys.
pub(crate) fn write_private(file: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = file.with_extension("part");
    {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&part)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
    }
    // A file left from before with wider rights keeps them through the rename otherwise.
    #[cfg(unix)]
    std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    std::fs::rename(&part, file)
}

/// What the add form was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Given {
    /// A pairing link: its server and the one-time code to trade for a device session.
    Pair { base: String, code: String },
    /// An address and the server's access key.
    Key { base: String, key: String },
}

/// Reads the add form, in words for the person when it cannot be used.
pub fn read_given(address: &str, key: &str) -> Result<Given, String> {
    let address = address.trim();
    if let Some(pair) = protocol::account::PairCode::from_link(address) {
        return Ok(Given::Pair { base: normal_base(&pair.url)?, code: pair.code });
    }
    if protocol::account::link_rest(address).is_some() {
        return Err(t!("servers_pair_link_unreadable").into());
    }
    if address.is_empty() {
        return Err(t!("servers_address_needed").into());
    }
    let base = normal_base(address)?;
    let key = key.trim();
    if key.is_empty() {
        return Err(t!("servers_key_needed").into());
    }
    Ok(Given::Key { base, key: key.to_owned() })
}

/// The address as requests are built on it: with a scheme and no trailing slash or path. Without a scheme a
/// server on this computer or the local network is taken as plain `http` (the server serves no TLS itself) and
/// any other as `https`, where it sits behind a proxy that does.
pub fn normal_base(address: &str) -> Result<String, String> {
    let address = address.trim().trim_end_matches('/');
    let (scheme, rest) = match address.split_once("://") {
        Some((s, rest)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => {
            (s.to_ascii_lowercase(), rest)
        }
        Some((s, _)) => return Err(t!("servers_bad_scheme", scheme = s)),
        None => {
            let host = host_of(address);
            let local = host == "localhost"
                || host.ends_with(".local")
                || host.starts_with('[')
                || host.parse::<std::net::Ipv4Addr>().is_ok();
            ((if local { "http" } else { "https" }).to_owned(), address)
        }
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return Err(t!("servers_not_an_address").into());
    }
    Ok(format!("{scheme}://{authority}"))
}

/// The address as the lists show it.
pub fn name_of(base: &str) -> String {
    base.split_once("://").map_or(base, |(_, rest)| rest).to_owned()
}

fn host_of(authority: &str) -> &str {
    let authority = authority.split('/').next().unwrap_or_default();
    if authority.starts_with('[') {
        return authority.split_inclusive(']').next().unwrap_or(authority);
    }
    authority.split(':').next().unwrap_or(authority)
}

/// `desktop-servers` in the app's own data folder; `--servers <file>` for another. A headless check without it
/// gets none.
fn file() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    match args.windows(2).find_map(|w| match w {
        [flag, path] if flag == "--servers" => Some(path),
        _ => None,
    }) {
        Some(path) => Some(PathBuf::from(path)),
        None if args.iter().any(|a| a == "--snap") => None,
        None => Some(client::local::default_data_dir().join("desktop-servers")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(id: &str, base: &str) -> Remote {
        Remote { id: id.into(), name: name_of(base), base: base.into(), key: format!("key-{id}") }
    }

    #[test]
    fn saved_servers_come_back_as_they_were_written() {
        crate::text::for_tests();
        let servers =
            Servers { remotes: vec![remote("a", "https://bot.example.com"), remote("b", "http://192.168.1.5:7420")], open: Some("b".into()), ..Default::default() };
        assert_eq!(Servers::parse(&servers.render()), servers);
        assert_eq!(Servers::parse(&Servers::default().render()), Servers::default());
    }

    #[test]
    fn a_broken_file_or_a_choice_of_a_server_not_saved_opens_this_computer() {
        assert_eq!(Servers::parse("{not json"), Servers::default());
        let saved = Servers { remotes: vec![remote("a", "https://bot.example.com")], open: Some("gone".into()), ..Default::default() };
        assert_eq!(Servers::parse(&saved.render()).open, None);
    }

    #[test]
    fn adding_a_saved_address_again_changes_its_key_and_keeps_its_id() {
        let mut servers = Servers { remotes: vec![remote("a", "https://bot.example.com")], open: None, ..Default::default() };
        let id = servers.add(Remote { key: "new".into(), ..remote("b", "https://bot.example.com") });
        assert_eq!(id, "a");
        assert_eq!(servers.remotes.len(), 1);
        assert_eq!(servers.remotes[0].key, "new");
    }

    #[test]
    fn the_open_server_is_not_removed() {
        let mut servers = Servers { remotes: vec![remote("a", "https://x.example"), remote("b", "https://y.example")], open: Some("a".into()), ..Default::default() };
        assert!(!servers.remove("a"));
        assert!(servers.remove("b"));
        assert_eq!(servers.remotes.len(), 1);
    }

    #[test]
    fn an_address_gets_a_scheme_and_loses_its_path() {
        assert_eq!(normal_base("bot.example.com/").unwrap(), "https://bot.example.com");
        assert_eq!(normal_base("HTTPS://bot.example.com/api/state").unwrap(), "https://bot.example.com");
        assert_eq!(normal_base("192.168.1.5:7420").unwrap(), "http://192.168.1.5:7420");
        assert_eq!(normal_base("localhost:7420").unwrap(), "http://localhost:7420");
        assert_eq!(normal_base("mac-mini.local:7420").unwrap(), "http://mac-mini.local:7420");
        assert!(normal_base("ftp://bot.example.com").is_err());
        assert!(normal_base("not an address").is_err());
    }

    #[test]
    fn a_refused_key_is_told_apart_from_a_failing_server_and_one_not_reached() {
        crate::text::for_tests();
        assert!(why(&anyhow::anyhow!("invalid key (401 Unauthorized)")).starts_with("sunucu anahtarı kabul etmedi"));
        assert!(why(&anyhow::anyhow!("boom (500 Internal Server Error)")).starts_with("sunucu bir hata verdi"));
        assert!(why(&anyhow::anyhow!("error sending request for url (https://x.example/api/state)")).starts_with("sunucuya ulaşılamadı"));
    }

    #[test]
    fn the_form_takes_a_pairing_link_or_an_address_with_its_key() {
        let link = protocol::account::PairCode { url: "https://bot.example.com".into(), server: None, code: "ABC-123".into() }.to_link();
        assert_eq!(read_given(&link, ""), Ok(Given::Pair { base: "https://bot.example.com".into(), code: "ABC-123".into() }));
        assert_eq!(
            read_given(" bot.example.com ", " k "),
            Ok(Given::Key { base: "https://bot.example.com".into(), key: "k".into() })
        );
        assert!(read_given("bot.example.com", "").is_err(), "an address alone has no key");
        assert!(read_given("openrustbot://pair?url=x", "").is_err(), "a cut link says so");
    }
}
