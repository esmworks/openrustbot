//! Under a routine's web address: the apps that can call it and their events, so the person picks "GitHub, pull
//! request merged" rather than writing the filter, with a line on where the secret comes from; and the switch that
//! posts a call in the chat as it came, with no run.

use protocol::{HOOK_APPS, HookSign};
use rune::{El, TextStyle, col, row, text};
use rune::tok::type_;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::routine_settings::switch_card;
use crate::text::t;

/// An event's words, by its id; one the list does not name shows its id.
fn event_words(id: &str) -> String {
    match id {
        "issueOpened" => t!("hook_event_issue_opened").into(),
        "issueComment" => t!("hook_event_issue_comment").into(),
        "prOpened" => t!("hook_event_pr_opened").into(),
        "prMerged" => t!("hook_event_pr_merged").into(),
        "push" => t!("hook_event_push").into(),
        "release" => t!("hook_event_release").into(),
        "workflowFailed" => t!("hook_event_workflow_failed").into(),
        "mrOpened" => t!("hook_event_mr_opened").into(),
        "mrMerged" => t!("hook_event_mr_merged").into(),
        "pipelineFailed" => t!("hook_event_pipeline_failed").into(),
        "paymentSucceeded" => t!("hook_event_payment_succeeded").into(),
        "paymentFailed" => t!("hook_event_payment_failed").into(),
        "checkoutCompleted" => t!("hook_event_checkout_completed").into(),
        "subscriptionCanceled" => t!("hook_event_subscription_canceled").into(),
        "invoiceFailed" => t!("hook_event_invoice_failed").into(),
        "orderCreated" => t!("hook_event_order_created").into(),
        "orderPaid" => t!("hook_event_order_paid").into(),
        "customerCreated" => t!("hook_event_customer_created").into(),
        "issueCreated" => t!("hook_event_issue_created").into(),
        "commentCreated" => t!("hook_event_comment_created").into(),
        "alertTriggered" => t!("hook_event_alert_triggered").into(),
        "incidentTriggered" => t!("hook_event_incident_triggered").into(),
        "incidentEscalated" => t!("hook_event_incident_escalated").into(),
        "incidentResolved" => t!("hook_event_incident_resolved").into(),
        "inviteeCreated" => t!("hook_event_invitee_created").into(),
        "inviteeCanceled" => t!("hook_event_invitee_canceled").into(),
        "formResponse" => t!("hook_event_form_response").into(),
        other => other.to_owned(),
    }
}

/// The app chosen: the one the filter was written for, else the one the person opened.
fn chosen(s: &Host) -> Option<&'static protocol::HookApp> {
    let d = &s.routine_page.set;
    protocol::hook_app_of(&d.hook_filter.text).map(|(a, _)| a).or_else(|| HOOK_APPS.iter().find(|a| Some(a.app) == d.hook_app))
}

/// The apps, then the chosen app's events; picking one writes the filter.
pub fn picker(s: &Host, p: &Pal) -> El {
    let d = &s.routine_page.set;
    let written = protocol::hook_app_of(&d.hook_filter.text);
    let app = chosen(s);
    let mut apps = row().key("hook-apps").w_full().gap(6.0).flex_wrap();
    for a in HOOK_APPS {
        let on = app.is_some_and(|x| x.app == a.app);
        apps = apps.child(button(p, &format!("hook-app-{}", a.app), a.name, if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| {
            let set = &mut s.routine_page.set;
            set.hook_app = if set.hook_app == Some(a.app) && protocol::hook_app_of(&set.hook_filter.text).is_none() { None } else { Some(a.app) };
        }));
    }
    let mut out = col()
        .key("hook-apps-field")
        .w_full()
        .gap(8.0)
        .child(text(t!("routine_hook_apps")).font(TextStyle::new(13.0, 500.0)).color(p.muted))
        .child(apps);
    let Some(a) = app else { return out };
    let mut events = row().key("hook-events").w_full().gap(6.0).flex_wrap();
    for e in a.events {
        let on = written.is_some_and(|(x, y)| x.app == a.app && y.id == e.id);
        let (app_id, event_id) = (a.app, e.id);
        events = events.child(button(p, &format!("hook-event-{}", e.id), &event_words(e.id), if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| {
            if let Some(f) = protocol::hook_app_filter(app_id, event_id) {
                let set = &mut s.routine_page.set;
                set.hook_filter = rune::TextEdit::new(&f);
                set.hook_app = Some(app_id);
            }
        }));
    }
    let sign = match a.sign {
        HookSign::Token => t!("routine_hook_sign_token", app = a.name),
        HookSign::Secret => t!("routine_hook_sign_secret", app = a.name),
    };
    out = out.child(events).child(text(setup_words(a.app)).font(type_::LABEL).color(p.text).wrap()).child(text(sign).font(type_::LABEL).color(p.muted).wrap());
    out
}

/// Where in the app the routine's address goes.
fn setup_words(app: &str) -> &'static str {
    match app {
        "github" => t!("routine_hook_setup_github"),
        "gitlab" => t!("routine_hook_setup_gitlab"),
        "stripe" => t!("routine_hook_setup_stripe"),
        "shopify" => t!("routine_hook_setup_shopify"),
        "linear" => t!("routine_hook_setup_linear"),
        "sentry" => t!("routine_hook_setup_sentry"),
        "pagerduty" => t!("routine_hook_setup_pagerduty"),
        "calendly" => t!("routine_hook_setup_calendly"),
        "typeform" => t!("routine_hook_setup_typeform"),
        _ => t!("routine_hook_setup_other"),
    }
}

/// Whether a call is posted in the chat as it came, with no run.
pub fn post_switch(p: &Pal, on: bool) -> El {
    switch_card(p, "set-hook-post", t!("routine_hook_post"), t!("routine_hook_post_hint"), on, |d| d.hook_post = !d.hook_post)
}

/// Whether a call that repeats an alert is held back rather than run.
pub fn repeats_switch(p: &Pal, on: bool) -> El {
    switch_card(p, "set-hold-repeats", t!("routine_hold_repeats"), t!("routine_hold_repeats_hint"), on, |d| d.hold_repeats = !d.hold_repeats)
}

/// Whether a small model first asks if a run something from outside started brings anything new.
pub fn gate_switch(p: &Pal, on: bool) -> El {
    switch_card(p, "set-gate", t!("routine_gate"), t!("routine_gate_hint"), on, |d| d.checks.gate = !d.checks.gate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_in_the_list_has_words() {
        for a in HOOK_APPS {
            for e in a.events {
                assert_ne!(event_words(e.id), e.id, "{}/{}", a.app, e.id);
            }
            assert_ne!(setup_words(a.app), t!("routine_hook_setup_other"), "{}", a.app);
        }
    }
}
