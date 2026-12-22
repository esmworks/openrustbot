//! Settings › Kullanım's card on the plans: what the work done on them this month would have cost at API prices, against
//! what they cost a month, which nothing tells the server, so the owner or an admin writes it here.

use protocol::{EditServerSettings, PlanValue, UsageReport};
use rune::tok::type_;
use rune::{El, TextStyle, col, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::text::t;
use crate::usage::{card, dollars, parse_limit};
use crate::{Host, panels};

/// How the plans did, in words: what they saved once their fee is taken off, or how much of it they earned back.
fn told(v: &PlanValue) -> String {
    match v.fee_usd {
        None => t!("usage_plans_no_fee").to_owned(),
        Some(fee) if v.month_usd >= fee => t!("usage_plans_saved", saved = dollars(v.month_usd - fee), fee = dollars(fee)),
        Some(fee) => t!("usage_plans_short", percent = (v.month_usd / fee * 100.0).floor(), fee = dollars(fee)),
    }
}

/// The card, once a bot worked on a plan this month or the plans' cost is written; a server on API keys alone has none.
pub fn section(s: &Host, p: &Pal, r: &UsageReport) -> Option<El> {
    let v = r.plans.filter(|v| v.month_usd > 0.0 || v.fee_usd.is_some())?;
    let words = col()
        .key("usage-plans-words")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(4.0)
        .child(text(t!("usage_plans_worth", worth = dollars(v.month_usd))).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(told(&v)).font(type_::LABEL).color(p.muted).wrap());
    let form = row()
        .key("usage-plans-form")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .items_end()
        .child(el().key("usage-plans-fee").grow(1.0).child(panels::field(p, "usage-plans-fee", t!("usage_plans_fee"), &s.settings.usage.plans, false, |s| &mut s.settings.usage.plans)))
        .child(button(p, "usage-plans-save", t!("usage_save"), Variant::Submit, None, true).on_press(|s: &mut Host| s.save_plans_fee()));
    Some(card(p, "usage-plans", t!("usage_plans_title"), Some(t!("usage_plans_hint")), vec![words, form]))
}

impl Host {
    fn save_plans_fee(&mut self) {
        match parse_limit(&self.settings.usage.plans.text) {
            Ok(fee) => self.edit_usage_settings(EditServerSettings { plans_monthly_usd: Some(fee), ..Default::default() }),
            Err(e) => self.said = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plans_saved_what_is_past_their_fee_and_until_then_earn_it_back() {
        let told = |month_usd, fee_usd| super::told(&PlanValue { month_usd, fee_usd });
        assert!(told(312.4, Some(200.0)).contains("$112.40"));
        assert!(told(50.0, Some(200.0)).contains("25"));
        assert!(!told(50.0, None).contains('$'));
    }
}
