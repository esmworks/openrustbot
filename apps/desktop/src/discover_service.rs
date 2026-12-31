//! A catalog service's page (Keşfet › Bağlantılar › Gmail), its accounts, and the page that adds an account to it.
//!
//! Every account is a connection of its own, signed in on its own, so one service can hold the person's work and
//! personal accounts side by side. The service's page is where they live: each one's state, and the way to sign it
//! in, open it and remove it, with one button under the list to add another. A service with no account yet shows the form to connect in its
//! place. Adding a further account is a page of its own, read from top to bottom: its name, what the service needs,
//! and the button that adds it at the end, so nothing of the accounts already made is mixed into the form.

use protocol::{CatalogConnection, Connection, ConnectionAuth, ConnectionStatus, Connections};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::discover::back;
use crate::Host;
use crate::discover_apps::{View, block, category_name, logo, opt, status_line, status_name};
use crate::panels::{self, Loaded};
use crate::text::t;
use crate::ui::{Ask, NameFor, YesFor};

fn accounts_of<'a>(list: &'a Connections, e: &CatalogConnection) -> Vec<&'a Connection> {
    list.connections.iter().filter(|c| c.catalog.as_deref() == Some(e.id.as_str())).collect()
}

fn link(p: &Pal, key: &str, words: &str, url: &str) -> El {
    let url = url.to_owned();
    button(p, key, words, Variant::Ghost, None, true).on_press(move |s: &mut Host| {
        if let Err(e) = crate::connect::open_in_browser(&url) {
            s.say(format!("{e:#}"), None);
        }
    })
}

/// A page's head: the service's logo, a title and the line under it.
fn head(p: &Pal, e: &CatalogConnection, title: &str, under: &str) -> El {
    row()
        .key("service-head")
        .w_full()
        .gap(16.0)
        .center_y()
        .child(logo(p, Some(&e.id), &e.name, 64.0))
        .child(
            col()
                .key("service-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title.to_owned()).font(TextStyle::new(24.0, 600.0)).color(p.text).truncate())
                .child(text(under.to_owned()).color(p.muted).wrap()),
        )
}

/// The service's page: its accounts, or the form to connect the first one.
pub(crate) fn service(s: &Host, p: &Pal, list: &Connections, e: &CatalogConnection) -> Vec<El> {
    let accounts = accounts_of(list, e);
    let mut out = vec![back(p, "apps-back", t!("discover_back_to_apps"), |s: &mut Host| s.discover.apps.view = View::Browse), head(p, e, &e.name, category_name(&e.category))];
    if !e.description.is_empty() {
        out.push(text(e.description.clone()).color(p.text).wrap());
    }
    if accounts.is_empty() {
        let mut body = form(s, p, list, e, false);
        body.push(actions(s, p, e, false));
        out.push(block(p, "service-how", t!("discover_how"), body));
    } else {
        out.push(accounts_block(p, e, &accounts));
    }
    out.extend(crate::connect_starter::block(s, p, e, &accounts));
    if !e.asks.is_empty() {
        let asks = e.asks.iter().enumerate().map(|(i, q)| text(format!("“{q}”")).key(format!("ask-{i}")).color(p.muted).wrap()).collect();
        out.push(block(p, "service-asks", t!("discover_asks"), asks));
    }
    out.push(panels::faint(p, t!("discover_trust_note")));
    out
}

/// The page that adds one more account to a service.
pub(crate) fn add_account(s: &Host, p: &Pal, list: &Connections, e: &CatalogConnection) -> Vec<El> {
    let id = e.id.clone();
    let mut body = form(s, p, list, e, true);
    body.push(actions(s, p, e, true));
    vec![
        back(p, "service-back", &e.name, move |s: &mut Host| s.discover.apps.view = View::Service(id.clone())),
        head(p, e, &t!("discover_add_account_title", name = e.name), &t!("discover_add_account_sub", name = e.name)),
        // The page's title says what the form is for; the form needs no title of its own.
        col().key("service-add").w_full().px(20.0).py(18.0).gap(10.0).radius(16.0).border(1.0, p.border_muted).children(body),
    ]
}

type Typed = fn(&mut Host) -> &mut TextEdit;
/// Where what is typed in each of a service's own fields is kept, and in each of its secret ones.
const FIELDS: [(Typed, Typed); protocol::CATALOG_FIELDS_MAX] = [
    (|s| &mut s.discover.apps.wanted_fields[0], |s| &mut s.discover.apps.wanted_secrets[0]),
    (|s| &mut s.discover.apps.wanted_fields[1], |s| &mut s.discover.apps.wanted_secrets[1]),
    (|s| &mut s.discover.apps.wanted_fields[2], |s| &mut s.discover.apps.wanted_secrets[2]),
];

/// The service's own fields, each with what is typed in it.
fn typed<'a>(s: &'a Host, e: &'a CatalogConnection) -> impl Iterator<Item = (&'a protocol::CatalogField, &'a TextEdit)> {
    let a = &s.discover.apps;
    e.fields.iter().zip(a.wanted_fields.iter().zip(&a.wanted_secrets)).map(|(f, (plain, secret))| (f, if f.secret { secret } else { plain }))
}

/// What was typed in a service's own field, when anything was. A password goes as it was typed: a space at its end is
/// part of it.
fn given(f: &protocol::CatalogField, edit: &TextEdit) -> Option<String> {
    let trimmed = opt(edit)?;
    Some(if f.secret { edit.text.to_string() } else { trimmed })
}

/// The fields a new account of `e` needs, in the order they are filled.
fn form(s: &Host, p: &Pal, list: &Connections, e: &CatalogConnection, further: bool) -> Vec<El> {
    let a = &s.discover.apps;
    let asks_client = crate::discover_client::asks_client(s, list, e);
    let mut body = Vec::new();
    // A further account is named so the bots, which see the connection's name with its tools, tell the two apart.
    if further {
        body.push(panels::field(p, "service-account-name", t!("discover_account_name"), &a.name, false, |s| &mut s.discover.apps.name));
        body.push(text(t!("discover_account_name_hint", name = e.name)).font(type_::LABEL).color(p.muted).wrap());
    }
    if e.auth == ConnectionAuth::Token {
        for ((f, edit), (plain, secret)) in typed(s, e).zip(FIELDS) {
            body.push(panels::field(p, &format!("service-field-{}", f.name), &f.label, edit, false, if f.secret { secret } else { plain }));
        }
        body.push(panels::field(p, "service-token", t!("discover_token"), &a.token, false, |s| &mut s.discover.apps.token));
        if let Some(h) = &e.header {
            body.push(panels::field(p, "service-header", &h.label, &a.wanted_header, false, |s| &mut s.discover.apps.wanted_header));
        }
        if let Some(help) = &e.token_help {
            body.push(row().key("token-help").child(link(p, "service-token-help", &t!("discover_token_help", name = e.name), help)));
        }
    }
    body.extend(crate::discover_client::pick(s, p, list, e));
    if asks_client && e.by_code {
        body.extend(crate::discover_client::guide(s, p, list, e));
    } else if asks_client {
        body.extend(crate::discover_client::redirect(p, list, Some(e)));
        body.push(panels::field(p, "service-client-id", t!("discover_client_id"), &a.client_id, false, |s| &mut s.discover.apps.client_id));
        body.push(panels::field(
            p,
            "service-client-secret",
            if e.secret_optional { t!("discover_client_secret_optional") } else { t!("discover_client_secret") },
            &a.client_secret,
            false,
            |s| &mut s.discover.apps.client_secret,
        ));
        if let Some(help) = &e.client_help {
            body.push(row().key("client-help").child(link(p, "service-client-help", t!("discover_client_where"), help)));
        }
    }
    let how = match e.auth {
        ConnectionAuth::None => t!("discover_how_none").to_owned(),
        ConnectionAuth::Token => t!("discover_how_token", name = e.name),
        _ if asks_client && e.by_code => return body,
        _ if !asks_client && crate::discover_client::chosen_by_code(s, list, e) => t!("connect_code_how", name = e.name),
        _ if asks_client => t!("discover_how_client", name = e.name),
        _ => t!("discover_how_oauth", name = e.name),
    };
    body.push(text(how).font(type_::LABEL).color(p.muted).wrap());
    body
}

/// The form's buttons, at its end where the last field was filled.
fn actions(s: &Host, p: &Pal, e: &CatalogConnection, further: bool) -> El {
    let busy = s.discover.busy.as_deref() == Some(e.id.as_str());
    let label = if busy {
        t!("discover_connecting")
    } else if e.auth == ConnectionAuth::Oauth {
        t!("discover_connect_sign_in")
    } else {
        t!("discover_connect")
    };
    let id = e.id.clone();
    let connect = button(p, "service-connect", label, Variant::Submit, None, s.discover.busy.is_none()).on_press(move |s: &mut Host| s.connect_service(&id));
    let mut out = row().key("service-actions").w_full().gap(8.0).pt(4.0).child(spacer());
    if further {
        let id = e.id.clone();
        out = out.child(button(p, "service-cancel", t!("discover_cancel"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.discover.apps.view = View::Service(id.clone())));
    }
    out.child(connect)
}

/// The accounts block of a service's page: each account's state, and the way to sign it in, open it and remove it.
fn accounts_block(p: &Pal, e: &CatalogConnection, accounts: &[&Connection]) -> El {
    let mut rows = Vec::new();
    for a in accounts {
        let ok = a.status == ConnectionStatus::Connected;
        let mut line = row().key(format!("account-{}", a.id)).w_full().gap(8.0).center_y().child(
            col()
                .key("account-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(a.name.clone()).font(TextStyle::new(15.0, 500.0)).color(p.text).truncate())
                .child(status_line(p, status_name(a).to_owned(), ok)),
        );
        if !ok && a.auth == ConnectionAuth::Oauth {
            let id = a.id.clone();
            line = line.child(button(p, &format!("account-sign-in-{}", a.id), t!("discover_sign_in"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.connection_sign_in(id.clone())));
        }
        let (gone, named) = (a.id.clone(), a.name.clone());
        line = line.child(button(p, &format!("account-remove-{}", a.id), t!("discover_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
            s.ask_remove_connection(gone.clone(), &named);
        }));
        let open = a.id.clone();
        line = line.child(button(p, &format!("account-open-{}", a.id), t!("discover_manage"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            s.discover.apps.app_change = None;
            s.discover.apps.view = View::Manage(open.clone());
        }));
        rows.push(line);
    }
    let service = e.id.clone();
    rows.push(
        row()
            .key("accounts-add-row")
            .pt(4.0)
            .child(button(p, "accounts-add", t!("discover_add_account"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_add_account(&service))),
    );
    block(p, "service-accounts", t!("discover_accounts"), rows)
}

/// The page to show once `gone` is removed while its page is open: its service's page, which lists the accounts
/// left and offers to connect again, or the list for a server added by its address.
fn after_removal(list: &Connections, gone: &str) -> View {
    let catalog = list.connections.iter().find(|c| c.id == gone).and_then(|c| c.catalog.clone());
    match catalog.filter(|id| list.catalog.iter().any(|e| &e.id == id)) {
        Some(id) => View::Service(id),
        None => View::Browse,
    }
}

impl Host {
    /// Opens a catalog service's page, from the list or from a ready-made bot that works best with it.
    pub(crate) fn open_service(&mut self, id: &str) {
        self.clear_app_form();
        self.discover.apps.view = View::Service(id.to_owned());
    }

    /// Opens the page that adds another account to a service.
    pub(crate) fn open_add_account(&mut self, id: &str) {
        self.clear_app_form();
        self.discover.apps.view = View::AddAccount(id.to_owned());
    }

    fn connect_service(&mut self, id: &str) {
        let Some(list) = &self.settings.connect.list else { return };
        let Some(e) = list.catalog.iter().find(|e| e.id == id) else { return };
        let a = &self.discover.apps;
        let asks_client = crate::discover_client::asks_client(self, list, e);
        let same_app_as = crate::discover_client::same_app_as(self, list, e).filter(|_| !asks_client);
        let further = list.connections.iter().any(|c| c.catalog.as_deref() == Some(e.id.as_str()));
        let new = protocol::NewConnection {
            catalog: Some(e.id.clone()),
            name: opt(&a.name).filter(|_| further),
            token: opt(&a.token).filter(|_| e.auth == ConnectionAuth::Token),
            // Left empty, the server says which value is missing.
            headers: (e.header.iter().filter_map(|h| Some((&h.name, opt(&a.wanted_header)?))))
                .chain(typed(self, e).filter_map(|(f, edit)| Some((&f.name, given(f, edit)?))))
                .map(|(name, value)| protocol::RequestHeader { name: name.clone(), value })
                .collect(),
            client_id: opt(&a.client_id).filter(|_| asks_client),
            client_secret: opt(&a.client_secret).filter(|_| asks_client),
            same_app_as,
            ..Default::default()
        };
        if further && new.name.is_none() {
            self.say(t!("discover_needs_account_name"), None);
            return;
        }
        if e.auth == ConnectionAuth::Token && new.token.is_none() {
            self.say(t!("discover_needs_token"), None);
            return;
        }
        if asks_client && new.client_id.is_none() {
            self.say(t!("discover_needs_client", name = e.name), None);
            return;
        }
        // Without the secret the service would refuse only after the person signed in.
        if asks_client && !e.secret_optional && !e.by_code && new.client_secret.is_none() {
            self.say(t!("discover_needs_secret", name = e.name), None);
            return;
        }
        self.connect(e.id.clone(), new);
    }

    /// Asks for an account's new name; the bots and the lists know it by it.
    pub(crate) fn ask_rename_connection(&mut self, id: String, name: &str, tx: &mut Tx) {
        self.ask_name(t!("ui_rename"), name, NameFor::RenameConnection(id), tx);
    }

    /// Asks before a connection, one account of a service among them, is removed.
    pub(crate) fn ask_remove_connection(&mut self, id: String, name: &str) {
        self.asking = Some(Ask::Yes {
            title: t!("discover_remove_title").into(),
            words: t!("discover_remove_words", name = name),
            yes: t!("discover_remove"),
            then: YesFor::DeleteConnection(id),
        });
    }

    /// Removes a connection. Its open page gives way at once to its service's page, or to the list, so the removal
    /// does not end on a page about nothing.
    pub(crate) fn delete_connection(&mut self, id: String) {
        if self.discover.apps.view == View::Manage(id.clone())
            && let Some(list) = &self.settings.connect.list
        {
            self.discover.apps.view = after_removal(list, &id);
        }
        let api = self.api.clone();
        self.job(async move {
            api.delete_connection(&id).await?;
            Ok(Loaded::Connections(api.connections().await?))
        });
    }

    /// Gives one account of a service the name the bots and the lists know it by.
    pub(crate) fn rename_connection(&self, id: String, name: String) {
        let api = self.api.clone();
        self.job(async move {
            let change = protocol::EditConnection { name: Some(name), ..Default::default() };
            api.edit_connection(&id, &change).await?;
            Ok(Loaded::Connections(api.connections().await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, catalog: Option<&str>) -> Connection {
        Connection { id: id.into(), name: id.into(), catalog: catalog.map(Into::into), ..Default::default() }
    }

    #[test]
    fn a_password_goes_as_it_was_typed() {
        let field = |secret| protocol::CatalogField { name: "Password".into(), secret, ..Default::default() };
        assert_eq!(given(&field(true), &TextEdit::new(" pass ")).as_deref(), Some(" pass "));
        assert_eq!(given(&field(false), &TextEdit::new(" acme ")).as_deref(), Some("acme"));
        assert_eq!(given(&field(true), &TextEdit::new("  ")), None);
    }

    #[test]
    fn removing_an_open_account_shows_its_service_or_the_list() {
        let list = Connections {
            catalog: vec![CatalogConnection { id: "gmail".into(), ..Default::default() }],
            connections: vec![account("work", Some("gmail")), account("home", Some("gmail")), account("custom", None)],
            ..Default::default()
        };
        assert_eq!(after_removal(&list, "home"), View::Service("gmail".into()));
        assert_eq!(after_removal(&list, "custom"), View::Browse, "a server added by its address has no page of its service");
    }
}
