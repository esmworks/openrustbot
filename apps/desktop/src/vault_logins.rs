//! Settings › Kasa's website sign-ins: the logins bots sign in with, typed by the server into the site's own page. A
//! password and an authenticator secret are typed here once and go to the server; nothing shows them again.

use crate::panels::{self, Loaded};
use crate::botpage::round;
use crate::settings::{card, empty, item};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::Host;
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Logins {
    pub list: Option<protocol::VaultLogins>,
    pub form: bool,
    /// The login being changed: its site and username stay, the rest is given anew or kept.
    pub editing: Option<protocol::VaultLogin>,
    pub site: TextEdit,
    pub username: TextEdit,
    pub password: TextEdit,
    pub totp: TextEdit,
    pub note: TextEdit,
    pub remove_totp: bool,
    /// What the list is narrowed to: a part of the site or the account.
    pub query: TextEdit,
    /// The import from a passwords file, while its panel is open.
    pub import: Option<crate::vault_import::Import>,
}

fn opt(t: &TextEdit) -> Option<String> {
    Some(t.text.trim().to_owned()).filter(|v| !v.is_empty())
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect.logins;
    let Some(list) = &f.list else { return vec![] };
    let find = f.query.text.trim().to_lowercase();
    let shown: Vec<&protocol::VaultLogin> =
        list.logins.iter().filter(|l| find.is_empty() || l.site.to_lowercase().contains(&find) || l.username.to_lowercase().contains(&find)).collect();
    let adding = f.form && f.editing.is_none() && !s.settings.connect.access.for_server;
    let mut rows: Vec<El> = shown
        .iter()
        .map(|l| match &f.editing {
            Some(e) if f.form && e.id == l.id => el().key(format!("login-{}", l.id)).w_full().child(form(s, p)),
            _ => row_of(s, p, l),
        })
        .collect();
    if rows.is_empty() {
        let words = if find.is_empty() { t!("logins_none") } else { t!("logins_no_match") };
        rows.push(empty(p, "logins-none", words));
    }
    let tools = row()
        .key("logins-tools")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(crate::discover::search(p, "logins-search", &f.query, t!("logins_search"), |s| &mut s.settings.connect.logins.query))
        .child(round(p, "logins-import-open", &shell::FILE_UP, t!("logins_import_open")).on_press(|s: &mut Host| {
            if s.settings.connect.logins.import.is_none() {
                s.settings.connect.logins.import = Some(Default::default());
            }
        }))
        .child(button(p, "login-add-open", t!("logins_add"), Variant::Neutral, None, !adding).on_press(|s: &mut Host| open_form(s, None)));
    let mut head = col()
        .key("logins")
        .w_full()
        .gap(6.0)
        .child(text(t!("logins_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(t!("logins_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap())
        .child(el().key("logins-tools-gap").h(4.0))
        .child(tools);
    head = head.children(crate::vault_import::view(s, p));
    if adding {
        head = head.child(card(p, "login-new", None, None, vec![form(s, p)]));
    }
    vec![head.child(card(p, "logins-list", None, None, rows))]
}

/// A sign-in in the list: the site's first letter, the site, and under it the account, whether an authenticator is
/// kept, when a bot last used it and the note.
fn row_of(s: &Host, p: &Pal, l: &protocol::VaultLogin) -> El {
    let mut hint = if l.username.is_empty() { t!("logins_no_username").to_owned() } else { l.username.clone() };
    if l.has_totp {
        hint.push_str(&format!(" · {}", t!("logins_has_totp")));
    }
    if let Some(at) = l.last_used_at {
        hint.push_str(&format!(" · {}", t!("logins_last_used", when = crate::shell::day_label(at, s.now_ms))));
    }
    if let Some(n) = &l.note {
        hint.push_str(&format!(" · {n}"));
    }
    let (id, site, chosen) = (l.id.clone(), l.site.clone(), l.clone());
    let letter = l.site.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    let lead = el()
        .key("letter")
        .w(36.0)
        .h(36.0)
        .radius(10.0)
        .border(1.0, p.border)
        .fill(p.layer2)
        .center()
        .child(text(letter).font(TextStyle::new(14.0, 600.0)).color(p.muted));
    let controls = vec![
        round(p, &format!("login-edit-{}", l.id), &shell::PENCIL, t!("logins_edit")).on_press(move |s: &mut Host| open_form(s, Some(chosen.clone()))),
        round(p, &format!("login-del-{}", l.id), &shell::TRASH, t!("logins_remove")).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("logins_remove_title").into(),
                words: t!("logins_remove_words", site = site),
                yes: t!("logins_remove"),
                then: YesFor::DeleteVaultLogin(id.clone()),
            });
        }),
    ];
    item(p, &format!("login-{}", l.id), Some(lead), l.site.clone(), Some(hint), controls)
}

/// The form for a new sign-in, or for the one being changed, in place of its row.
pub(crate) fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect.logins;
    let mut form = col().key("login-form").w_full().px(16.0).py(16.0).gap(8.0);
    match &f.editing {
        Some(l) => form = form.child(item(p, "login-editing", None, l.site.clone(), Some(l.username.clone()), vec![])),
        None => {
            form = form
                .child(panels::field(p, "login-site", t!("logins_site"), &f.site, false, |s| &mut s.settings.connect.logins.site))
                .child(panels::field(p, "login-username", t!("logins_username"), &f.username, false, |s| &mut s.settings.connect.logins.username));
        }
    }
    let password = if f.editing.is_some() { t!("logins_password_keep") } else { t!("logins_password") };
    form = form
        .child(panels::field(p, "login-password", password, &f.password, false, |s| &mut s.settings.connect.logins.password))
        .child(panels::field(p, "login-totp", t!("logins_totp"), &f.totp, false, |s| &mut s.settings.connect.logins.totp));
    if f.editing.as_ref().is_some_and(|l| l.has_totp) {
        let on = f.remove_totp;
        form = form.child(
            row().key("login-totp-remove").gap(8.0).child(
                button(p, "login-totp-remove-btn", t!("logins_remove_totp"), if on { Variant::Neutral } else { Variant::Ghost }, None, true)
                    .on_press(|s: &mut Host| s.settings.connect.logins.remove_totp = !s.settings.connect.logins.remove_totp),
            ),
        );
    }
    form.child(panels::field(p, "login-note", t!("logins_note"), &f.note, false, |s| &mut s.settings.connect.logins.note)).child(
        row()
            .key("login-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "login-actions-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| {
                let f = &mut s.settings.connect.logins;
                f.form = false;
                f.editing = None;
            }))
            .child(button(p, "login-actions-save", t!("connect_save"), Variant::Submit, None, true).on_press(Host::save_vault_login)),
    )
}

pub(crate) fn open_form(s: &mut Host, editing: Option<protocol::VaultLogin>) {
    let f = &mut s.settings.connect.logins;
    f.form = true;
    f.remove_totp = false;
    f.site = TextEdit::new("");
    f.username = TextEdit::new("");
    f.note = TextEdit::new(editing.as_ref().and_then(|l| l.note.clone()).unwrap_or_default());
    f.password = TextEdit::new("").secure();
    f.totp = TextEdit::new("").secure();
    f.editing = editing;
    s.settings.connect.access.for_server = false;
}

impl Host {
    pub(crate) fn load_vault_logins(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::VaultLogins(api.vault_logins().await?)) });
    }

    fn save_vault_login(&mut self) {
        let f = &mut self.settings.connect.logins;
        let (site, username) = match &f.editing {
            Some(l) => (l.site.clone(), l.username.clone()),
            None => (f.site.text.trim().to_owned(), f.username.text.trim().to_owned()),
        };
        let new = protocol::NewVaultLogin {
            site,
            username,
            password: Some(f.password.text.clone()).filter(|p| !p.is_empty()),
            totp: opt(&f.totp),
            remove_totp: f.remove_totp,
            note: opt(&f.note),
        };
        if self.settings.connect.access.for_server {
            return self.save_server_login(new);
        }
        let api = self.api.clone();
        self.job(async move {
            api.new_vault_login(&new).await?;
            Ok(Loaded::VaultLoginSaved(api.vault_logins().await?))
        });
    }

    pub(crate) fn delete_vault_login(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_login(&id).await?;
            Ok(Loaded::VaultLogins(api.vault_logins().await?))
        });
    }

    /// The list after a login was kept: the form closes and what was typed is dropped.
    pub(crate) fn vault_login_saved(&mut self, list: protocol::VaultLogins) {
        let f = &mut self.settings.connect.logins;
        f.list = Some(list);
        f.form = false;
        f.editing = None;
        f.password = TextEdit::new("").secure();
        f.totp = TextEdit::new("").secure();
    }
}
