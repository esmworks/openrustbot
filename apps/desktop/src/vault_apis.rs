//! Settings › Kasa's API documents: OpenAPI documents whose operations bots list and call by name. The server reads
//! the document once, from its address or as pasted, and sends each call to the API's own address with the vault key
//! chosen here.

use crate::Host;
use crate::botpage::round;
use crate::panels::{self, Loaded, choice};
use crate::settings::{card, empty, item};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use protocol::ApiDocument;
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Apis {
    pub list: Option<protocol::ApiDocumentList>,
    pub form: bool,
    pub name: TextEdit,
    pub spec_url: TextEdit,
    /// The document pasted instead of read from an address.
    pub spec: TextEdit,
    pub pasting: bool,
    pub base_url: TextEdit,
    /// The vault key's name; none for an API that needs no key.
    pub key: Option<String>,
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect.apis;
    let Some(list) = &f.list else { return vec![] };
    let mut rows: Vec<El> = list.apis.iter().map(|a| row_of(s, p, a)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "apis-none", t!("apis_none")));
    }
    let head = row()
        .key("apis-head")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("apis-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(t!("apis_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("apis_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(button(p, "apis-add-open", t!("apis_add"), Variant::Neutral, None, !f.form).on_press(open_form));
    let mut out = col().key("apis").w_full().gap(6.0).child(head);
    if f.form {
        out = out.child(card(p, "apis-new", None, None, vec![form(s, p)]));
    }
    vec![out.child(card(p, "apis-list", None, None, rows))]
}

/// An API in the list: its name and title, and under it how many operations, where they go and with which key.
fn row_of(s: &Host, p: &Pal, a: &ApiDocument) -> El {
    let mut hint = vec![t!("apis_summary", count = a.operations.to_string(), url = a.base_url.clone()).to_string()];
    hint.push(match &a.key {
        Some(k) => t!("apis_with_key", key = k.clone()).to_string(),
        None => t!("apis_no_key").to_owned(),
    });
    if let Some(at) = a.read_at {
        hint.push(t!("apis_read", when = shell::day_label(at, s.now_ms)).to_string());
    }
    let title = if a.title.is_empty() || a.title.eq_ignore_ascii_case(&a.name) { a.name.clone() } else { format!("{} · {}", a.name, a.title) };
    let lead = el().key("lead").w(36.0).h(36.0).center().child(rune::icon(&shell::WORKFLOW, 18.0).color(p.muted));
    let (id, name) = (a.id.clone(), a.name.clone());
    let mut controls = vec![];
    if a.spec_url.is_some() {
        let again = a.id.clone();
        controls.push(round(p, &format!("apis-refresh-{}", a.id), &shell::ROTATE_CW, t!("apis_refresh")).on_press(move |s: &mut Host| s.refresh_vault_api(again.clone())));
    }
    controls.push(round(p, &format!("apis-del-{}", a.id), &shell::TRASH, t!("apis_remove")).on_press(move |s: &mut Host| {
        s.asking = Some(Ask::Yes {
            title: t!("apis_remove_title").into(),
            words: t!("apis_remove_words", name = name.clone()),
            yes: t!("apis_remove"),
            then: YesFor::DeleteVaultApi(id.clone()),
        });
    }));
    item(p, &format!("apis-{}", a.id), Some(lead), title, Some(hint.join(" · ")), controls)
}

fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect.apis;
    let mut form = col()
        .key("apis-form")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(8.0)
        .child(panels::field(p, "apis-name", t!("apis_name"), &f.name, false, |s| &mut s.settings.connect.apis.name));
    form = if f.pasting {
        form.child(panels::field(p, "apis-spec", t!("apis_paste"), &f.spec, true, |s| &mut s.settings.connect.apis.spec))
    } else {
        form.child(panels::field(p, "apis-url", t!("apis_spec_url"), &f.spec_url, false, |s| &mut s.settings.connect.apis.spec_url))
    };
    let other = if f.pasting { t!("apis_use_url") } else { t!("apis_use_paste") };
    form = form
        .child(row().key("apis-source").child(button(p, "apis-source-btn", other, Variant::Ghost, None, true).on_press(|s: &mut Host| {
            let f = &mut s.settings.connect.apis;
            f.pasting = !f.pasting;
        })))
        .child(panels::field(p, "apis-base", t!("apis_base_url"), &f.base_url, false, |s| &mut s.settings.connect.apis.base_url));
    let keys = s.settings.connect.keys.as_ref().map(|k| k.keys.as_slice()).unwrap_or_default();
    let mut choices = row().key("apis-keys-list").w_full().gap(8.0).flex_wrap().child(choice(p, "apis-key-none", t!("apis_key_none"), f.key.is_none()).on_press(|s: &mut Host| s.settings.connect.apis.key = None));
    for k in keys {
        let name = k.name.clone();
        let label = format!("{} · {}", k.name, k.origin);
        choices = choices.child(choice(p, &format!("apis-key-{}", k.name), &label, f.key.as_deref() == Some(k.name.as_str())).on_press(move |s: &mut Host| s.settings.connect.apis.key = Some(name.clone())));
    }
    form.child(col().key("apis-keys").w_full().gap(6.0).child(text(t!("apis_key").to_owned()).font(type_::LABEL).color(p.text)).child(choices))
        .child(text(t!("apis_form_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap())
        .child(
            row()
                .key("apis-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "apis-actions-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.settings.connect.apis.form = false))
                .child(button(p, "apis-actions-save", t!("connect_save"), Variant::Submit, None, true).on_press(Host::save_vault_api)),
        )
}

/// Opens the form empty for a new API.
pub(crate) fn open_form(s: &mut Host) {
    let f = &mut s.settings.connect.apis;
    *f = Apis { list: f.list.take(), form: true, ..Default::default() };
}

impl Host {
    fn save_vault_api(&mut self) {
        let f = &self.settings.connect.apis;
        let word = |t: &TextEdit| Some(t.text.trim().to_owned()).filter(|w| !w.is_empty());
        let new = protocol::NewApiDocument {
            name: f.name.text.trim().to_owned(),
            spec_url: if f.pasting { None } else { word(&f.spec_url) },
            spec: if f.pasting { word(&f.spec) } else { None },
            base_url: word(&f.base_url),
            key: f.key.clone(),
        };
        let api = self.api.clone();
        self.job(async move {
            api.save_vault_api(&new).await?;
            Ok(Loaded::VaultApiSaved(api.vault_apis().await?))
        });
    }

    fn refresh_vault_api(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.refresh_vault_api(&id).await?;
            Ok(Loaded::VaultApis(api.vault_apis().await?))
        });
    }

    pub(crate) fn load_vault_apis(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::VaultApis(api.vault_apis().await?)) });
    }

    pub(crate) fn delete_vault_api(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_api(&id).await?;
            Ok(Loaded::VaultApis(api.vault_apis().await?))
        });
    }

    /// The list after an API was added: the form closes and what was typed is dropped.
    pub(crate) fn vault_api_saved(&mut self, list: protocol::ApiDocumentList) {
        let f = &mut self.settings.connect.apis;
        *f = Apis { list: Some(list), ..Default::default() };
    }
}
