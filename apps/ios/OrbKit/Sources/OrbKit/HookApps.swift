import Foundation

/// Apps that call a web address when something happens in them, and the events of each a routine can start on, so the
/// person picks "GitHub, pull request merged" rather than writing the conditions. The list is the server's; a test
/// holds the two to the same words, since the server reads the conditions.
public struct HookApp: Sendable, Equatable {
    public struct Event: Sendable, Equatable {
        /// Stable, for the filter's first line.
        public let id: String
        public let filter: String
    }

    public let id: String
    public let name: String
    /// The app makes the secret its calls are signed with; otherwise the person types one of their own into it.
    public let makesSecret: Bool
    public let events: [Event]

    /// The filter for one of the app's events. Its first line names both, so the routine shows which it is.
    public func filter(for event: Event) -> String { "# app:\(id)/\(event.id)\n\(event.filter)" }

    /// The app and event a filter was written for, while its conditions are still the list's own; none once the
    /// person changed them, or for conditions of their own.
    public static func of(filter: String) -> (app: HookApp, event: Event)? {
        let lines = filter.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard let first = lines.first, first.hasPrefix("# app:") else { return nil }
        let names = first.dropFirst("# app:".count).trimmingCharacters(in: .whitespaces).split(separator: "/", maxSplits: 1).map(String.init)
        guard names.count == 2, let app = all.first(where: { $0.id == names[0] }),
              let event = app.events.first(where: { $0.id == names[1] }),
              Array(lines.dropFirst()) == event.filter.split(separator: "\n").map(String.init) else { return nil }
        return (app, event)
    }

    public static let all: [HookApp] = [
        HookApp(id: "github", name: "GitHub", makesSecret: false, events: [
            Event(id: "issueOpened", filter: "event=issues\naction=opened"),
            Event(id: "issueComment", filter: "event=issue_comment\naction=created"),
            Event(id: "prOpened", filter: "event=pull_request\naction=opened"),
            Event(id: "prMerged", filter: "event=pull_request\naction=closed\npull_request.merged=true"),
            Event(id: "push", filter: "event=push"),
            Event(id: "release", filter: "event=release\naction=published"),
            Event(id: "workflowFailed", filter: "event=workflow_run\naction=completed\nworkflow_run.conclusion=failure"),
        ]),
        HookApp(id: "gitlab", name: "GitLab", makesSecret: false, events: [
            Event(id: "issueOpened", filter: "object_kind=issue\nobject_attributes.action=open"),
            Event(id: "mrOpened", filter: "object_kind=merge_request\nobject_attributes.action=open"),
            Event(id: "mrMerged", filter: "object_kind=merge_request\nobject_attributes.action=merge"),
            Event(id: "push", filter: "object_kind=push"),
            Event(id: "pipelineFailed", filter: "object_kind=pipeline\nobject_attributes.status=failed"),
        ]),
        HookApp(id: "stripe", name: "Stripe", makesSecret: true, events: [
            Event(id: "paymentSucceeded", filter: "type=payment_intent.succeeded"),
            Event(id: "paymentFailed", filter: "type=payment_intent.payment_failed"),
            Event(id: "checkoutCompleted", filter: "type=checkout.session.completed"),
            Event(id: "subscriptionCanceled", filter: "type=customer.subscription.deleted"),
            Event(id: "invoiceFailed", filter: "type=invoice.payment_failed"),
        ]),
        HookApp(id: "shopify", name: "Shopify", makesSecret: true, events: [
            Event(id: "orderCreated", filter: "event=orders/create"),
            Event(id: "orderPaid", filter: "event=orders/paid"),
            Event(id: "customerCreated", filter: "event=customers/create"),
        ]),
        HookApp(id: "linear", name: "Linear", makesSecret: true, events: [
            Event(id: "issueCreated", filter: "type=Issue\naction=create"),
            Event(id: "commentCreated", filter: "type=Comment\naction=create"),
        ]),
        HookApp(id: "sentry", name: "Sentry", makesSecret: true, events: [
            Event(id: "issueCreated", filter: "event=issue\naction=created"),
            Event(id: "alertTriggered", filter: "event=event_alert\naction=triggered"),
        ]),
        HookApp(id: "pagerduty", name: "PagerDuty", makesSecret: true, events: [
            Event(id: "incidentTriggered", filter: "event.event_type=incident.triggered"),
            Event(id: "incidentEscalated", filter: "event.event_type=incident.escalated"),
            Event(id: "incidentResolved", filter: "event.event_type=incident.resolved"),
        ]),
        HookApp(id: "calendly", name: "Calendly", makesSecret: false, events: [
            Event(id: "inviteeCreated", filter: "event=invitee.created"),
            Event(id: "inviteeCanceled", filter: "event=invitee.canceled"),
        ]),
        HookApp(id: "typeform", name: "Typeform", makesSecret: false, events: [
            Event(id: "formResponse", filter: "event_type=form_response"),
        ]),
    ]
}
