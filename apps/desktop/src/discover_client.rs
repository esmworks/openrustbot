//! The OAuth app an account signs in through, for a service that takes only apps registered with it (Google's
//! services). The first app given serves every later account of the provider; an account of another organisation
//! may need that organisation's own app, so a further account can pick another app or bring a new one, and an
//! account's page can put another app in place of its own.

use protocol::{CatalogConnection, Connection, ConnectionAuth, ConnectionStatus, Connections};
use rune::tok::type_;
use rune::{El, TextEdit, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::discover_apps::block;
use crate::panels::{self, Loaded};
use crate::text::t;

/// Which app a further account of a service signs in through.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum AppChoice {
    /// The first app the person gave the provider.
    #[default]
    First,
    /// The app of this account, by its id.
    Of(String),
    /// One the person gives now.
    New,
}

/// One app the person gave: the first account that signs in through it, and the names of all that do.
#[derive(Debug, PartialEq)]
pub(crate) struct OwnApp {
    pub(crate) from: String,
    pub(crate) names: Vec<String>,
}

fn same_provider(list: &Connections, e: &CatalogConnection, c: &Connection) -> bool {
    let family = |id: &str| list.catalog.iter().find(|x| x.id == id).and_then(|x| x.family.as_deref());
    c.catalog.as_deref() == Some(e.id.as_str()) || e.family.is_some() && c.catalog.as_deref().and_then(family) == e.family.as_deref()
}

/// Whether an app the person gave for the service, or for another service of its provider, is there to sign in with.
pub(crate) fn app_lent(list: &Connections, e: &CatalogConnection) -> bool {
    list.connections.iter().any(|c| c.own_client && same_provider(list, e, c))
}

/// The apps the person gave the service's provider, the first given first.
pub(crate) fn apps(list: &Connections, e: &CatalogConnection) -> Vec<OwnApp> {
    let mut out: Vec<(String, OwnApp)> = Vec::new();
    for c in list.connections.iter().filter(|c| same_provider(list, e, c)) {
        let Some(id) = c.client_id.as_deref() else { continue };
        match out.iter_mut().find(|(was, _)| was == id) {
            Some((_, app)) => app.names.push(c.name.clone()),
            None => out.push((id.to_owned(), OwnApp { from: c.id.clone(), names: vec![c.name.clone()] })),
        }
    }
    out.into_iter().map(|(_, app)| app).collect()
}

/// Whether the app chosen for a further account signs in only with a code.
pub(crate) fn chosen_by_code(s: &Host, list: &Connections, e: &CatalogConnection) -> bool {
    let from = match &s.discover.apps.app {
        AppChoice::New => return e.by_code,
        AppChoice::Of(id) => Some(id.clone()),
        AppChoice::First => apps(list, e).into_iter().next().map(|a| a.from),
    };
    list.connections.iter().any(|c| Some(&c.id) == from.as_ref() && c.by_code == protocol::ByCode::Only)
}

/// Whether the service's page asks for an app's client id and secret.
pub(crate) fn asks_client(s: &Host, list: &Connections, e: &CatalogConnection) -> bool {
    e.needs_client && (!app_lent(list, e) || s.discover.apps.app == AppChoice::New)
}

/// The account whose app a further account signs in through, when the person picked one other than the first.
pub(crate) fn same_app_as(s: &Host, list: &Connections, e: &CatalogConnection) -> Option<String> {
    let AppChoice::Of(id) = &s.discover.apps.app else { return None };
    (e.needs_client && apps(list, e).iter().any(|a| &a.from == id)).then(|| id.clone())
}

/// The address the service sends the browser back to, which the person gives the app they make: the server's usual
/// one, or the one this service takes instead.
pub(crate) fn redirect(p: &Pal, list: &Connections, entry: Option<&CatalogConnection>) -> Vec<El> {
    let url = entry.and_then(|e| e.redirect_url.as_ref()).unwrap_or(&list.redirect_url);
    vec![
        text(t!("discover_redirect")).font(type_::LABEL).color(p.muted),
        el().key("redirect").w_full().px(10.0).py(8.0).radius(6.0).fill(p.layer2).border(1.0, p.border_muted).child(text(url.clone()).color(p.text).selectable(true).wrap()),
    ]
}

/// The way from nothing to a sign-in with a code: the app the person makes at the service, step by step, and the fields
/// for what they copy from it. The secret is asked for last, as only the sign-in in the browser needs it.
pub(crate) fn guide(s: &Host, p: &Pal, list: &Connections, e: &CatalogConnection) -> Vec<El> {
    let a = &s.discover.apps;
    let step = |n: usize, words: String| text(format!("{n}. {words}")).color(p.text).wrap();
    let mut out = vec![step(1, t!("connect_code_step_app", name = e.name))];
    if let Some(help) = e.client_help.clone() {
        out.push(row().key("guide-open").child(button(p, "guide-open-page", &t!("connect_code_step_open", name = e.name), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            if let Err(e) = crate::connect::open_in_browser(&help) {
                s.say(format!("{e:#}"), None);
            }
        })));
    }
    out.push(step(2, t!("connect_code_step_fields").to_owned()));
    out.extend(redirect(p, list, Some(e)));
    out.push(step(3, t!("connect_code_step_device").to_owned()));
    out.push(panels::field(p, "service-client-id", t!("discover_client_id"), &a.client_id, false, |s| &mut s.discover.apps.client_id));
    out.push(panels::field(p, "service-client-secret", t!("discover_client_secret_optional"), &a.client_secret, false, |s| &mut s.discover.apps.client_secret));
    let near = crate::routine_settings::local_only(e.redirect_url.as_deref().unwrap_or(&list.redirect_url));
    let secret = if near { t!("connect_code_secret_local") } else { t!("connect_code_secret") };
    out.push(text(secret).font(type_::LABEL).color(p.muted).wrap());
    if e.id == "github" {
        out.push(text(t!("connect_code_repositories")).font(type_::LABEL).color(p.muted).wrap());
    }
    out
}

/// The choice of app on a service's page, for a further account of a service whose provider has an app already.
pub(crate) fn pick(s: &Host, p: &Pal, list: &Connections, e: &CatalogConnection) -> Vec<El> {
    if !e.needs_client || !app_lent(list, e) {
        return Vec::new();
    }
    let apps = apps(list, e);
    let chosen = &s.discover.apps.app;
    let mut chips = row().key("app-pick").w_full().gap(8.0).flex_wrap();
    for (i, a) in apps.iter().enumerate() {
        let on = match chosen {
            AppChoice::First => i == 0,
            AppChoice::Of(id) => *id == a.from,
            AppChoice::New => false,
        };
        let pick = if i == 0 { AppChoice::First } else { AppChoice::Of(a.from.clone()) };
        chips = chips.child(panels::choice(p, &format!("app-pick-{}", a.from), &a.names.join(", "), on).on_press(move |s: &mut Host| s.discover.apps.app = pick.clone()));
    }
    chips = chips.child(panels::choice(p, "app-pick-new", t!("discover_app_new"), *chosen == AppChoice::New).on_press(|s: &mut Host| s.discover.apps.app = AppChoice::New));
    let mut out = vec![text(t!("discover_app_pick")).font(type_::LABEL).color(p.muted), chips];
    if *chosen != AppChoice::New {
        out.push(text(t!("discover_app_lent")).font(type_::LABEL).color(p.muted).wrap());
    }
    out
}

/// The app block of an account's page: which app it signs in through, and the fields to give it another.
pub(crate) fn manage(s: &Host, p: &Pal, list: &Connections, entry: Option<&CatalogConnection>, c: &Connection) -> Option<El> {
    let needs = entry.is_some_and(|e| e.needs_client);
    if c.auth != ConnectionAuth::Oauth || !(c.own_client || needs || c.status != ConnectionStatus::Connected) {
        return None;
    }
    let a = &s.discover.apps;
    let open = a.app_change.as_deref() == Some(c.id.as_str());
    let now = match &c.client_id {
        Some(id) => t!("discover_app_uses", id = id),
        None => t!("discover_app_none").to_owned(),
    };
    let mut body = vec![text(now).color(p.muted).wrap()];
    if !open {
        let id = c.id.clone();
        let words = if c.own_client { t!("discover_app_change") } else { t!("discover_own_app") };
        body.push(row().key("app-change-row").child(button(p, "app-change", words, Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_app_change(&id))));
        return Some(block(p, "manage-app", t!("discover_app_title"), body));
    }
    body.extend(redirect(p, list, entry));
    body.push(panels::field(p, "app-client-id", t!("discover_client_id"), &a.client_id, false, |s| &mut s.discover.apps.client_id));
    let secret_label = if secret_needed(entry) { t!("discover_client_secret") } else { t!("discover_client_secret_optional") };
    body.push(panels::field(p, "app-client-secret", secret_label, &a.client_secret, false, |s| &mut s.discover.apps.client_secret));
    body.push(text(t!("discover_app_change_hint")).font(type_::LABEL).color(p.muted).wrap());
    if let Some(help) = entry.and_then(|e| e.client_help.clone()) {
        body.push(row().key("app-help").child(button(p, "app-help-link", t!("discover_client_where"), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
            if let Err(e) = crate::connect::open_in_browser(&help) {
                s.say(format!("{e:#}"), None);
            }
        })));
    }
    let id = c.id.clone();
    let busy = s.discover.busy.is_some();
    body.push(
        row()
            .key("app-change-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "app-change-cancel", t!("discover_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.discover.apps.app_change = None))
            .child(button(p, "app-change-save", t!("discover_app_save"), Variant::Submit, None, !busy).on_press(move |s: &mut Host| s.change_app(id.clone()))),
    );
    Some(block(p, "manage-app", t!("discover_app_title"), body))
}

/// Whether the service refuses a sign-in through an app given without its secret; it would say so only after the
/// person signed in.
fn secret_needed(entry: Option<&CatalogConnection>) -> bool {
    entry.is_some_and(|e| e.needs_client && !e.secret_optional && !e.by_code)
}

impl Host {
    fn open_app_change(&mut self, id: &str) {
        let now = self.settings.connect.list.as_ref().and_then(|l| l.connections.iter().find(|c| c.id == id)).and_then(|c| c.client_id.clone());
        let a = &mut self.discover.apps;
        a.client_id = TextEdit::new(now.as_deref().unwrap_or(""));
        a.client_secret = TextEdit::new("").secure();
        a.app_change = Some(id.to_owned());
    }

    /// Gives the account the app written in the fields, then opens its sign-in through that app.
    fn change_app(&mut self, id: String) {
        let a = &self.discover.apps;
        let client_id = a.client_id.text.trim().to_owned();
        if client_id.is_empty() {
            self.say(t!("discover_needs_client", name = t!("discover_app_title")), None);
            return;
        }
        if self.discover.busy.is_some() {
            return;
        }
        let secret = Some(a.client_secret.text.trim().to_owned()).filter(|s| !s.is_empty());
        let list = self.settings.connect.list.as_ref();
        let c = list.and_then(|l| l.connections.iter().find(|c| c.id == id));
        let entry = c.and_then(|c| c.catalog.as_deref()).and_then(|cat| list.and_then(|l| l.catalog.iter().find(|e| e.id == cat)));
        // The secret kept stays only with the same client id.
        let same_app = c.and_then(|c| c.client_id.as_deref()) == Some(client_id.as_str());
        if secret.is_none() && !same_app && secret_needed(entry) {
            let name = entry.map(|e| e.name.clone()).unwrap_or_default();
            self.say(t!("discover_needs_secret", name = name), None);
            return;
        }
        self.discover.busy = Some(id.clone());
        let api = self.api.clone();
        self.job(async move {
            let change = protocol::EditConnection { client_id: Some(client_id.clone()), client_secret: secret, ..Default::default() };
            let only_code = match api.edit_connection(&id, &change).await {
                // A server from before apps could be changed answers as if it took it; signing in would use the old app.
                Ok(c) if c.client_id.as_deref() != Some(client_id.as_str()) => {
                    return Ok(Loaded::DiscoverFailed(t!("discover_connect_failed", error = "the server did not take the new app; it needs an update")));
                }
                Ok(c) => c.by_code == protocol::ByCode::Only,
                Err(e) => return Ok(Loaded::DiscoverFailed(t!("discover_connect_failed", error = format!("{e:#}")))),
            };
            let words = if only_code {
                None
            } else {
                Some(match api.connection_sign_in(&id).await {
                    Ok(url) => match crate::connect::open_in_browser(&url.url) {
                        Ok(()) => t!("discover_waiting_sign_in").to_owned(),
                        Err(e) => t!("discover_connect_failed", error = format!("{e:#}")),
                    },
                    Err(e) => t!("discover_connect_failed", error = format!("{e:#}")),
                })
            };
            match api.connections().await {
                Ok(list) => Ok(Loaded::AppConnected(list, id, words)),
                Err(e) => Ok(Loaded::DiscoverFailed(t!("discover_connect_failed", error = format!("{e:#}")))),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, family: Option<&str>) -> CatalogConnection {
        CatalogConnection { id: id.into(), name: id.into(), needs_client: true, family: family.map(Into::into), ..Default::default() }
    }

    fn account(id: &str, catalog: &str, client: Option<&str>) -> Connection {
        Connection {
            id: id.into(),
            name: id.into(),
            catalog: Some(catalog.into()),
            own_client: client.is_some(),
            client_id: client.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn the_apps_of_a_provider_are_told_apart_by_their_client_id_the_first_given_first() {
        let list = Connections {
            catalog: vec![entry("gmail", Some("google")), entry("google-drive", Some("google")), entry("github", None)],
            connections: vec![
                account("work", "gmail", Some("a.apps")),
                account("drive", "google-drive", Some("a.apps")),
                account("home", "gmail", Some("b.apps")),
                account("code", "github", Some("c.apps")),
            ],
            ..Default::default()
        };
        let got = apps(&list, &list.catalog[0]);
        assert_eq!(
            got,
            [OwnApp { from: "work".into(), names: vec!["work".into(), "drive".into()] }, OwnApp { from: "home".into(), names: vec!["home".into()] }]
        );
        assert!(app_lent(&list, &list.catalog[1]), "another service of the provider lends its app");
        assert_eq!(apps(&list, &list.catalog[2]).len(), 1, "another provider's apps are not offered");
    }
}
