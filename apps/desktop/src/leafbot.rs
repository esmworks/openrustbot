//! The openrustbot.com account on this computer: signing in by an emailed code, the account's servers to add to the
//! list, and what opening one of them takes (the sign-in and this computer's device key, see `tunnel`).
//!
//! The sign-in and the key live in `desktop-leafbot` beside the server list, readable by this user alone. A headless
//! check reads and writes none, as with the list, so a scripted run never signs in or out.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use relay::account::{Account, DEFAULT_ACCOUNT, Failed, Server, SignedIn};
use rune::{El, TextEdit};
use serde_json::{Value, json};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::leafbot_here::{self, Here, OpenLink};
use crate::panels::{self, Loaded};
use crate::servers::{Open, Remote};
use crate::settings::{card, empty, item, tag};
use crate::text::t;
use crate::{Host, Incoming};

/// Where a server through openrustbot.com is kept in the list: its id there, not an address, since it has none.
pub(crate) const RELAYED: &str = "leafbot:";

/// The account service; `OPENRUSTBOT_ACCOUNT_URL` points a development build at another.
pub(crate) fn account_url() -> String {
    std::env::var("OPENRUSTBOT_ACCOUNT_URL").unwrap_or_else(|_| DEFAULT_ACCOUNT.to_owned())
}

/// What is kept on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    pub email: Option<String>,
    /// The account's bearer token for this computer; gone when signed out.
    pub token: Option<String>,
    /// This computer's Ed25519 key, which every ticket is bound to. It stays through a sign-out.
    pub device_key: Option<[u8; 32]>,
}

impl Saved {
    fn parse(text: &str) -> Saved {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Saved::default() };
        let field = |name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
        let device_key = field("deviceKey").and_then(|k| B64.decode(k).ok()).and_then(|b| <[u8; 32]>::try_from(b).ok());
        Saved { email: field("email"), token: field("token"), device_key }
    }

    fn render(&self) -> String {
        let mut out = serde_json::to_string_pretty(&json!({
            "email": self.email,
            "token": self.token,
            "deviceKey": self.device_key.map(|k| B64.encode(k)),
        }))
        .unwrap_or_default();
        out.push('\n');
        out
    }

    pub fn signed_in(&self) -> Option<&str> {
        self.token.as_ref().and(self.email.as_deref())
    }

    pub fn account(&self) -> anyhow::Result<Account> {
        Account::new(&account_url(), self.token.clone())
    }

    /// This computer's key, made the first time.
    pub fn key(&mut self) -> relay::SigningKey {
        let bytes = *self.device_key.get_or_insert_with(|| relay::proof::new_key().to_bytes());
        relay::SigningKey::from_bytes(&bytes)
    }
}

static SAVED: LazyLock<Mutex<Saved>> = LazyLock::new(|| Mutex::new(file().map(|f| load(&f)).unwrap_or_default()));

/// What `file` keeps. A file that is there but cannot be read as one is copied aside first: the next change writes a
/// new one, and this computer's key in the old one, which its tickets are bound to, would be lost with it.
fn load(file: &std::path::Path) -> Saved {
    let Ok(text) = std::fs::read_to_string(file) else { return Saved::default() };
    if serde_json::from_str::<Value>(&text).is_err() && !text.trim().is_empty() {
        let aside = file.with_extension("unreadable");
        if std::fs::copy(file, &aside).is_ok() {
            eprintln!("openrustbot-desktop: {} could not be read; it was copied to {}", file.display(), aside.display());
        }
    }
    Saved::parse(&text)
}

/// The account as kept now.
pub(crate) fn saved() -> Saved {
    SAVED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Changes what is kept and writes it.
pub(crate) fn update(change: impl FnOnce(&mut Saved)) -> std::io::Result<Saved> {
    let mut saved = SAVED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // The change is made on a copy and kept only once it is written, so a change that panics or a write that fails leaves
    // the account as it was, in memory and on disk alike.
    let mut next = saved.clone();
    change(&mut next);
    if let Some(file) = file() {
        crate::servers::write_private(&file, &next.render())?;
    }
    *saved = next.clone();
    Ok(next)
}

/// `desktop-leafbot` in the app's own data folder; none for a headless check.
fn file() -> Option<PathBuf> {
    if std::env::args().any(|a| a == "--snap") {
        return None;
    }
    Some(client::local::default_data_dir().join("desktop-leafbot"))
}

/// The account card's state.
#[derive(Default)]
pub struct Form {
    pub email: TextEdit,
    pub code: TextEdit,
    /// The code was sent; the form asks for it.
    pub code_sent: bool,
    pub busy: bool,
    /// The account's servers, once read.
    pub servers: Option<Vec<Server>>,
}

/// What an account call brought back.
pub enum Event {
    CodeSent,
    SignedIn(SignedIn),
    Servers(Vec<Server>),
    SignedOut,
    Failed(String),
    /// This computer's server linked to the account (its id there), left as it was (none), or not linked (why).
    Here(Result<Option<String>, String>),
    /// How the open server of another computer, by its id in the app's list, stands on the account.
    OpenLink(String, Option<leafbot_here::OpenLink>),
}

/// A failure of the account in words for the person.
pub(crate) fn failed_text(f: &Failed) -> String {
    match f {
        Failed::SignedOut => t!("leafbot_signed_out").into(),
        Failed::Refused { code, .. } if code == "invalid_code" => t!("leafbot_invalid_code").into(),
        Failed::Refused { status: 429, .. } => t!("leafbot_busy").into(),
        Failed::Refused { code, .. } if code == "mail_unavailable" || code == "mail_failed" => t!("leafbot_mail_failed").into(),
        Failed::Refused { status, code } => t!("leafbot_refused", code = if code.is_empty() { status.to_string() } else { code.clone() }),
        Failed::Unreachable(why) => t!("leafbot_unreachable", why = why),
    }
}

fn event_of<T>(result: Result<T, Failed>, ok: impl FnOnce(T) -> Event) -> Event {
    match result {
        Ok(v) => ok(v),
        Err(Failed::SignedOut) => Event::SignedOut,
        Err(e) => Event::Failed(failed_text(&e)),
    }
}

impl Host {
    /// The Connection page opened: the account's servers are read again when signed in.
    pub(crate) fn leafbot_open(&mut self) {
        if saved().signed_in().is_some() && !self.settings.leafbot.busy {
            self.leafbot_load_servers();
        }
    }

    fn leafbot_spawn(&mut self, work: impl Future<Output = Event> + Send + 'static) {
        self.settings.leafbot.busy = true;
        self.said = None;
        self.spawn(async move { Some(Incoming::Panel(Loaded::Leafbot(work.await))) });
    }

    pub(crate) fn leafbot_send_code(&mut self) {
        let email = self.settings.leafbot.email.text.trim().to_owned();
        if !email.contains('@') {
            self.said = Some(t!("leafbot_email_needed").into());
            return;
        }
        let account = match Account::new(&account_url(), None) {
            Ok(a) => a,
            Err(e) => {
                self.said = Some(t!("leafbot_unreachable", why = format!("{e:#}")));
                return;
            }
        };
        self.leafbot_spawn(async move { event_of(account.start_sign_in(&email).await, |_| Event::CodeSent) });
    }

    pub(crate) fn leafbot_sign_in(&mut self) {
        let email = self.settings.leafbot.email.text.trim().to_owned();
        let code = self.settings.leafbot.code.text.trim().to_owned();
        if code.chars().filter(char::is_ascii_digit).count() != 6 {
            self.said = Some(t!("leafbot_code_needed").into());
            return;
        }
        let account = match Account::new(&account_url(), None) {
            Ok(a) => a,
            Err(e) => {
                self.said = Some(t!("leafbot_unreachable", why = format!("{e:#}")));
                return;
            }
        };
        self.leafbot_spawn(async move { event_of(account.finish_sign_in(&email, &code).await, Event::SignedIn) });
    }

    pub(crate) fn leafbot_load_servers(&mut self) {
        let account = match saved().account() {
            Ok(a) => a,
            Err(e) => {
                self.said = Some(t!("leafbot_unreachable", why = format!("{e:#}")));
                return;
            }
        };
        self.leafbot_spawn(async move { event_of(account.servers().await, Event::Servers) });
    }

    /// Forgets the sign-in here; the device key stays, so tickets go on naming this computer.
    pub(crate) fn leafbot_sign_out(&mut self) {
        let f = &mut self.settings.leafbot;
        f.servers = None;
        f.code_sent = false;
        f.code = TextEdit::new("");
        if let Err(e) = update(|s| s.token = None) {
            self.said = Some(t!("leafbot_unsaved", error = e));
        }
    }

    pub(crate) fn leafbot_event(&mut self, event: Event) {
        // Linking this computer's server runs beside the account card's own calls, so it leaves `busy` as it is.
        let event = match event {
            Event::Here(result) => return self.leafbot_here_event(result),
            Event::OpenLink(remote, state) => return self.leafbot_open_link_event(remote, state),
            other => other,
        };
        let f = &mut self.settings.leafbot;
        f.busy = false;
        match event {
            Event::CodeSent => {
                f.code_sent = true;
                f.code = TextEdit::new("");
                self.said = Some(t!("leafbot_code_sent", email = f.email.text.trim()));
            }
            Event::SignedIn(signed) => {
                f.code_sent = false;
                f.code = TextEdit::new("");
                let kept = update(|s| {
                    s.email = Some(signed.user.email.clone());
                    s.token = Some(signed.token.clone());
                    s.key();
                });
                if let Err(e) = kept {
                    self.said = Some(t!("leafbot_unsaved", error = e));
                }
                self.leafbot_load_servers();
                self.leafbot_link_here();
            }
            Event::Servers(list) => {
                f.servers = Some(list);
                self.leafbot_check_open();
            }
            Event::SignedOut => {
                self.leafbot_sign_out();
                self.said = Some(t!("leafbot_signed_out").into());
            }
            Event::Failed(why) => self.said = Some(why),
            Event::Here(_) | Event::OpenLink(..) => {}
        }
    }

    /// Puts an account's server in the list, opened through the relay.
    pub(crate) fn leafbot_add(&mut self, server: &Server) {
        let remote = Remote {
            id: format!("s{:x}", crate::now_ms()),
            name: server.name.clone(),
            base: format!("{RELAYED}{}", server.id),
            key: String::new(),
        };
        let name = remote.name.clone();
        self.servers.add(remote);
        self.said = Some(match self.servers.save() {
            Ok(()) => t!("leafbot_server_added", name = name),
            Err(e) => t!("servers_added_unsaved", name = name, error = e),
        });
    }
}

fn role_text(role: &str) -> &'static str {
    match role {
        "owner" => t!("leafbot_role_owner"),
        "admin" => t!("leafbot_role_admin"),
        _ => t!("leafbot_role_member"),
    }
}

/// The account on the Connection page: a sign-in form, or who is signed in and the servers to add.
pub(crate) fn account_card(s: &Host, p: &Pal) -> El {
    let f = &s.settings.leafbot;
    let busy = f.busy;
    let mut rows = Vec::new();
    match saved().signed_in().map(str::to_owned) {
        None => {
            let mut form = rune::col().key("leafbot-form").w_full().px(16.0).py(16.0).gap(8.0);
            if f.code_sent {
                form = form.child(panels::field(p, "leafbot-code", t!("leafbot_code_field"), &f.code, false, |s| &mut s.settings.leafbot.code));
            } else {
                form = form.child(panels::field(p, "leafbot-email", t!("leafbot_email_field"), &f.email, false, |s| &mut s.settings.leafbot.email));
            }
            let mut actions = rune::row().key("leafbot-actions").w_full().gap(8.0).center_y();
            if busy {
                actions = actions.child(panels::faint(p, t!("leafbot_asking")));
            }
            actions = actions.child(rune::spacer());
            if f.code_sent {
                actions = actions
                    .child(button(p, "leafbot-back", t!("settings_cancel"), Variant::Ghost, None, !busy).on_press(|s: &mut Host| {
                        s.settings.leafbot.code_sent = false;
                    }))
                    .child(button(p, "leafbot-sign-in", t!("leafbot_sign_in"), Variant::Submit, None, !busy).on_press(|s: &mut Host| s.leafbot_sign_in()));
            } else {
                actions = actions.child(
                    button(p, "leafbot-send", t!("leafbot_send_code"), Variant::Submit, None, !busy).on_press(|s: &mut Host| s.leafbot_send_code()),
                );
            }
            rows.push(form.child(actions));
        }
        Some(email) => {
            rows.push(item(
                p,
                "leafbot-who",
                None,
                t!("leafbot_signed_in", email = email),
                None,
                vec![
                    button(p, "leafbot-refresh", t!("leafbot_refresh"), Variant::Neutral, None, !busy).on_press(|s: &mut Host| s.leafbot_load_servers()),
                    button(p, "leafbot-sign-out", t!("leafbot_sign_out"), Variant::GhostMuted, None, !busy).on_press(|s: &mut Host| s.leafbot_sign_out()),
                ],
            ));
            // The open server of another computer, when it is on no account yet.
            let open = match &s.open {
                Open::Remote(id) => s.servers.remotes.iter().find(|r| &r.id == id),
                Open::Here | Open::Given => None,
            };
            let open_state = open.and_then(|r| leafbot_here::open_link(&r.id));
            if let Some(remote) = open {
                let link = |label: &str, enabled: bool| {
                    button(p, "leafbot-link-open", label, Variant::Submit, None, enabled).on_press(|s: &mut Host| s.leafbot_link_open())
                };
                match &open_state {
                    Some(OpenLink::Linkable) => rows.push(item(
                        p,
                        "leafbot-open",
                        None,
                        remote.name.clone(),
                        Some(t!("leafbot_open_not_linked").into()),
                        vec![link(t!("leafbot_link_open"), true)],
                    )),
                    Some(OpenLink::Linking) => rows.push(item(
                        p,
                        "leafbot-open",
                        None,
                        remote.name.clone(),
                        Some(t!("leafbot_open_not_linked").into()),
                        vec![link(t!("leafbot_linking_open"), false)],
                    )),
                    Some(OpenLink::Failed(why)) => {
                        rows.push(item(p, "leafbot-open", None, remote.name.clone(), Some(t!("leafbot_open_not_linked").into()), vec![link(t!("leafbot_link_open"), true)]));
                        rows.push(empty(p, "leafbot-open-failed", &t!("leafbot_link_open_failed", why = why)));
                    }
                    Some(OpenLink::Linked(_)) | None => {}
                }
            }
            let open_id = match open_state {
                Some(OpenLink::Linked(id)) => id,
                _ => None,
            };
            match &f.servers {
                None if busy => rows.push(empty(p, "leafbot-loading", t!("leafbot_servers_loading"))),
                None => {}
                Some(list) if list.is_empty() => rows.push(empty(p, "leafbot-none", t!("leafbot_servers_none"))),
                Some(list) => {
                    let here = match leafbot_here::here() {
                        Here::Linked(id) => Some(id),
                        _ => None,
                    };
                    for server in list {
                        let base = format!("{RELAYED}{}", server.id);
                        let control = if here.as_deref() == Some(server.id.as_str()) {
                            // This computer's own server, which the window opens without the relay.
                            tag(p, &format!("leafbot-here-{}", server.id), t!("leafbot_this_computer"))
                        } else if open_id.as_deref() == Some(server.id.as_str()) {
                            // The server the window has open, reached by its own address.
                            tag(p, &format!("leafbot-open-{}", server.id), t!("leafbot_open_now"))
                        } else if leafbot_here::earlier_app(&server.id) {
                            // The earlier Leaf Bot app's server: listed, and left to that app, which opens it.
                            tag(p, &format!("leafbot-earlier-{}", server.id), t!("leafbot_earlier_app"))
                        } else if s.servers.remotes.iter().any(|r| r.base == base) {
                            tag(p, &format!("leafbot-added-{}", server.id), t!("leafbot_added"))
                        } else {
                            let picked = server.clone();
                            button(p, &format!("leafbot-add-{}", server.id), t!("leafbot_add"), Variant::Neutral, None, true)
                                .on_press(move |s: &mut Host| s.leafbot_add(&picked))
                        };
                        rows.push(item(p, &format!("leafbot-server-{}", server.id), None, server.name.clone(), Some(role_text(&server.role).into()), vec![control]));
                    }
                }
            }
            if let Here::Failed(why) = leafbot_here::here() {
                rows.push(empty(p, "leafbot-here-failed", &t!("leafbot_here_failed", why = why)));
            }
        }
    }
    card(p, "leafbot", Some(t!("leafbot_title")), Some(t!("leafbot_hint").into()), rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_and_key_come_back_as_they_were_written() {
        let saved = Saved { email: Some("ada@example.com".into()), token: Some("t".into()), device_key: Some([7; 32]) };
        assert_eq!(Saved::parse(&saved.render()), saved);
        assert_eq!(saved.signed_in(), Some("ada@example.com"));
        let out = Saved { token: None, ..saved.clone() };
        assert_eq!(Saved::parse(&out.render()).signed_in(), None, "signed out, the key kept");
        assert_eq!(Saved::parse(&out.render()).device_key, Some([7; 32]));
        assert_eq!(Saved::parse("{broken"), Saved::default());
        let dir = std::env::temp_dir().join(format!("account-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("desktop-account");
        std::fs::write(&f, "{broken").unwrap();
        assert_eq!(load(&f), Saved::default());
        assert_eq!(std::fs::read_to_string(f.with_extension("unreadable")).unwrap(), "{broken", "kept aside before it is written over");
        std::fs::write(&f, saved.render()).unwrap();
        std::fs::remove_file(f.with_extension("unreadable")).unwrap();
        assert_eq!(load(&f), saved);
        assert!(!f.with_extension("unreadable").exists(), "a file read well is not copied");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
