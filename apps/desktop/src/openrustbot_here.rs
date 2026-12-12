//! This computer's own server on the openrustbot.com account. Once the app is signed in there, the server it runs here
//! is linked to the account with an install code the app asks for, as the person would link a server they set up
//! elsewhere: the account then lists it beside their other servers, their other devices reach it through the relay,
//! and the account's owner becomes its owner. The person signed in to the app already, so nothing is asked of them.
//!
//! It is tried at most once for each sign-in while the app runs: a server the owner unlinked in Settings stays so
//! until the app starts again, and an account out of reach is not asked on every reconnect. A server linked already,
//! to openrustbot.com or to an account service of its own, is left as it is. It is linked whichever server the window
//! shows, as long as it runs; one that does not is tried when it is opened.
//!
//! A server of another computer the window has open, added by its address and key, is linked only when the person
//! asks, with the button the account card shows for it: it may be someone else's, which the account would then list
//! as theirs.

use std::sync::Mutex;

use client::Api;
use relay::account::{Account, DEFAULT_ACCOUNT};

use crate::openrustbot::{self, Event};
use crate::panels::Loaded;
use crate::servers::{self, Open};
use crate::{Host, Incoming};

/// The sign-in last tried: a later sign-in (another account, or the same one again) tries once more.
static TRIED: Mutex<Option<String>> = Mutex::new(None);

/// How this computer's server stands on the account, as far as this run of the app knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Here {
    #[default]
    Unknown,
    /// Its id at the account, which the account's list shows as this computer.
    Linked(String),
    /// Why it could not be linked, in words for the person.
    Failed(String),
}

static HERE: Mutex<Here> = Mutex::new(Here::Unknown);

/// How the open server of another computer stands on the account, as far as this run of the app knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenLink {
    /// Linked to no account: the card offers to link it.
    Linkable,
    Linking,
    /// Linked to this account, as the account's server id.
    Linked(Option<String>),
    /// Why linking it failed, in words for the person.
    Failed(String),
}

/// The saved server `OpenLink` is about, by its id in the app's list, and how it stands.
static OPEN_LINK: Mutex<Option<(String, OpenLink)>> = Mutex::new(None);

/// How the saved server `remote` stands on the account, when this run asked.
pub(crate) fn open_link(remote: &str) -> Option<OpenLink> {
    let known = OPEN_LINK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    known.as_ref().filter(|(id, _)| id == remote).map(|(_, state)| state.clone())
}

fn set_open_link(remote: &str, state: Option<OpenLink>) {
    *OPEN_LINK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = state.map(|s| (remote.to_owned(), s));
}

pub(crate) fn here() -> Here {
    HERE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Whether the account's server `id` is one the earlier Leaf Bot app runs. This app's servers make their ids as
/// UUIDv7, that app's as UUIDv4; the two speak different tunnels, so this app cannot open one of that app's.
pub(crate) fn earlier_app(id: &str) -> bool {
    uuid::Uuid::parse_str(id).map(|u| u.get_version_num() != 7).unwrap_or(false)
}

impl Host {
    /// Links this computer's server to the account the app is signed in to, when it runs and is linked to none.
    pub(crate) fn openrustbot_link_here(&mut self) {
        if rune::is_headless() {
            return;
        }
        // A run on a scratch data folder keeps the sign-in of the person's own app (`openrustbot::file`): it would put a
        // new server on their real account each time. It links only to an account service of its own.
        if crate::local_data_dir() != client::local::default_data_dir() && openrustbot::account_url() == DEFAULT_ACCOUNT {
            return;
        }
        let saved = openrustbot::saved();
        let Some(token) = saved.token.clone().filter(|_| saved.signed_in().is_some()) else { return };
        {
            let mut tried = TRIED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if tried.as_deref() == Some(token.as_str()) {
                return;
            }
            *tried = Some(token);
        }
        let Ok(account) = saved.account() else { return };
        let shown = (self.open == Open::Here).then(|| self.api.clone());
        let data = crate::local_data_dir();
        self.spawn(async move {
            let api = match shown {
                Some(api) => api,
                None => match client::local::running(&data).await {
                    Some(endpoint) => Api::new(endpoint),
                    None => {
                        // Not running while the window is on another server: tried again when it is opened.
                        *TRIED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                        return None;
                    }
                },
            };
            Some(Incoming::Panel(Loaded::Openrustbot(Event::Here(link_here(&api, &account).await))))
        });
    }

    /// Asks the open server of another computer whether it is on an account, for the card to offer linking it. One
    /// opened through the account is on it already, and one whose key is not its owner's cannot say.
    pub(crate) fn openrustbot_check_open(&mut self) {
        let Open::Remote(id) = self.open.clone() else { return };
        if self.servers.relayed(&self.open) || openrustbot::saved().signed_in().is_none() || open_link(&id) == Some(OpenLink::Linking) {
            return;
        }
        let Ok(account) = openrustbot::saved().account() else { return };
        let api = self.api.clone();
        self.spawn(async move {
            let state = match api.link_status().await {
                Ok(status) if !status.linked => Some(OpenLink::Linkable),
                Ok(status) if ours(&account, status.service.as_deref()) => Some(OpenLink::Linked(status.server)),
                // Linked to an account service of its own, or not the owner's to ask.
                _ => None,
            };
            Some(Incoming::Panel(Loaded::Openrustbot(Event::OpenLink(id, state))))
        });
    }

    /// Links the open server of another computer to the account, as the person asked on the card.
    pub(crate) fn openrustbot_link_open(&mut self) {
        let Open::Remote(id) = &self.open else { return };
        let Some(remote) = self.servers.remotes.iter().find(|r| &r.id == id).cloned() else { return };
        let Ok(account) = openrustbot::saved().account() else { return };
        set_open_link(&remote.id, Some(OpenLink::Linking));
        let api = self.api.clone();
        self.spawn(async move {
            let linked = async {
                let code = account.install_code(&remote.name).await.map_err(|e| openrustbot::failed_text(&e))?;
                api.link(account.base(), &code).await.map_err(|e| format!("{e:#}"))
            }
            .await;
            let state = match linked {
                Ok(status) => OpenLink::Linked(status.server),
                Err(why) => OpenLink::Failed(why),
            };
            Some(Incoming::Panel(Loaded::Openrustbot(Event::OpenLink(remote.id, Some(state)))))
        });
    }

    pub(crate) fn openrustbot_open_link_event(&mut self, remote: String, state: Option<OpenLink>) {
        let now_linked = matches!(state, Some(OpenLink::Linked(_))) && open_link(&remote) == Some(OpenLink::Linking);
        if let Some(OpenLink::Failed(why)) = &state {
            eprintln!("openrustbot-desktop: the open server was not linked to openrustbot.com: {why}");
        }
        set_open_link(&remote, state);
        // The account's list now has it.
        if now_linked && !self.settings.openrustbot.busy {
            self.openrustbot_load_servers();
        }
    }

    pub(crate) fn openrustbot_here_event(&mut self, result: Result<Option<String>, String>) {
        let now = match result {
            Ok(Some(id)) => Here::Linked(id),
            Ok(None) => Here::Unknown,
            Err(why) => {
                eprintln!("openrustbot-desktop: this computer's server was not linked to openrustbot.com: {why}");
                Here::Failed(why)
            }
        };
        *HERE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = now;
        // The account's list now shows this computer's server, or shows it as this computer.
        if openrustbot::saved().signed_in().is_some() && self.settings.openrustbot.servers.is_some() && !self.settings.openrustbot.busy {
            self.openrustbot_load_servers();
        }
    }
}

/// Links the server `api` reaches to `account` unless it is linked already; its id at the account when that is
/// openrustbot.com's.
async fn link_here(api: &Api, account: &Account) -> Result<Option<String>, String> {
    let status = api.link_status().await.map_err(|e| format!("{e:#}"))?;
    if status.linked {
        return Ok(status.server.filter(|_| ours(account, status.service.as_deref())));
    }
    let code = account.install_code(&servers::device_name()).await.map_err(|e| openrustbot::failed_text(&e))?;
    let status = api.link(account.base(), &code).await.map_err(|e| format!("{e:#}"))?;
    Ok(status.server)
}

/// Whether a server linked to `service` is on `account`.
fn ours(account: &Account, service: Option<&str>) -> bool {
    service.map(|s| s.trim_end_matches('/')) == Some(account.base())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earlier_apps_servers_are_told_by_their_ids() {
        assert!(earlier_app("3f2b8c1e-9a4d-4e6f-8b7a-1c2d3e4f5a6b"), "a UUIDv4");
        assert!(!earlier_app("01938e4a-7b2c-7d3e-9f40-112233445566"), "a UUIDv7");
        assert!(!earlier_app("account-test-server"), "an id this app cannot read is not taken for the earlier app's");
    }
}
