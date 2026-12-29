import OrbKit
import SwiftUI
import UIKit

private func dollars(_ amount: Double) -> String { amount.formatted(.currency(code: "USD")) }

/// What was spent in the last 30 days, today and this month against the limits, and for those who look after the
/// server, the limits themselves.
struct UsageSettings: View {
    let store: ChatStore
    let api: Api
    let manages: Bool
    @State private var report: UsageReport?
    @State private var problem: String?

    var body: some View {
        PageSection(footer: report.map { $0.everyone ? String(localized: "Everyone's spending on this server.") : String(localized: "Your own spending.") }) {
            if let report {
                PageRow(label: String(localized: "Today"), value: spent(report.today))
                RowDivider()
                PageRow(label: String(localized: "This month"), value: spent(report.month))
                RowDivider()
                PageRow(label: String(localized: "Last 30 days"), value: dollars(report.total.costUsd),
                        detail: String(localized: "\(Int(report.total.turns)) turns"))
                if let plans = report.plans, plans.monthUsd > 0 {
                    RowDivider()
                    PageRow(label: String(localized: "Worth of the plans this month"), value: dollars(plans.monthUsd),
                            detail: plans.feeUsd.map { String(localized: "At API prices; the plans cost \(dollars($0))") } ?? String(localized: "At API prices"))
                }
            } else {
                PageRow(label: problem ?? String(localized: "Loading…"))
            }
        }
        .task {
            do { report = try await api.usage(days: 30) } catch { problem = error.localizedDescription }
        }
        if manages {
            SpendingLimitCard(api: api)
        }
        if let bots = report?.bots, !bots.isEmpty {
            PageSection(title: String(localized: "By bot")) {
                ForEach(Array(bots.prefix(10).enumerated()), id: \.element.bot) { i, b in
                    if i > 0 { RowDivider() }
                    PageRow(label: store.bots.first { $0.id == b.bot }?.name ?? String(localized: "Deleted bot"), value: dollars(b.costUsd))
                }
            }
        }
        if let models = report?.models, !models.isEmpty {
            PageSection(title: String(localized: "By model")) {
                ForEach(Array(models.prefix(10).enumerated()), id: \.offset) { i, m in
                    if i > 0 { RowDivider() }
                    PageRow(label: m.model, value: dollars(m.costUsd), detail: m.engine)
                }
            }
        }
    }

    /// What was spent, and of how much when there is a limit.
    func spent(_ s: Spend) -> String {
        guard let limit = s.limitUsd, limit > 0 else { return dollars(s.costUsd) }
        return String(localized: "\(dollars(s.costUsd)) of \(dollars(limit))")
    }
}

/// How this phone reaches the server: its address, the other servers the phone knows, the openrustbot.com account,
/// the devices signed in to the server, and removing the server from the phone.
struct ConnectionSettings: View {
    let server: SavedServer
    let api: Api
    let me: Person?
    let open: (MainView.Route) -> Void
    let signOut: () -> Void
    @Environment(Phone.self) private var phone
    @State private var asking = false
    @State private var adding = false
    @State private var sessions: [ServerSession]?
    @State private var sessionsProblem: String?

    var body: some View {
        PageSection(title: String(localized: "Open server")) {
            PageRow(label: String(localized: "Address"), value: server.place)
            if let me {
                RowDivider()
                PageRow(label: String(localized: "Person"), value: me.name)
            }
        }
        PageSection(
            title: String(localized: "Servers"),
            footer: String(localized: "Each server keeps its own bots and chats; this phone shows one at a time.")
        ) {
            ForEach(phone.list.servers) { s in
                PageRow(label: s.name, value: s.id == server.id ? String(localized: "Current") : nil, detail: s.place == s.name ? nil : s.place,
                        symbol: s.relayed == nil ? .server : .globe) {
                    phone.open(s.id)
                }
                RowDivider()
            }
            PageRow(label: String(localized: "Add a server"), symbol: .plus) { adding = true }
            RowDivider()
            PageRow(label: "openrustbot.com", symbol: .userRound) { open(.account) }
        }
        PageSection(
            title: String(localized: "Signed-in devices"),
            footer: String(localized: "A device signed out here must be connected again before it reaches the server.")
        ) {
            if let sessionsProblem {
                PageRow(label: sessionsProblem)
            } else if sessions == nil {
                PageRow(label: String(localized: "Loading…"))
            } else if sessions?.isEmpty == true {
                PageRow(label: String(localized: "No device is signed in."))
            }
            ForEach(Array((sessions ?? []).enumerated()), id: \.element.id) { i, s in
                if i > 0 { RowDivider() }
                if s.current {
                    PageRow(label: s.device, value: String(localized: "This device"))
                } else {
                    PageRow(label: s.device, detail: String(localized: "Last seen \(Date(timeIntervalSince1970: TimeInterval(s.lastSeenAt) / 1000).formatted(date: .abbreviated, time: .shortened))"))
                        .swipeToDelete(String(localized: "Sign out")) { end(s) }
                }
            }
        }
        .task { await loadSessions() }
        SecondFactorSection(api: api)
        PageSection(footer: server.relayed == nil
            ? String(localized: "To connect again, show a new QR code on the desktop.")
            : String(localized: "The server stays on your openrustbot.com account; you can open it here again.")) {
            PageRow(label: String(localized: "Remove this server from the phone"), symbol: .logOut, destructive: true) {
                asking = true
            }
        }
        .confirmationDialog(String(localized: "Remove this server from the phone"), isPresented: $asking, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { signOut() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This device's session on the server ends, and what the phone kept of its chats is deleted.")
        }
        .sheet(isPresented: $adding) {
            PairView(problem: phone.problem, account: { adding = false; open(.account) }) { code in
                await phone.pair(code)
                if phone.problem == nil { adding = false }
            } manual: {
                phone.add(.direct($0))
                adding = false
            }
        }
    }

    func loadSessions() async {
        do {
            sessions = try await api.sessions().sorted { $0.current != $1.current ? $0.current : $0.lastSeenAt > $1.lastSeenAt }
            sessionsProblem = nil
        } catch {
            sessionsProblem = error.localizedDescription
        }
    }

    func end(_ session: ServerSession) {
        Task {
            do {
                try await api.signOut(session: session.id)
                await loadSessions()
            } catch {
                sessionsProblem = error.localizedDescription
            }
        }
    }
}

/// Which app this is: its version, where it is made, and its license.
struct AboutSettings: View {
    var version: String {
        let info = Bundle.main.infoDictionary
        let short = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return build.isEmpty ? short : "\(short) (\(build))"
    }

    var body: some View {
        VStack(spacing: 8) {
            if let logo = UIImage(named: "logo") {
                Image(uiImage: logo).resizable().scaledToFit().frame(width: 72, height: 72)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            }
            Text(verbatim: "OpenRustBot").font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
            Text(verbatim: version).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 8)
        PageSection(footer: String(localized: "OpenRustBot is open source under the MIT license.")) {
            PageRow(label: "openrustbot.com", symbol: .globe) { visit("https://openrustbot.com") }
            RowDivider()
            PageRow(label: String(localized: "Source code"), symbol: .externalLink) { visit("https://github.com/esmworks/openrustbot") }
        }
    }

    func visit(_ address: String) {
        if let url = URL(string: address) { UIApplication.shared.open(url) }
    }
}
