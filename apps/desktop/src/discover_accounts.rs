//! The accounts of one catalog service, shown on each account's own page: every account is a connection of its own,
//! signed in on its own, so one service can hold the person's work and personal accounts side by side. The list
//! opens the others, renames or removes any of them, and adds one more; without it a service with one account would
//! have no way to a second, since the catalog stops offering a service once it is connected.

use protocol::{CatalogConnection, Connection, ConnectionAuth, ConnectionStatus, Connections};
use rune::{El, TextStyle, Tx, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::discover_apps::{View, address_key, block as panel, status_line, status_name};
use crate::panels::Loaded;
use crate::text::t;
use crate::ui::{Ask, NameFor, YesFor};

/// The connections of `c`'s service at `c`'s address, in the order they were made.
fn siblings<'a>(list: &'a Connections, c: &Connection) -> Vec<&'a Connection> {
    let at = address_key(&c.url);
    list.connections.iter().filter(|x| x.catalog.is_some() && x.catalog == c.catalog && address_key(&x.url) == at).collect()
}

/// The accounts block of `c`'s page; none for a service that needs no account.
pub(crate) fn block(p: &Pal, list: &Connections, e: &CatalogConnection, c: &Connection) -> Option<El> {
    if e.auth == ConnectionAuth::None {
        return None;
    }
    let mut rows = Vec::new();
    for a in siblings(list, c) {
        let current = a.id == c.id;
        let (id, name) = (a.id.clone(), a.name.clone());
        let mut line = row().key(format!("account-{}", a.id)).w_full().gap(12.0).center_y().child(
            col()
                .key("account-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(a.name.clone()).font(TextStyle::new(14.0, if current { 600.0 } else { 400.0 })).color(p.text).truncate())
                .child(status_line(p, status_name(a).to_owned(), a.status == ConnectionStatus::Connected)),
        );
        line = line.child(button(p, &format!("account-rename-{}", a.id), t!("ui_rename"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
            s.ask_name(t!("ui_rename"), &name, NameFor::RenameConnection(id.clone()), tx);
        }));
        let (gone, named) = (a.id.clone(), a.name.clone());
        line = line.child(button(p, &format!("account-remove-{}", a.id), t!("discover_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
            s.ask_remove_connection(gone.clone(), &named);
        }));
        if !current {
            let open = a.id.clone();
            line = line.child(button(p, &format!("account-open-{}", a.id), t!("discover_manage"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                s.discover.apps.view = View::Manage(open.clone());
            }));
        }
        rows.push(line);
    }
    let service = e.id.clone();
    rows.push(
        row()
            .key("accounts-add-row")
            .child(button(p, "accounts-add", t!("discover_add_account"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_service(&service))),
    );
    Some(panel(p, "manage-accounts", t!("discover_accounts"), rows))
}

/// The page to show once `gone` is removed while its page is open: another account of the same service, or the list.
fn after_removal(list: &Connections, gone: &str) -> View {
    let Some(c) = list.connections.iter().find(|c| c.id == gone) else { return View::Browse };
    siblings(list, c).into_iter().find(|x| x.id != gone).map_or(View::Browse, |x| View::Manage(x.id.clone()))
}

impl Host {
    /// Asks before a connection, one account of a service among them, is removed.
    pub(crate) fn ask_remove_connection(&mut self, id: String, name: &str) {
        self.asking = Some(Ask::Yes {
            title: t!("discover_remove_title").into(),
            words: t!("discover_remove_words", name = name),
            yes: t!("discover_remove"),
            then: YesFor::DeleteConnection(id),
        });
    }

    /// Removes a connection. Its open page gives way at once to another account of the service, or to the list, so
    /// the removal does not end on a page about nothing.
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

    fn account(id: &str, catalog: Option<&str>, url: &str) -> Connection {
        Connection { id: id.into(), name: id.into(), catalog: catalog.map(Into::into), url: url.into(), ..Default::default() }
    }

    #[test]
    fn removing_an_open_account_shows_another_of_the_service_or_the_list() {
        let list = Connections {
            connections: vec![account("x1", Some("x"), "https://api.x.com/mcp"), account("x2", Some("x"), "https://api.x.com/mcp"), account("y", Some("y"), "https://y.com")],
            ..Default::default()
        };
        assert_eq!(after_removal(&list, "x2"), View::Manage("x1".into()));
        assert_eq!(after_removal(&list, "x1"), View::Manage("x2".into()));
        assert_eq!(after_removal(&list, "y"), View::Browse, "the last account of a service leaves for the list");
    }

    #[test]
    fn the_accounts_are_those_of_the_same_service_at_the_same_address() {
        let list = Connections {
            connections: vec![
                account("x1", Some("x"), "https://api.x.com/mcp"),
                account("x2", Some("x"), "https://API.x.com/mcp/"),
                account("other", Some("gmail"), "https://gmail.example/mcp"),
                account("custom", None, "https://api.x.com/mcp"),
            ],
            ..Default::default()
        };
        let ids: Vec<&str> = siblings(&list, &list.connections[1]).iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["x1", "x2"]);
        assert!(siblings(&list, &list.connections[3]).is_empty(), "a server added by its address has no accounts list");
    }
}
