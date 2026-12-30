import OrbKit
import SwiftUI

/// How much of each plan the server's bots run on is used, a bar for each of its windows.
struct PlanMeters: View {
    let store: ChatStore
    let api: Api
    /// The names of the added accounts, which only those who look after the server are given.
    @State private var names: [String: String] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 20) { meters }
            .task { names = Dictionary(((try? await api.aiAccounts()) ?? []).map { ($0.id, $0.label) }, uniquingKeysWith: { a, _ in a }) }
    }

    @ViewBuilder var meters: some View {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        ForEach(store.plans.sorted { $0.key < $1.key }, id: \.key) { account, plan in
            let windows = plan.current(now)
            if !windows.isEmpty || plan.unread != nil {
                PageSection(title: Self.title(account, names[account]),
                            footer: plan.at > 0 ? String(localized: "Last heard \(vaultWhen(plan.at))") : nil) {
                    if windows.isEmpty {
                        PageRow(label: String(localized: "Usage unknown"), detail: String(localized: "It is asked again as your bots answer."))
                    }
                    ForEach(Array(windows.enumerated()), id: \.offset) { i, w in
                        if i > 0 { RowDivider() }
                        PlanBar(window: w)
                    }
                }
            }
        }
    }

    /// The plan's name: the server's own sign-ins by their service, an added account by the name it was given.
    static func title(_ account: String, _ given: String?) -> String {
        switch account {
        case "default", "claude": String(localized: "Claude plan")
        case "codex": String(localized: "ChatGPT plan")
        case "antigravity": String(localized: "Gemini plan")
        case "opencode": String(localized: "OpenCode Go plan")
        case _ where account.hasPrefix("opencode-go"): String(localized: "OpenCode Go plan")
        default: given ?? String(localized: "Account")
        }
    }
}

/// One window of a plan: how full it is and when it starts over.
private struct PlanBar: View {
    let window: PlanWindow

    var body: some View {
        let used = min(1, max(0, window.used ?? 0))
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(verbatim: name).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                Spacer()
                Text(used >= 1 ? String(localized: "Limit reached") : String(localized: "\(window.percent)% used"))
                    .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
            ProgressView(value: used).tint(used >= 0.9 ? Palette.destructive : used >= 0.7 ? Palette.amber : Palette.success)
            if let at = window.resetsAt {
                Text("Resets \(Date(timeIntervalSince1970: TimeInterval(at) / 1000).formatted(date: .abbreviated, time: .shortened))")
                    .font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    var name: String {
        if let label = window.label { return label }
        return switch window.kind {
        case "five_hour": String(localized: "5-hour window")
        case "seven_day": String(localized: "Weekly")
        case "seven_day_opus": String(localized: "Weekly, Opus")
        case "seven_day_sonnet": String(localized: "Weekly, Sonnet")
        case "month": String(localized: "Monthly")
        default: window.kind
        }
    }
}
