import OrbKit
import SwiftUI

/// The apps that can call a routine's address and their events: picking one writes the filter, and says where the
/// address goes in the app and where the secret comes from.
struct RoutineHookApps: View {
    @Binding var filter: String
    /// The app opened whose event is not picked yet.
    @State private var opened: String?

    var body: some View {
        let written = HookApp.of(filter: filter)
        let app = written?.app ?? HookApp.all.first { $0.id == opened }
        MenuRow(label: String(localized: "Called by an app"), value: app?.name ?? String(localized: "None")) {
            MenuChoice(title: String(localized: "None"), picked: app == nil) {
                opened = nil
                // Conditions of the person's own stay; only those the list wrote go with it.
                if written != nil { filter = "" }
            }
            ForEach(HookApp.all, id: \.id) { a in
                MenuChoice(title: a.name, picked: a.id == app?.id) {
                    if written?.app.id != a.id, written != nil { filter = "" }
                    opened = a.id
                }
            }
        }
        if let app {
            RowDivider()
            MenuRow(label: String(localized: "Event"), value: written.map { Self.words($0.event.id) } ?? String(localized: "All")) {
                ForEach(app.events, id: \.id) { e in
                    MenuChoice(title: Self.words(e.id), picked: written?.event == e) { filter = app.filter(for: e) }
                }
            }
            PageHint(Self.setup(app.id) + "\n" + (app.makesSecret
                ? String(localized: "\(app.name) makes the secret when you add the address there; paste it below.")
                : String(localized: "Type a secret of your own in \(app.name)'s settings and the same one below.")))
        }
    }

    /// An event's words; one with none shows its id.
    static func words(_ id: String) -> String {
        switch id {
        case "issueOpened": String(localized: "Issue opened")
        case "issueComment": String(localized: "Comment on an issue")
        case "prOpened": String(localized: "Pull request opened")
        case "prMerged": String(localized: "Pull request merged")
        case "push": String(localized: "Push")
        case "release": String(localized: "Release published")
        case "workflowFailed": String(localized: "Workflow failed")
        case "mrOpened": String(localized: "Merge request opened")
        case "mrMerged": String(localized: "Merge request merged")
        case "pipelineFailed": String(localized: "Pipeline failed")
        case "paymentSucceeded": String(localized: "Payment succeeded")
        case "paymentFailed": String(localized: "Payment failed")
        case "checkoutCompleted": String(localized: "Checkout completed")
        case "subscriptionCanceled": String(localized: "Subscription canceled")
        case "invoiceFailed": String(localized: "Invoice payment failed")
        case "orderCreated": String(localized: "Order created")
        case "orderPaid": String(localized: "Order paid")
        case "customerCreated": String(localized: "Customer created")
        case "issueCreated": String(localized: "Issue created")
        case "commentCreated": String(localized: "Comment created")
        case "alertTriggered": String(localized: "Alert triggered")
        case "incidentTriggered": String(localized: "Incident triggered")
        case "incidentEscalated": String(localized: "Incident escalated")
        case "incidentResolved": String(localized: "Incident resolved")
        case "inviteeCreated": String(localized: "Meeting booked")
        case "inviteeCanceled": String(localized: "Meeting canceled")
        case "formResponse": String(localized: "Form answered")
        default: id
        }
    }

    /// Where in the app the routine's address goes.
    static func setup(_ app: String) -> String {
        switch app {
        case "github": String(localized: "In the repository open Settings → Webhooks → Add webhook, paste the routine's address as Payload URL, choose application/json and pick the events.")
        case "gitlab": String(localized: "In the project open Settings → Webhooks → Add new webhook, paste the routine's address as URL and tick the events you want.")
        case "stripe": String(localized: "In Stripe open Developers → Webhooks → Add endpoint, paste the routine's address and pick the event.")
        case "shopify": String(localized: "In Shopify admin open Settings → Notifications → Webhooks → Create webhook, pick the event, choose JSON and paste the routine's address.")
        case "linear": String(localized: "In Linear open Settings → API → Webhooks → New webhook, paste the routine's address and tick Issues or Comments.")
        case "sentry": String(localized: "In Sentry open Settings → Developer Settings → Custom Integrations → Create New Integration (internal), paste the routine's address as Webhook URL and turn on Issue or Alert Rule Action.")
        case "pagerduty": String(localized: "In PagerDuty open Integrations → Generic Webhooks (v3) → New Webhook, paste the routine's address as Webhook URL, pick a service or the whole account and tick the events you want.")
        case "calendly": String(localized: "Calendly makes webhooks through its API on a paid plan: create a webhook subscription with the routine's address as url.")
        case "typeform": String(localized: "In the form open Connect → Webhooks → Add a webhook and paste the routine's address.")
        default: String(localized: "Paste the routine's address where the app sends its calls.")
        }
    }

    /// Whether an address reaches only the server's own computer or its network, where an app on the internet cannot
    /// call it.
    static func localOnly(_ url: URL) -> Bool {
        guard let host = url.host(percentEncoded: false)?.lowercased() else { return false }
        if host == "localhost" || host.hasSuffix(".local") || host.hasSuffix(".localhost") || host == "::1" { return true }
        let parts = host.split(separator: ".").compactMap { Int($0) }
        guard parts.count == 4, host.split(separator: ".").count == 4 else { return false }
        return parts[0] == 127 || parts[0] == 10 || (parts[0] == 192 && parts[1] == 168)
            || (parts[0] == 172 && (16...31).contains(parts[1])) || (parts[0] == 169 && parts[1] == 254)
    }
}
