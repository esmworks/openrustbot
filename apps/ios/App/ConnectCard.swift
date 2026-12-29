import OrbKit
import SwiftUI

/// The card a bot shows when it needs a service the person has not connected: the service, what the bot needs it
/// for, and how to connect it here. Once the person connects it and the bot may use it, the server wakes the bot to go
/// on and marks the card connected.
struct ConnectCard: View {
    let spec: CardSpecConnect
    let api: Api
    @State private var list: Connections?
    @State private var connecting: CatalogConnection?
    @State private var problem: String?
    @State private var byCode: Connection?
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase

    /// The person's accounts of the service.
    var accounts: [Connection] { (list?.connections ?? []).filter { $0.catalog == spec.service } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                ServiceLogo(id: spec.service, name: spec.name, size: 40)
                VStack(alignment: .leading, spacing: 2) {
                    Text(spec.name).font(.system(size: 17, weight: .semibold))
                    Text(spec.why).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                }
                Spacer(minLength: 0)
            }
            action
            if let problem { Text(problem).font(.system(size: 14)).foregroundStyle(Palette.mutedText) }
        }
        .task { await load() }
        // A sign-in finishes in the browser; the card looks again when the person comes back.
        .onChange(of: scenePhase) { if scenePhase == .active { Task { await load() } } }
        .sheet(item: $connecting) { entry in
            ConnectSheet(api: api, entry: entry, redirect: list?.redirectUrl ?? "") { Task { await load() } }
        }
        .sheet(item: $byCode) { account in
            CodeSignInSheet(api: api, connection: account) { Task { await load() } }
        }
    }

    // A connected account the bot may not use has no button here: it is given to the bot under Keşfet › Bağlantılar.
    @ViewBuilder var action: some View {
        if spec.connected == true {
            Label(String(localized: "Connected"), glyph: .circleCheck).font(.system(size: 15)).foregroundStyle(Palette.success)
        } else if let account = accounts.first(where: { $0.status != .connected && $0.auth == .oauth }) {
            Button(String(localized: "Sign in")) {
                if account.byCode == .only {
                    byCode = account
                    return
                }
                Task {
                    do { openURL(try await api.signInConnection(account.id)) } catch { problem = error.localizedDescription }
                }
            }
            .buttonStyle(PrimaryButton())
        } else if accounts.isEmpty, let entry = list?.catalog.first(where: { $0.id == spec.service }) {
            Button(String(localized: "Connect")) { connecting = entry }.buttonStyle(PrimaryButton())
        }
    }

    func load() async {
        do {
            list = try await api.connections()
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }
}
