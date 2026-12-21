//! Settings › Kasa's contact details: the name, email addresses, phone numbers and postal address a bot fills into a
//! form on a site the person agreed to. They are the person's own and shown whole here; the server keeps them sealed.

use crate::Host;
use crate::botpage::round;
use crate::panels::{self, Loaded};
use crate::settings::{card, empty, item};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use protocol::{ContactDetails, ContactParts};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Contacts {
    pub list: Option<protocol::ContactList>,
    pub form: bool,
    /// The record being changed; its agreed sites stay unless marked in `forget`.
    pub editing: Option<ContactDetails>,
    pub label: TextEdit,
    pub given_name: TextEdit,
    pub family_name: TextEdit,
    /// Several, main first, separated by commas.
    pub emails: TextEdit,
    pub phones: TextEdit,
    pub organization: TextEdit,
    pub address1: TextEdit,
    pub address2: TextEdit,
    pub city: TextEdit,
    pub region: TextEdit,
    pub postal_code: TextEdit,
    pub country: TextEdit,
    pub note: TextEdit,
    /// Agreed sites to ask about again, dropped when the record is saved.
    pub forget: Vec<String>,
}

type Field = fn(&mut Host) -> &mut TextEdit;

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect.contacts;
    let Some(list) = &f.list else { return vec![] };
    let adding = f.form && f.editing.is_none();
    let mut rows: Vec<El> = list
        .contacts
        .iter()
        .map(|c| match &f.editing {
            Some(e) if f.form && e.id == c.id => el().key(format!("contact-{}", c.id)).w_full().child(form(s, p)),
            _ => row_of(s, p, c),
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "contacts-none", t!("contacts_none")));
    }
    let head = row()
        .key("contacts-head")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("contacts-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(t!("contacts_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("contacts_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(button(p, "contact-add-open", t!("contacts_add"), Variant::Neutral, None, !adding).on_press(|s: &mut Host| open_form(s, None)));
    let mut out = col().key("contacts").w_full().gap(6.0).child(head);
    if adding {
        out = out.child(card(p, "contact-new", None, None, vec![form(s, p)]));
    }
    vec![out.child(card(p, "contacts-list", None, None, rows))]
}

/// What a record goes by: its label, else the name in it.
fn name_of(c: &ContactDetails) -> String {
    let name = [c.parts.given_name.as_str(), c.parts.family_name.as_str()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" ");
    [c.label.clone(), name].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| t!("contacts_unnamed").to_owned())
}

/// A record in the list: its name, and under it the main address and number, the city, and when a bot last used it.
fn row_of(s: &Host, p: &Pal, c: &ContactDetails) -> El {
    let parts = &c.parts;
    let mut hint: Vec<String> = [parts.emails.first(), parts.phones.first()].into_iter().flatten().cloned().collect();
    let place = [parts.city.as_str(), parts.country.as_str()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(", ");
    if !place.is_empty() {
        hint.push(place);
    }
    if let Some(at) = c.last_used_at {
        hint.push(t!("logins_last_used", when = shell::day_label(at, s.now_ms)).to_string());
    }
    if let Some(n) = &c.note {
        hint.push(n.clone());
    }
    let name = name_of(c);
    let letter = name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    let lead = el()
        .key("letter")
        .w(36.0)
        .h(36.0)
        .radius(10.0)
        .border(1.0, p.border)
        .fill(p.layer2)
        .center()
        .child(text(letter).font(TextStyle::new(14.0, 600.0)).color(p.muted));
    let (id, chosen, asked) = (c.id.clone(), c.clone(), name.clone());
    let controls = vec![
        round(p, &format!("contact-edit-{}", c.id), &shell::PENCIL, t!("contacts_edit")).on_press(move |s: &mut Host| open_form(s, Some(chosen.clone()))),
        round(p, &format!("contact-del-{}", c.id), &shell::TRASH, t!("contacts_remove")).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("contacts_remove_title").into(),
                words: t!("contacts_remove_words", name = asked),
                yes: t!("contacts_remove"),
                then: YesFor::DeleteVaultContact(id.clone()),
            });
        }),
    ];
    let hint = Some(hint.join(" · ")).filter(|h| !h.is_empty());
    item(p, &format!("contact-{}", c.id), Some(lead), name, hint, controls)
}

/// Two fields side by side, each taking half the row.
fn pair(p: &Pal, key: &str, a: (&str, &str, &TextEdit, Field), b: (&str, &str, &TextEdit, Field)) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .child(el().key("a").grow(1.0).min_w(0.0).child(panels::field(p, a.0, a.1, a.2, false, a.3)))
        .child(el().key("b").grow(1.0).min_w(0.0).child(panels::field(p, b.0, b.1, b.2, false, b.3)))
}

/// The form for a new record, or for the one being changed, in place of its row.
fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect.contacts;
    let mut form = col()
        .key("contact-form")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(8.0)
        .child(panels::field(p, "contact-label", t!("contacts_label"), &f.label, false, |s| &mut s.settings.connect.contacts.label))
        .child(pair(
            p,
            "contact-names",
            ("contact-given", t!("contacts_given_name"), &f.given_name, |s| &mut s.settings.connect.contacts.given_name),
            ("contact-family", t!("contacts_family_name"), &f.family_name, |s| &mut s.settings.connect.contacts.family_name),
        ))
        .child(panels::field(p, "contact-emails", t!("contacts_emails"), &f.emails, false, |s| &mut s.settings.connect.contacts.emails))
        .child(panels::field(p, "contact-phones", t!("contacts_phones"), &f.phones, false, |s| &mut s.settings.connect.contacts.phones))
        .child(panels::field(p, "contact-org", t!("contacts_organization"), &f.organization, false, |s| &mut s.settings.connect.contacts.organization))
        .child(panels::field(p, "contact-address1", t!("contacts_address1"), &f.address1, false, |s| &mut s.settings.connect.contacts.address1))
        .child(panels::field(p, "contact-address2", t!("contacts_address2"), &f.address2, false, |s| &mut s.settings.connect.contacts.address2))
        .child(pair(
            p,
            "contact-place",
            ("contact-city", t!("contacts_city"), &f.city, |s| &mut s.settings.connect.contacts.city),
            ("contact-region", t!("contacts_region"), &f.region, |s| &mut s.settings.connect.contacts.region),
        ))
        .child(pair(
            p,
            "contact-post",
            ("contact-postal", t!("contacts_postal_code"), &f.postal_code, |s| &mut s.settings.connect.contacts.postal_code),
            ("contact-country", t!("contacts_country"), &f.country, |s| &mut s.settings.connect.contacts.country),
        ))
        .child(panels::field(p, "contact-note", t!("contacts_note"), &f.note, false, |s| &mut s.settings.connect.contacts.note));
    if let Some(c) = f.editing.as_ref().filter(|c| !c.sites.is_empty()) {
        let mut sites = row().key("contact-sites-list").w_full().gap(8.0).flex_wrap();
        for site in &c.sites {
            let gone = f.forget.contains(site);
            let site_ = site.clone();
            sites = sites.child(
                button(p, &format!("contact-site-{site}"), site, if gone { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| {
                    let forget = &mut s.settings.connect.contacts.forget;
                    match forget.iter().position(|w| w == &site_) {
                        Some(i) => _ = forget.remove(i),
                        None => forget.push(site_.clone()),
                    }
                }),
            );
        }
        form = form.child(
            col()
                .key("contact-sites")
                .w_full()
                .gap(6.0)
                .child(text(t!("contacts_sites").to_owned()).font(type_::LABEL).color(p.text))
                .child(sites)
                .child(text(t!("contacts_sites_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        );
    }
    form.child(
        row()
            .key("contact-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "contact-actions-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| {
                let f = &mut s.settings.connect.contacts;
                f.form = false;
                f.editing = None;
            }))
            .child(button(p, "contact-actions-save", t!("connect_save"), Variant::Submit, None, true).on_press(Host::save_vault_contact)),
    )
}

/// Opens the form empty for a new record, or filled with one kept.
pub(crate) fn open_form(s: &mut Host, editing: Option<ContactDetails>) {
    let f = &mut s.settings.connect.contacts;
    let c = editing.clone().unwrap_or_default();
    let (parts, note) = (&c.parts, c.note.clone().unwrap_or_default());
    f.form = true;
    f.forget.clear();
    f.label = TextEdit::new(&c.label);
    f.given_name = TextEdit::new(&parts.given_name);
    f.family_name = TextEdit::new(&parts.family_name);
    f.emails = TextEdit::new(parts.emails.join(", "));
    f.phones = TextEdit::new(parts.phones.join(", "));
    f.organization = TextEdit::new(&parts.organization);
    f.address1 = TextEdit::new(&parts.address1);
    f.address2 = TextEdit::new(&parts.address2);
    f.city = TextEdit::new(&parts.city);
    f.region = TextEdit::new(&parts.region);
    f.postal_code = TextEdit::new(&parts.postal_code);
    f.country = TextEdit::new(&parts.country);
    f.note = TextEdit::new(&note);
    f.editing = editing;
}

/// The comma-separated entries of a field, empty ones left out.
fn several(t: &TextEdit) -> Vec<String> {
    t.text.split([',', '\n']).map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

impl Host {
    fn save_vault_contact(&mut self) {
        let f = &self.settings.connect.contacts;
        let word = |t: &TextEdit| t.text.trim().to_owned();
        let new = protocol::NewContactDetails {
            id: f.editing.as_ref().map(|c| c.id.clone()),
            label: word(&f.label),
            parts: ContactParts {
                given_name: word(&f.given_name),
                family_name: word(&f.family_name),
                emails: several(&f.emails),
                phones: several(&f.phones),
                organization: word(&f.organization),
                address1: word(&f.address1),
                address2: word(&f.address2),
                city: word(&f.city),
                region: word(&f.region),
                postal_code: word(&f.postal_code),
                country: word(&f.country),
            },
            note: Some(word(&f.note)).filter(|n| !n.is_empty()),
            forget_sites: f.forget.clone(),
        };
        let api = self.api.clone();
        self.job(async move {
            api.save_vault_contact(&new).await?;
            Ok(Loaded::VaultContactSaved(api.vault_contacts().await?))
        });
    }

    pub(crate) fn load_vault_contacts(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::VaultContacts(api.vault_contacts().await?)) });
    }

    pub(crate) fn delete_vault_contact(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_contact(&id).await?;
            Ok(Loaded::VaultContacts(api.vault_contacts().await?))
        });
    }

    /// The list after a record was kept: the form closes.
    pub(crate) fn vault_contact_saved(&mut self, list: protocol::ContactList) {
        let f = &mut self.settings.connect.contacts;
        f.list = Some(list);
        f.form = false;
        f.editing = None;
        f.forget.clear();
    }
}
