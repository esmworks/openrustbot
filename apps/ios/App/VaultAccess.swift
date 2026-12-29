import OrbKit
import SwiftUI

/// Which of the vault each bot may use. A bot uses all of it until the person limits it to what they give it.
/// Like the sections below, it stays in a stack while it has nothing to show: a view with nothing in it never reads.
struct VaultBotsSection: View {
    let api: Api
    @State private var bots: [Bot] = []
    @State private var access: [String: VaultAccess] = [:]
    @State private var open: Opened?

    struct Opened: Identifiable {
        let id: String
        let name: String
    }

    var body: some View {
        // A server that cannot limit bots answers for none of them, and then the section is not there.
        VStack(spacing: 0) {
            let known = bots.filter { access[$0.id] != nil }
            if !known.isEmpty {
                PageSection(title: String(localized: "What bots may use"), footer: BotVaultPage.about) {
                    ForEach(Array(known.enumerated()), id: \.element.id) { i, bot in
                        if i > 0 { RowDivider() }
                        PageRow(label: bot.name, detail: access[bot.id].map(BotVaultPage.summary)) { open = Opened(id: bot.id, name: bot.name) }
                    }
                }
            }
        }
        .task { await load() }
        .sheet(item: $open, onDismiss: { Task { await load() } }) { bot in
            BotVaultPage(api: api, bot: bot.id, name: bot.name)
        }
    }

    func load() async {
        guard let state = try? await api.state() else { return }
        for bot in state.bots where bot.archived != true {
            access[bot.id] = try? await api.vaultAccess(bot: bot.id)
        }
        bots = state.bots
    }
}

/// The row on a bot's page that leads to its part of the vault; none on a server that cannot limit bots.
struct BotVaultRow: View {
    let api: Api
    let bot: Bot
    @State private var access: VaultAccess?
    @State private var open = false

    var body: some View {
        VStack(spacing: 0) {
            if let access {
                PageSection {
                    PageRow(label: String(localized: "Vault"), detail: BotVaultPage.summary(access)) { open = true }
                }
            }
        }
        .task { access = try? await api.vaultAccess(bot: bot.id) }
        .sheet(isPresented: $open, onDismiss: { Task { access = try? await api.vaultAccess(bot: bot.id) } }) {
            BotVaultPage(api: api, bot: bot.id, name: bot.name)
        }
    }
}

/// What one bot may use, each thing with a switch while the bot is limited.
struct BotVaultPage: View {
    let api: Api
    let bot: String
    let name: String
    @State private var access: VaultAccess?
    /// The order the list was read in, what the bot had first: a switch moves no line from under the finger.
    @State private var order: [String] = []
    @State private var find = ""
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    static var about: String {
        String(localized: "A bot uses your whole vault when it works for you, until you limit it to what you give it. This is about your chats only: someone else's chats with the same bot use their own vault.")
    }

    static func summary(_ access: VaultAccess) -> String {
        if !access.limited { return String(localized: "Uses your whole vault") }
        let given = access.items.filter { $0.granted && $0.server != true }.count
        return given == 0 ? String(localized: "Nothing given") : String(localized: "Uses what you gave it: \(given)")
    }

    var body: some View {
        NavigationStack {
            Page(title: name) {
                if let access {
                    PageSection(footer: String(localized: "It also has what it asks you for and you keep. The rest of your vault is out of its reach.")) {
                        ToggleRow(label: String(localized: "Only what I give it"), isOn: Binding(get: { access.limited }, set: { on in
                            change { try await api.limitVault(bot: bot, limited: on) }
                        }))
                    }
                    if access.limited { own(access) }
                    let shared = access.items.filter { $0.server == true }
                    if !shared.isEmpty {
                        PageSection(title: String(localized: "From the server's vault")) {
                            ForEach(Array(shared.enumerated()), id: \.element.item) { i, item in
                                if i > 0 { RowDivider() }
                                PageRow(label: Self.label(item), detail: Self.detail(item))
                            }
                        }
                    }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task { change { try await api.vaultAccess(bot: bot) } }
    }

    @ViewBuilder func own(_ access: VaultAccess) -> some View {
        let all = access.items.filter { $0.server != true }.sorted { place($0) < place($1) }
        let shown = find.isEmpty ? all : all.filter { $0.name.localizedStandardContains(find) || ($0.place ?? "").localizedStandardContains(find) }
        PageSection(title: String(localized: "Your vault")) {
            if all.count > 6 {
                VaultFieldRow(label: String(localized: "Search"), text: $find)
                RowDivider()
            }
            if shown.isEmpty { PageRow(label: all.isEmpty ? String(localized: "Your vault is empty.") : String(localized: "No matching entries.")) }
            LazyVStack(spacing: 0) {
                ForEach(Array(shown.enumerated()), id: \.element.item) { i, item in
                    if i > 0 { RowDivider() }
                    VaultGiveRow(label: Self.label(item), detail: Self.detail(item), on: item.granted) { on in
                        change { try await api.giveVaultItem(bot: bot, kind: item.kind, item: item.item, on) }
                    }
                }
            }
        }
    }

    func place(_ item: VaultAccessItem) -> Int { order.firstIndex(of: item.item) ?? order.count }

    static func label(_ item: VaultAccessItem) -> String { item.kind == .login ? item.place ?? item.name : item.name }

    static func detail(_ item: VaultAccessItem) -> String {
        let until = item.expiresAt.map { at in
            let day = Date(timeIntervalSince1970: Double(at) / 1000).formatted(date: .abbreviated, time: .shortened)
            return String(localized: "until \(day)")
        }
        return [vaultKindName(item.kind), item.kind == .login ? item.name : item.place, until].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    func change(_ work: @escaping () async throws -> VaultAccess) {
        Task {
            do {
                let now = try await work()
                if access == nil { order = now.items.filter(\.granted).map(\.item) + now.items.filter { !$0.granted }.map(\.item) }
                access = now
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

func vaultKindName(_ kind: VaultKind) -> String {
    switch kind {
    case .login: String(localized: "Sign-in")
    case .card: String(localized: "Payment card")
    case .contact: String(localized: "Contact details")
    case .manager: String(localized: "Password manager")
    default: String(localized: "API key")
    }
}

/// A thing or a bot, with a switch for whether one has the other.
struct VaultGiveRow: View {
    let label: String
    let detail: String?
    let on: Bool
    let give: (Bool) -> Void

    var body: some View {
        Toggle(isOn: Binding(get: { on }, set: give)) {
            VStack(alignment: .leading, spacing: 2) {
                Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                if let detail, !detail.isEmpty { Text(detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(2) }
            }
        }
        .tint(Palette.brand)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
    }
}

/// The server's own vault, for those who look after the server, and which bots each thing in it was given to.
struct ServerVaultSection: View {
    let api: Api
    @State private var vault: ServerVault?
    @State private var open: Kept?
    @State private var addingKey = false
    @State private var addingLogin = false

    /// A key or a sign-in, as its row shows it.
    struct Kept: Identifiable {
        let kind: VaultKind
        let id: String
        let label: String
        let detail: String
    }

    static func kept(_ vault: ServerVault) -> [Kept] {
        vault.keys.map { Kept(kind: .key, id: $0.id, label: $0.name, detail: $0.origin) } + vault.logins.map { Kept(kind: .login, id: $0.id, label: $0.site, detail: $0.username) }
    }

    var body: some View {
        // Refused to everyone else, for whom the section is not there.
        VStack(spacing: 0) {
            if let vault {
                PageSection(
                    title: String(localized: "The server's vault"),
                    footer: String(localized: "Keys and sign-ins kept once for the bots that need them. A bot uses one only after you give it, and then everyone who talks to that bot does so through it. No one sees the values, you included.")
                ) {
                    ForEach(Self.kept(vault)) { item in
                        PageRow(label: item.label, detail: item.detail + " · " + given(vault, item)) { open = item }
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Add key"), symbol: .plus) { addingKey = true }
                    RowDivider()
                    PageRow(label: String(localized: "Add sign-in"), symbol: .plus) { addingLogin = true }
                }
            }
        }
        .task { await load() }
        .sheet(item: $open, onDismiss: { Task { await load() } }) { item in ServerVaultItemPage(api: api, item: item) }
        .sheet(isPresented: $addingKey) { VaultKeySheet(api: api, forServer: true) { await load() } }
        .sheet(isPresented: $addingLogin) { VaultLoginSheet(api: api, editing: nil, forServer: true) { await load() } }
    }

    func given(_ vault: ServerVault, _ item: Kept) -> String {
        let bots = vault.bots.filter { $0.items.contains(item.id) }.map(\.name)
        return bots.isEmpty ? String(localized: "given to no bot") : String(localized: "given to \(bots.joined(separator: ", "))")
    }

    func load() async { vault = try? await api.serverVault() }
}

/// One thing of the server's vault: the bots that may use it, and removing it.
private struct ServerVaultItemPage: View {
    let api: Api
    let item: ServerVaultSection.Kept
    @State private var vault: ServerVault?
    @State private var find = ""
    @State private var removing = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: item.label) {
                if let vault {
                    PageSection(title: String(localized: "Bots that may use it")) {
                        if vault.bots.count > 6 {
                            VaultFieldRow(label: String(localized: "Search"), text: $find)
                            RowDivider()
                        }
                        let shown = find.isEmpty ? vault.bots : vault.bots.filter { $0.name.localizedStandardContains(find) || ($0.owner ?? "").localizedStandardContains(find) }
                        ForEach(Array(shown.enumerated()), id: \.element.bot) { i, bot in
                            if i > 0 { RowDivider() }
                            VaultGiveRow(label: bot.name, detail: bot.owner, on: bot.items.contains(item.id)) { on in
                                run { self.vault = try await api.giveServerVaultItem(bot: bot.bot, kind: item.kind, item: item.id, on) }
                            }
                        }
                    }
                    PageSection { PageRow(label: String(localized: "Remove"), symbol: .trash, destructive: true) { removing = true } }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .confirmationDialog(String(localized: "Remove from the server's vault"), isPresented: $removing, titleVisibility: .visible) {
                Button("Remove", role: .destructive) {
                    run {
                        try await api.deleteServerVaultItem(kind: item.kind, item: item.id)
                        dismiss()
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Delete \(item.label) from the server's vault? The bots it was given to can no longer use it.")
            }
        }
        .task { run { vault = try await api.serverVault() } }
    }

    func run(_ work: @escaping () async throws -> Void) {
        Task {
            do {
                try await work()
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// What bots used lately and where it went: of the person's vault, and of the server's for those who look after it.
struct VaultUsesSection: View {
    let api: Api
    @State private var uses: [VaultUse] = []
    @State private var all = false

    var body: some View {
        VStack(spacing: 0) {
            if !uses.isEmpty {
                PageSection(title: String(localized: "Used lately"), footer: String(localized: "What bots used from the vault and where it went, kept for 90 days.")) {
                    ForEach(Array((all ? uses : Array(uses.prefix(6))).enumerated()), id: \.offset) { i, use in
                        if i > 0 { RowDivider() }
                        PageRow(label: use.kind == .login || use.name.isEmpty ? use.place : use.name, detail: detail(use))
                    }
                    if uses.count > 6 {
                        RowDivider()
                        PageRow(label: all ? String(localized: "Show fewer") : String(localized: "Show all uses (\(uses.count))")) { all.toggle() }
                    }
                }
            }
        }
        .task {
            let mine = (try? await api.vaultUses())?.uses ?? []
            let server = (try? await api.serverVaultUses())?.uses ?? []
            uses = (mine + server).sorted { $0.at > $1.at }
        }
    }

    func detail(_ use: VaultUse) -> String {
        let when = Date(timeIntervalSince1970: Double(use.at) / 1000).formatted(.relative(presentation: .named))
        return [vaultKindName(use.kind), use.kind == .login ? use.name : use.place, use.botName, use.person, when].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}
