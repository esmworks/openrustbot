//! Whom a group chat's message that names no bot is offered to, on the page of the chat's settings: every bot, or the
//! ones chosen by their labels or by a small model, how many at most, and which bot answers when nobody is chosen.

use crate::Host;
use crate::group::Form;
use crate::panels::choice;
use crate::text::t;
use protocol::{GroupRoute, GroupRouting};
use rune::tok::type_;
use rune::{El, row, text};
use session_view::palette::Pal;

/// The choice as it is sent: a lead whose bot was switched off on the page leads nothing, and with every bot asked the
/// rest says nothing.
pub(crate) fn of(form: &Form) -> GroupRoute {
    let mut route = form.route.clone();
    route.lead = route.lead.filter(|l| form.bots.contains(l));
    // A mode only a newer server has is not sent back as one this app does not know.
    if matches!(route.routing, GroupRouting::All | GroupRouting::Unknown) { GroupRoute::default() } else { route }
}

/// The most bots one message may be offered to: as many as are in the chat, and one that is chosen already.
fn most(form: &Form) -> u32 {
    (form.bots.len() as u32).max(form.route.max_candidates).clamp(1, 8)
}

pub(crate) fn sections(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.group;
    // A chat of one bot has it answer everything.
    if f.bots.len() < 2 {
        return vec![];
    }
    let mode = |key: &str, words: &str, routing: GroupRouting| choice(p, key, words, f.route.routing == routing).on_press(move |s: &mut Host| s.group.route.routing = routing);
    let mut out = vec![
        crate::botpage::labelled(p, "route", t!("group_route"), Some(t!("group_route_hint"))).child(
            row()
                .key("route-modes")
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(mode("route-all", t!("group_route_all"), GroupRouting::All))
                .child(mode("route-rules", t!("group_route_rules"), GroupRouting::Rules))
                .child(mode("route-model", t!("group_route_model"), GroupRouting::Model)),
        ),
    ];
    if !matches!(f.route.routing, GroupRouting::Rules | GroupRouting::Model) {
        return out;
    }
    let words = if f.route.routing == GroupRouting::Rules { t!("group_route_rules_hint") } else { t!("group_route_model_hint") };
    out.push(text(words).font(type_::LABEL).color(p.muted).wrap());
    let counts = (1..=most(f)).map(|n| choice(p, &format!("route-most-{n}"), &n.to_string(), f.route.max_candidates == n).on_press(move |s: &mut Host| s.group.route.max_candidates = n));
    out.push(crate::botpage::labelled(p, "route-most", t!("group_route_most"), None).child(row().key("route-counts").w_full().gap(8.0).flex_wrap().children(counts)));
    let lead = f.route.lead.as_ref().filter(|l| f.bots.contains(l));
    let named = s.store.bots().iter().filter(|b| f.bots.contains(&b.id)).map(|b| {
        let id = b.id.clone();
        choice(p, &format!("route-lead-{id}"), &b.name, lead == Some(&id)).on_press(move |s: &mut Host| s.group.route.lead = Some(id.clone()))
    });
    out.push(
        crate::botpage::labelled(p, "route-lead", t!("group_route_lead"), None).child(
            row()
                .key("route-leads")
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(choice(p, "route-lead-last", t!("group_route_lead_last"), lead.is_none()).on_press(|s: &mut Host| s.group.route.lead = None))
                .children(named),
        ),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lead_switched_off_on_the_page_is_not_sent_and_neither_is_what_every_bot_asked_leaves_unused() {
        let mut form = Form { bots: vec!["a".into(), "b".into()], ..Default::default() };
        form.route = GroupRoute { routing: GroupRouting::Rules, max_candidates: 3, lead: Some("b".into()) };
        assert_eq!(of(&form), form.route);
        form.bots.pop();
        assert_eq!(of(&form).lead, None);
        form.route.routing = GroupRouting::All;
        assert_eq!(of(&form), GroupRoute::default());
    }
}
