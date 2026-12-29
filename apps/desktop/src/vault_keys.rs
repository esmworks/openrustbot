//! Settings › Kasa's API keys: the keys bots call services with, each sent by the server only to its own origin. A
//! key's value is typed here once and goes to the server; nothing shows it again, and a change that leaves it out
//! keeps the one kept as long as the origin stays the same.

use crate::botpage::round;
use crate::connect::{actions, opt};
use crate::panels::{self, Loaded};
use crate::settings::{card, empty, item};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, shell};
use protocol::KeyPlacement;
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect;
    let Some(keys) = &f.keys else { return vec![panels::faint(p, t!("connect_loading"))] };
    let adding = f.key_form && f.key_editing.is_none() && !f.access.for_server;
    let mut rows: Vec<El> = keys
        .keys
        .iter()
        .map(|k| match &f.key_editing {
            Some(e) if f.key_form && e.id == k.id => el().key(format!("key-{}", k.id)).w_full().child(form(s, p)),
            _ => row_of(s, p, k),
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "keys-none", t!("connect_keys_none")));
    }
    let head = row()
        .key("keys-head")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("keys-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(t!("connect_keys_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("connect_keys_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(button(p, "key-add-open", t!("connect_key_add"), Variant::Neutral, None, !adding).on_press(|s: &mut Host| open_form(s, None)));
    let mut out = col().key("keys").w_full().gap(6.0).child(head);
    if adding {
        out = out.child(card(p, "key-new", None, None, vec![form(s, p)]));
    }
    vec![out.child(card(p, "keys-list", None, None, rows))]
}

/// A key in the list: its name and note, and under it where it goes, how, and when a bot last used it.
fn row_of(s: &Host, p: &Pal, k: &protocol::VaultKey) -> El {
    let place = match k.placement {
        KeyPlacement::Header => t!("connect_place_header", param = k.param.clone().unwrap_or_default()),
        KeyPlacement::Query => t!("connect_place_query", param = k.param.clone().unwrap_or_default()),
        _ => "Bearer".into(),
    };
    let mut hint = if k.trap { format!("{} · {}", k.origin, t!("connect_key_trap_tag")) } else { format!("{} · {place}", k.origin) };
    if let Some(at) = k.last_used_at {
        hint.push_str(&format!(" · {}", t!("logins_last_used", when = shell::day_label(at, s.now_ms))));
    }
    let label = match &k.note {
        Some(n) => format!("{} · {n}", k.name),
        None => k.name.clone(),
    };
    let (id, name, chosen) = (k.id.clone(), k.name.clone(), k.clone());
    let lead = el().key("lead").w(36.0).h(36.0).center().child(icon(&shell::KEY_ROUND, 18.0).color(p.muted));
    let controls = vec![
        round(p, &format!("key-edit-{}", k.id), &shell::PENCIL, t!("connect_key_edit")).on_press(move |s: &mut Host| open_form(s, Some(chosen.clone()))),
        round(p, &format!("key-del-{}", k.id), &shell::TRASH, t!("connect_remove")).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("connect_key_remove_title").into(),
                words: t!("connect_key_remove_words", name = name),
                yes: t!("connect_remove"),
                then: YesFor::DeleteVaultKey(id.clone()),
            });
        }),
    ];
    item(p, &format!("key-{}", k.id), Some(lead), label, Some(hint), controls)
}

/// The form for a new key, or for the one being changed, in place of its row.
pub(crate) fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect;
    let choice = |key: &str, label: &str, place: KeyPlacement| {
        let on = f.key_placement == place;
        button(p, key, label, if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| s.settings.connect.key_placement = place)
    };
    let kind = |key: &str, label: &str, trap: bool| {
        let on = f.key_trap == trap;
        button(p, key, label, if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| s.settings.connect.key_trap = trap)
    };
    let mut form = col().key("key-form").w_full().px(16.0).py(16.0).gap(8.0);
    if f.key_editing.is_none() {
        form = form.child(row().key("key-kind").gap(8.0).child(kind("key-kind-real", t!("connect_key_real"), false)).child(kind("key-kind-trap", t!("connect_key_trap"), true)));
    }
    if f.key_trap {
        form = form.child(text(t!("connect_key_trap_hint")).font(type_::LABEL).color(p.muted).wrap());
    }
    form = match &f.key_editing {
        Some(k) => form.child(item(p, "key-editing", None, k.name.clone(), None, vec![])),
        None => form.child(panels::field(p, "key-name", t!("connect_key_name"), &f.key_name, false, |s| &mut s.settings.connect.key_name)),
    };
    form = form.child(panels::field(p, "key-origin", t!("connect_key_origin"), &f.key_origin, false, |s| &mut s.settings.connect.key_origin));
    if f.key_trap {
        return form.child(panels::field(p, "key-note", t!("connect_key_note"), &f.key_note, false, |s| &mut s.settings.connect.key_note)).child(actions(
            p,
            "key-actions",
            t!("connect_save"),
            Host::save_vault_key,
            |s| {
                s.settings.connect.key_form = false;
                s.settings.connect.key_editing = None;
            },
        ));
    }
    form = form.child(
        row()
            .key("key-place")
            .gap(8.0)
            .child(choice("key-place-bearer", "Bearer", KeyPlacement::Bearer))
            .child(choice("key-place-header", t!("connect_key_in_header"), KeyPlacement::Header))
            .child(choice("key-place-query", t!("connect_key_in_query"), KeyPlacement::Query)),
    );
    if f.key_placement != KeyPlacement::Bearer {
        form = form.child(panels::field(p, "key-param", t!("connect_key_param"), &f.key_param, false, |s| &mut s.settings.connect.key_param));
    }
    let secret = if f.key_editing.is_some() { t!("connect_key_secret_keep") } else { t!("connect_key_secret") };
    form.child(panels::field(p, "key-secret", secret, &f.key_secret, false, |s| &mut s.settings.connect.key_secret))
        .child(panels::field(p, "key-note", t!("connect_key_note"), &f.key_note, false, |s| &mut s.settings.connect.key_note))
        .child(actions(p, "key-actions", t!("connect_save"), Host::save_vault_key, |s| {
            s.settings.connect.key_form = false;
            s.settings.connect.key_editing = None;
        }))
}

/// Opens the form empty for a new key, or filled with what `editing` shows of one kept.
pub(crate) fn open_form(s: &mut Host, editing: Option<protocol::VaultKey>) {
    let f = &mut s.settings.connect;
    f.key_form = true;
    f.key_placement = editing.as_ref().map_or(KeyPlacement::Bearer, |k| k.placement);
    f.key_name = TextEdit::new("");
    f.key_origin = TextEdit::new(editing.as_ref().map(|k| k.origin.as_str()).unwrap_or_default());
    f.key_param = TextEdit::new(editing.as_ref().and_then(|k| k.param.as_deref()).unwrap_or_default());
    f.key_note = TextEdit::new(editing.as_ref().and_then(|k| k.note.as_deref()).unwrap_or_default());
    f.key_secret = TextEdit::new("").secure();
    f.key_trap = editing.as_ref().is_some_and(|k| k.trap);
    f.key_editing = editing;
    f.access.for_server = false;
}

impl Host {
    fn save_vault_key(&mut self) {
        let f = &mut self.settings.connect;
        let name = match &f.key_editing {
            Some(k) => k.name.clone(),
            None => f.key_name.text.trim().to_owned(),
        };
        let new = protocol::NewVaultKey {
            name,
            origin: f.key_origin.text.trim().to_owned(),
            placement: f.key_placement,
            param: opt(&f.key_param).filter(|_| f.key_placement != KeyPlacement::Bearer),
            secret: f.key_secret.text.trim().to_owned(),
            note: opt(&f.key_note),
            trap: f.key_trap,
        };
        if self.settings.connect.access.for_server {
            return self.save_server_key(new);
        }
        let api = self.api.clone();
        self.job(async move {
            api.new_vault_key(&new).await?;
            Ok(Loaded::VaultKeyAdded(api.vault_keys().await?))
        });
    }

    pub(crate) fn delete_vault_key(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_key(&id).await?;
            Ok(Loaded::Vault(api.vault_keys().await?))
        });
    }
}
