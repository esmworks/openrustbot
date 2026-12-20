//! Settings › Kasa's password managers: Bitwarden and Proton Pass connected to the vault, so bots sign in with the
//! logins kept there without each being copied in. What a manager is connected with is typed here once and goes to
//! the server; nothing shows it again.

use crate::Host;
use crate::botpage::round;
use crate::panels::{self, Loaded, choice};
use crate::settings::{card, empty, item};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use protocol::{PasswordManager, PasswordManagerKind, PasswordManagerProblem};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Managers {
    pub list: Option<protocol::PasswordManagerList>,
    pub form: bool,
    pub kind: PasswordManagerKind,
    pub client_id: TextEdit,
    pub client_secret: TextEdit,
    pub password: TextEdit,
    pub token: TextEdit,
    /// The folder (Bitwarden) or vault (Proton Pass).
    pub scope: TextEdit,
    pub server: TextEdit,
    /// Waiting for the server's first read of a manager being connected.
    pub checking: bool,
}

fn name_of(kind: PasswordManagerKind) -> &'static str {
    match kind {
        PasswordManagerKind::Bitwarden => "Bitwarden",
        PasswordManagerKind::ProtonPass => "Proton Pass",
        // A kind a newer server knows: named by what it is, not taken for one of these.
        PasswordManagerKind::Unknown => t!("pm_kind_other"),
    }
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect.managers;
    let Some(list) = &f.list else { return vec![] };
    let mut rows: Vec<El> = list.managers.iter().map(|m| row_of(s, p, m)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "pm-none", t!("pm_none")));
    }
    let head = row()
        .key("pm-head")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("pm-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(t!("pm_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("pm_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(button(p, "pm-add-open", t!("pm_connect"), Variant::Neutral, None, !f.form).on_press(open_form));
    let mut out = col().key("managers").w_full().gap(6.0).child(head);
    if f.form {
        out = out.child(card(p, "pm-new", None, None, vec![form(s, p)]));
    }
    vec![out.child(card(p, "pm-list", None, None, rows))]
}

/// A manager in the list: its name and folder or vault, how many logins the last read found and when, and why that
/// read failed when it did.
fn row_of(s: &Host, p: &Pal, m: &PasswordManager) -> El {
    let title = if m.scope.is_empty() { name_of(m.kind).to_owned() } else { format!("{} · {}", name_of(m.kind), m.scope) };
    let mut hint = vec![t!("pm_count", count = m.count.to_string()).to_string()];
    if let Some(at) = m.read_at {
        hint.push(t!("pm_read_at", when = shell::day_label(at, s.now_ms)).to_string());
    }
    if let Some(server) = &m.server {
        hint.push(server.clone());
    }
    let lead = el().key("lead").w(36.0).h(36.0).center().child(rune::icon(&shell::KEY_ROUND, 18.0).color(p.muted));
    let (again, id, name) = (m.id.clone(), m.id.clone(), name_of(m.kind).to_owned());
    let controls = vec![
        round(p, &format!("pm-refresh-{}", m.id), &shell::ROTATE_CW, t!("pm_refresh")).on_press(move |s: &mut Host| s.refresh_vault_manager(again.clone())),
        round(p, &format!("pm-del-{}", m.id), &shell::TRASH, t!("pm_disconnect")).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("pm_disconnect_title").into(),
                words: t!("pm_disconnect_words", name = name.clone()),
                yes: t!("pm_disconnect"),
                then: YesFor::DeleteVaultManager(id.clone()),
            });
        }),
    ];
    let line = item(p, &format!("pm-{}", m.id), Some(lead), title, Some(hint.join(" · ")), controls);
    let Some(problem) = m.problem else { return line };
    let words = match problem {
        PasswordManagerProblem::Auth => t!("pm_problem_auth"),
        PasswordManagerProblem::Scope => t!("pm_problem_scope"),
        PasswordManagerProblem::NoCli => t!("pm_problem_no_cli"),
        PasswordManagerProblem::Failed | PasswordManagerProblem::Unknown => t!("pm_problem_failed"),
    };
    col().key(format!("pm-{}-wrap", m.id)).w_full().child(line).child(
        el().key("pm-problem").w_full().px(16.0).pb(12.0).child(text(words.to_owned()).font(type_::LABEL).color(p.danger).wrap()),
    )
}

fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect.managers;
    let kinds = row()
        .key("pm-kinds")
        .w_full()
        .gap(8.0)
        .child(choice(p, "pm-kind-bw", "Bitwarden", f.kind == PasswordManagerKind::Bitwarden).on_press(|s: &mut Host| s.settings.connect.managers.kind = PasswordManagerKind::Bitwarden))
        .child(choice(p, "pm-kind-proton", "Proton Pass", f.kind == PasswordManagerKind::ProtonPass).on_press(|s: &mut Host| s.settings.connect.managers.kind = PasswordManagerKind::ProtonPass));
    let how = match f.kind {
        PasswordManagerKind::ProtonPass => t!("pm_how_proton"),
        _ => t!("pm_how_bitwarden"),
    };
    let mut form = col()
        .key("pm-form")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(8.0)
        .child(kinds)
        .child(text(how.to_owned()).font(type_::LABEL).color(p.muted).wrap());
    form = match f.kind {
        PasswordManagerKind::ProtonPass => form
            .child(panels::field(p, "pm-token", t!("pm_token"), &f.token, false, |s| &mut s.settings.connect.managers.token))
            .child(panels::field(p, "pm-vault", t!("pm_vault"), &f.scope, false, |s| &mut s.settings.connect.managers.scope)),
        _ => form
            .child(
                row()
                    .key("pm-api-key")
                    .w_full()
                    .gap(8.0)
                    .child(el().key("a").grow(1.0).min_w(0.0).child(panels::field(p, "pm-client-id", "client_id", &f.client_id, false, |s| &mut s.settings.connect.managers.client_id)))
                    .child(el().key("b").grow(1.0).min_w(0.0).child(panels::field(p, "pm-client-secret", "client_secret", &f.client_secret, false, |s| &mut s.settings.connect.managers.client_secret))),
            )
            .child(panels::field(p, "pm-password", t!("pm_master_password"), &f.password, false, |s| &mut s.settings.connect.managers.password))
            .child(panels::field(p, "pm-folder", t!("pm_folder"), &f.scope, false, |s| &mut s.settings.connect.managers.scope))
            .child(panels::field(p, "pm-server", t!("pm_server"), &f.server, false, |s| &mut s.settings.connect.managers.server)),
    };
    let save = if f.checking { t!("pm_checking") } else { t!("pm_connect") };
    form.child(
        row()
            .key("pm-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "pm-actions-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.settings.connect.managers.form = false))
            .child(button(p, "pm-actions-save", save, Variant::Submit, None, !f.checking).on_press(Host::save_vault_manager)),
    )
}

/// Opens the form empty, its secret fields hidden as they are typed.
pub(crate) fn open_form(s: &mut Host) {
    let f = &mut s.settings.connect.managers;
    *f = Managers {
        list: f.list.take(),
        form: true,
        client_secret: TextEdit::new("").secure(),
        password: TextEdit::new("").secure(),
        token: TextEdit::new("").secure(),
        ..Default::default()
    };
}

impl Host {
    fn save_vault_manager(&mut self) {
        let f = &mut self.settings.connect.managers;
        let word = |t: &TextEdit| Some(t.text.trim().to_owned()).filter(|w| !w.is_empty());
        let bitwarden = f.kind == PasswordManagerKind::Bitwarden;
        let new = protocol::NewPasswordManager {
            kind: f.kind,
            scope: f.scope.text.trim().to_owned(),
            server: if bitwarden { word(&f.server) } else { None },
            token: if bitwarden { None } else { word(&f.token) },
            client_id: if bitwarden { word(&f.client_id) } else { None },
            client_secret: if bitwarden { word(&f.client_secret) } else { None },
            // A master password is sent as typed: spaces at its ends may be part of it.
            password: if bitwarden { Some(f.password.text.clone()).filter(|p| !p.is_empty()) } else { None },
        };
        f.checking = true;
        let api = self.api.clone();
        // The server reads the manager before keeping it, which can take seconds; the form stays until it answers,
        // and stays open with what was typed when it refuses.
        self.job(async move {
            let refused = api.save_vault_manager(&new).await.err().map(|e| t!("panels_failed", error = format!("{e:#}")).to_string());
            Ok(Loaded::VaultManagerSaved(api.vault_managers().await?, refused))
        });
    }

    fn refresh_vault_manager(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.refresh_vault_manager(&id).await?;
            Ok(Loaded::VaultManagers(api.vault_managers().await?))
        });
    }

    pub(crate) fn load_vault_managers(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::VaultManagers(api.vault_managers().await?)) });
    }

    pub(crate) fn delete_vault_manager(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_manager(&id).await?;
            Ok(Loaded::VaultManagers(api.vault_managers().await?))
        });
    }

    /// The list after a manager was connected: the form closes and what was typed is dropped.
    pub(crate) fn vault_manager_saved(&mut self, list: protocol::PasswordManagerList, refused: Option<String>) {
        let f = &mut self.settings.connect.managers;
        match refused {
            Some(why) => {
                f.list = Some(list);
                f.checking = false;
                self.said = Some(why);
            }
            None => *f = Managers { list: Some(list), ..Default::default() },
        }
    }
}
