//! Settings › Kasa's payment cards: the cards a bot fills into a checkout form on a site the person agreed to. A
//! card's number and security code are typed here once and go to the server; nothing shows them again, only the last
//! four digits.

use crate::Host;
use crate::botpage::round;
use crate::panels::{self, Loaded};
use crate::settings::{card, empty, item};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use protocol::{CardBrand, CardProblemReason, PaymentCard};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Payment {
    pub list: Option<protocol::PaymentCardList>,
    pub form: bool,
    /// The card being changed: its number stays, the rest is given anew or kept.
    pub editing: Option<PaymentCard>,
    pub label: TextEdit,
    pub number: TextEdit,
    /// MM/YY.
    pub expiry: TextEdit,
    pub cvc: TextEdit,
    pub remove_cvc: bool,
    pub holder: TextEdit,
    pub note: TextEdit,
    /// Agreed sites to ask about again, dropped when the card is saved.
    pub forget: Vec<String>,
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.connect.payment;
    let Some(list) = &f.list else { return vec![] };
    let adding = f.form && f.editing.is_none();
    let mut rows: Vec<El> = list
        .cards
        .iter()
        .map(|c| match &f.editing {
            Some(e) if f.form && e.id == c.id => el().key(format!("pay-{}", c.id)).w_full().child(form(s, p)),
            _ => row_of(s, p, c),
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "pay-none", t!("pay_none")));
    }
    let head = row()
        .key("pay-head")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .key("pay-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(t!("pay_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("pay_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(button(p, "pay-add-open", t!("pay_add"), Variant::Neutral, None, !adding).on_press(|s: &mut Host| open_form(s, None)));
    let mut out = col().key("payment").w_full().gap(6.0).child(head);
    if adding {
        out = out.child(card(p, "pay-new", None, None, vec![form(s, p)]));
    }
    vec![out.child(card(p, "pay-list", None, None, rows))]
}

/// A card as the person reads it: its name, network and last four digits.
fn name_of(c: &PaymentCard) -> String {
    let brand = match c.brand {
        CardBrand::Visa => "Visa",
        CardBrand::Mastercard => "Mastercard",
        CardBrand::Amex => "American Express",
        CardBrand::Troy => "Troy",
        CardBrand::Discover => "Discover",
        CardBrand::Other => t!("pay_brand_other"),
    };
    if c.label.is_empty() { format!("{brand} •••• {}", c.last4) } else { format!("{} · {brand} •••• {}", c.label, c.last4) }
}

/// A card in the list: its name, and under it the expiry, the name on it, when a bot last used it and the note; a
/// site's refusal shows under it until the person dismisses it.
fn row_of(s: &Host, p: &Pal, c: &PaymentCard) -> El {
    let mut hint = vec![t!("pay_expires", month = format!("{:02}", c.exp_month), year = format!("{:02}", c.exp_year % 100)).to_string()];
    if let Some(h) = &c.holder {
        hint.push(h.clone());
    }
    if !c.has_cvc {
        hint.push(t!("pay_no_cvc").to_owned());
    }
    if let Some(at) = c.last_used_at {
        hint.push(t!("logins_last_used", when = shell::day_label(at, s.now_ms)).to_string());
    }
    if let Some(n) = &c.note {
        hint.push(n.clone());
    }
    let name = name_of(c);
    let lead = el().key("lead").w(36.0).h(36.0).center().child(icon(&shell::CREDIT_CARD, 18.0).color(p.muted));
    let (id, chosen, asked) = (c.id.clone(), c.clone(), name.clone());
    let controls = vec![
        round(p, &format!("pay-edit-{}", c.id), &shell::PENCIL, t!("pay_edit")).on_press(move |s: &mut Host| open_form(s, Some(chosen.clone()))),
        round(p, &format!("pay-del-{}", c.id), &shell::TRASH, t!("pay_remove")).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("pay_remove_title").into(),
                words: t!("pay_remove_words", card = asked),
                yes: t!("pay_remove"),
                then: YesFor::DeleteVaultCard(id.clone()),
            });
        }),
    ];
    let line = item(p, &format!("pay-{}", c.id), Some(lead), name, Some(hint.join(" · ")), controls);
    let Some(problem) = &c.problem else { return line };
    let site = problem.site.clone();
    let words = match problem.reason {
        CardProblemReason::Expired => t!("pay_problem_expired", site = site),
        CardProblemReason::Details => t!("pay_problem_details", site = site),
        _ => t!("pay_problem_declined", site = site),
    };
    let dismissed = c.clone();
    col().key(format!("pay-{}-wrap", c.id)).w_full().child(line).child(
        row()
            .key("pay-problem")
            .w_full()
            .px(16.0)
            .pb(12.0)
            .gap(8.0)
            .center_y()
            .child(text(words.to_string()).font(type_::LABEL).color(p.danger).wrap().grow(1.0).min_w(0.0))
            .child(button(p, &format!("pay-problem-{}", c.id), t!("pay_problem_dismiss"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.dismiss_card_problem(&dismissed))),
    )
}

/// The form for a new card, or for the one being changed, in place of its row.
fn form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.connect.payment;
    let mut form = col().key("pay-form").w_full().px(16.0).py(16.0).gap(8.0);
    form = match &f.editing {
        Some(c) => form.child(item(p, "pay-editing", None, name_of(c), None, vec![])),
        None => form.child(panels::field(p, "pay-number", t!("pay_number"), &f.number, false, |s| &mut s.settings.connect.payment.number)),
    };
    let cvc = if f.editing.as_ref().is_some_and(|c| c.has_cvc) { t!("pay_cvc_keep") } else { t!("pay_cvc") };
    form = form
        .child(
            row()
                .key("pay-dates")
                .w_full()
                .gap(8.0)
                .child(el().key("a").grow(1.0).min_w(0.0).child(panels::field(p, "pay-expiry", t!("pay_expiry"), &f.expiry, false, |s| &mut s.settings.connect.payment.expiry)))
                .child(el().key("b").grow(1.0).min_w(0.0).child(panels::field(p, "pay-cvc", cvc, &f.cvc, false, |s| &mut s.settings.connect.payment.cvc))),
        )
        .child(panels::field(p, "pay-holder", t!("pay_holder"), &f.holder, false, |s| &mut s.settings.connect.payment.holder))
        .child(panels::field(p, "pay-label", t!("pay_label"), &f.label, false, |s| &mut s.settings.connect.payment.label))
        .child(panels::field(p, "pay-note", t!("pay_note"), &f.note, false, |s| &mut s.settings.connect.payment.note));
    if f.editing.as_ref().is_some_and(|c| c.has_cvc) {
        let on = f.remove_cvc;
        form = form.child(
            row().key("pay-cvc-remove").gap(8.0).child(
                button(p, "pay-cvc-remove-btn", t!("pay_remove_cvc"), if on { Variant::Neutral } else { Variant::Ghost }, None, true)
                    .on_press(|s: &mut Host| s.settings.connect.payment.remove_cvc = !s.settings.connect.payment.remove_cvc),
            ),
        );
    }
    if let Some(c) = f.editing.as_ref().filter(|c| !c.sites.is_empty()) {
        let mut sites = row().key("pay-sites-list").w_full().gap(8.0).flex_wrap();
        for site in &c.sites {
            let gone = f.forget.contains(site);
            let site_ = site.clone();
            sites = sites.child(
                button(p, &format!("pay-site-{site}"), site, if gone { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| {
                    let forget = &mut s.settings.connect.payment.forget;
                    match forget.iter().position(|w| w == &site_) {
                        Some(i) => _ = forget.remove(i),
                        None => forget.push(site_.clone()),
                    }
                }),
            );
        }
        form = form.child(
            col()
                .key("pay-sites")
                .w_full()
                .gap(6.0)
                .child(text(t!("pay_sites").to_owned()).font(type_::LABEL).color(p.text))
                .child(sites)
                .child(text(t!("contacts_sites_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()),
        );
    }
    form.child(text(t!("pay_form_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap()).child(
        row()
            .key("pay-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "pay-actions-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| {
                let f = &mut s.settings.connect.payment;
                f.form = false;
                f.editing = None;
            }))
            .child(button(p, "pay-actions-save", t!("connect_save"), Variant::Submit, None, true).on_press(Host::save_vault_card)),
    )
}

/// Opens the form empty for a new card, or filled with what shows of one kept.
pub(crate) fn open_form(s: &mut Host, editing: Option<PaymentCard>) {
    let f = &mut s.settings.connect.payment;
    f.form = true;
    f.remove_cvc = false;
    f.forget.clear();
    f.number = TextEdit::new("");
    f.cvc = TextEdit::new("").secure();
    f.label = TextEdit::new(editing.as_ref().map(|c| c.label.as_str()).unwrap_or_default());
    f.expiry = TextEdit::new(editing.as_ref().map(|c| format!("{:02}/{:02}", c.exp_month, c.exp_year % 100)).unwrap_or_default());
    f.holder = TextEdit::new(editing.as_ref().and_then(|c| c.holder.as_deref()).unwrap_or_default());
    f.note = TextEdit::new(editing.as_ref().and_then(|c| c.note.as_deref()).unwrap_or_default());
    f.editing = editing;
}

/// MM/YY (or MM/YYYY, or the digits alone) as a month and year; `None` when it is not one.
fn expiry_of(t: &str) -> Option<(u32, u32)> {
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let (m, y) = match t.split_once('/') {
        Some((m, y)) => (m.trim().parse().ok()?, y.trim().parse().ok()?),
        None if digits.len() == 4 || digits.len() == 6 => (digits.get(..2)?.parse().ok()?, digits.get(2..)?.parse().ok()?),
        None => return None,
    };
    ((1..=12).contains(&m) && (y < 100 || (2000..=2100).contains(&y))).then_some((m, y))
}

impl Host {
    fn save_vault_card(&mut self) {
        let f = &self.settings.connect.payment;
        let Some((exp_month, exp_year)) = expiry_of(&f.expiry.text) else {
            self.said = Some(t!("pay_expiry_bad").into());
            return;
        };
        let word = |t: &TextEdit| t.text.trim().to_owned();
        let new = protocol::NewPaymentCard {
            id: f.editing.as_ref().map(|c| c.id.clone()),
            label: word(&f.label),
            number: word(&f.number),
            exp_month,
            exp_year,
            cvc: Some(word(&f.cvc)).filter(|c| !c.is_empty()),
            remove_cvc: f.remove_cvc,
            holder: Some(word(&f.holder)),
            note: Some(word(&f.note)).filter(|n| !n.is_empty()),
            forget_sites: f.forget.clone(),
            clear_problem: false,
        };
        let api = self.api.clone();
        self.job(async move {
            api.save_vault_card(&new).await?;
            Ok(Loaded::VaultCardSaved(api.vault_cards().await?))
        });
    }

    /// Clears the warning a site's refusal left on a card, changing nothing else.
    fn dismiss_card_problem(&self, c: &PaymentCard) {
        let new = protocol::NewPaymentCard {
            id: Some(c.id.clone()),
            label: c.label.clone(),
            exp_month: c.exp_month,
            exp_year: c.exp_year,
            note: c.note.clone(),
            clear_problem: true,
            ..Default::default()
        };
        let api = self.api.clone();
        self.job(async move {
            api.save_vault_card(&new).await?;
            Ok(Loaded::VaultCards(api.vault_cards().await?))
        });
    }

    pub(crate) fn load_vault_cards(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::VaultCards(api.vault_cards().await?)) });
    }

    pub(crate) fn delete_vault_card(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_vault_card(&id).await?;
            Ok(Loaded::VaultCards(api.vault_cards().await?))
        });
    }

    /// The list after a card was kept: the form closes and what was typed is dropped.
    pub(crate) fn vault_card_saved(&mut self, list: protocol::PaymentCardList) {
        let f = &mut self.settings.connect.payment;
        f.list = Some(list);
        f.form = false;
        f.editing = None;
        f.forget.clear();
        f.number = TextEdit::new("");
        f.cvc = TextEdit::new("").secure();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_expiry_is_read_as_typed() {
        assert_eq!(expiry_of("12/30"), Some((12, 30)));
        assert_eq!(expiry_of(" 03 / 2031 "), Some((3, 2031)));
        assert_eq!(expiry_of("0330"), Some((3, 30)));
        assert_eq!(expiry_of("13/30"), None);
        assert_eq!(expiry_of("12"), None);
    }
}
