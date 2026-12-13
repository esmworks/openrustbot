//! Apps that call a web address when something happens in them, and the events of each a routine can start on: the
//! person picks an app and an event, and the routine's call filter is written for it, its first line naming them.
//! Each app also says how it proves a call is its own:
//!
//! - `Token`: the person types a secret of their own into the app; the routine's call secret is that secret.
//! - `Secret`: the app makes the secret; the person pastes it into the routine, which then turns away every call not
//!   signed with it.
//!
//! GitHub, GitLab, Shopify and Sentry name the event in a header, which a filter reads as `event`.

/// How an app proves a call is its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookSign {
    Token,
    Secret,
}

/// One event of an app: its id (stable, for the filter's first line) and the filter's conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEvent {
    pub id: &'static str,
    pub filter: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookApp {
    pub app: &'static str,
    pub name: &'static str,
    pub sign: HookSign,
    pub events: &'static [HookEvent],
}

const fn e(id: &'static str, filter: &'static str) -> HookEvent {
    HookEvent { id, filter }
}

pub const HOOK_APPS: &[HookApp] = &[
    HookApp {
        app: "github",
        name: "GitHub",
        sign: HookSign::Token,
        events: &[
            e("issueOpened", "event=issues\naction=opened"),
            e("issueComment", "event=issue_comment\naction=created"),
            e("prOpened", "event=pull_request\naction=opened"),
            e("prMerged", "event=pull_request\naction=closed\npull_request.merged=true"),
            e("push", "event=push"),
            e("release", "event=release\naction=published"),
            e("workflowFailed", "event=workflow_run\naction=completed\nworkflow_run.conclusion=failure"),
        ],
    },
    HookApp {
        app: "gitlab",
        name: "GitLab",
        sign: HookSign::Token,
        events: &[
            e("issueOpened", "object_kind=issue\nobject_attributes.action=open"),
            e("mrOpened", "object_kind=merge_request\nobject_attributes.action=open"),
            e("mrMerged", "object_kind=merge_request\nobject_attributes.action=merge"),
            e("push", "object_kind=push"),
            e("pipelineFailed", "object_kind=pipeline\nobject_attributes.status=failed"),
        ],
    },
    HookApp {
        app: "stripe",
        name: "Stripe",
        sign: HookSign::Secret,
        events: &[
            e("paymentSucceeded", "type=payment_intent.succeeded"),
            e("paymentFailed", "type=payment_intent.payment_failed"),
            e("checkoutCompleted", "type=checkout.session.completed"),
            e("subscriptionCanceled", "type=customer.subscription.deleted"),
            e("invoiceFailed", "type=invoice.payment_failed"),
        ],
    },
    HookApp {
        app: "shopify",
        name: "Shopify",
        sign: HookSign::Secret,
        events: &[e("orderCreated", "event=orders/create"), e("orderPaid", "event=orders/paid"), e("customerCreated", "event=customers/create")],
    },
    HookApp {
        app: "linear",
        name: "Linear",
        sign: HookSign::Secret,
        events: &[e("issueCreated", "type=Issue\naction=create"), e("commentCreated", "type=Comment\naction=create")],
    },
    HookApp {
        app: "sentry",
        name: "Sentry",
        sign: HookSign::Secret,
        events: &[e("issueCreated", "event=issue\naction=created"), e("alertTriggered", "event=event_alert\naction=triggered")],
    },
    HookApp {
        app: "pagerduty",
        name: "PagerDuty",
        sign: HookSign::Secret,
        events: &[
            e("incidentTriggered", "event.event_type=incident.triggered"),
            e("incidentEscalated", "event.event_type=incident.escalated"),
            e("incidentResolved", "event.event_type=incident.resolved"),
        ],
    },
    HookApp {
        app: "calendly",
        name: "Calendly",
        sign: HookSign::Token,
        events: &[e("inviteeCreated", "event=invitee.created"), e("inviteeCanceled", "event=invitee.canceled")],
    },
    HookApp { app: "typeform", name: "Typeform", sign: HookSign::Token, events: &[e("formResponse", "event_type=form_response")] },
];

/// The filter for one app's event, its first line naming them so the routine shows which it is.
pub fn hook_app_filter(app: &str, event: &str) -> Option<String> {
    let a = HOOK_APPS.iter().find(|a| a.app == app)?;
    let e = a.events.iter().find(|e| e.id == event)?;
    Some(format!("# app:{}/{}\n{}", a.app, e.id, e.filter))
}

/// Which app and event a filter was written for, while its conditions are still the catalog's; none once the person
/// changed them, or for a filter of their own.
pub fn hook_app_of(filter: &str) -> Option<(&'static HookApp, &'static HookEvent)> {
    let mut lines = filter.lines().map(str::trim).filter(|l| !l.is_empty());
    let (app, event) = lines.next()?.strip_prefix("# app:")?.trim().split_once('/')?;
    let a = HOOK_APPS.iter().find(|a| a.app == app)?;
    let e = a.events.iter().find(|e| e.id == event)?;
    let rest: Vec<&str> = lines.collect();
    let want: Vec<&str> = e.filter.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    (rest == want).then_some((a, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_written_from_the_list_names_its_app_until_it_is_changed() {
        let f = hook_app_filter("github", "prMerged").unwrap();
        assert!(f.starts_with("# app:github/prMerged\n"));
        assert_eq!(hook_app_of(&f).map(|(a, e)| (a.name, e.id)), Some(("GitHub", "prMerged")));
        assert_eq!(hook_app_of(&format!("{f}\nrepository.name=site")), None);
        assert_eq!(hook_app_of("action=opened"), None);
        assert_eq!(hook_app_filter("github", "nothing"), None);
        let ids: Vec<&str> = HOOK_APPS.iter().map(|a| a.app).collect();
        let mut sorted = ids.clone();
        sorted.dedup();
        assert_eq!(ids.len(), sorted.len());
    }
}
