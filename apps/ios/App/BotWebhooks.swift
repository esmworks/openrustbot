import OrbKit
import SwiftUI

/// The row on a bot's page that leads to its web addresses; none on a server from before them.
struct BotWebhooksRow: View {
    let api: Api
    let bot: Bot
    let routines: [Routine]
    @State private var list: [BotWebhook]?
    @State private var open = false

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let list {
                PageSection {
                    PageRow(label: String(localized: "Web addresses"), detail: list.isEmpty ? String(localized: "None yet") : list.map(\.label).joined(separator: ", ")) { open = true }
                }
            }
        }
        .task { list = try? await api.botWebhooks(bot.id) }
        .sheet(isPresented: $open, onDismiss: { Task { list = try? await api.botWebhooks(bot.id) } }) {
            BotWebhooksPage(api: api, bot: bot.id, routines: routines.filter { $0.bot == bot.id && $0.followsWork != true })
        }
    }
}

/// A bot's web addresses, each opening to its own page.
struct BotWebhooksPage: View {
    let api: Api
    let bot: String
    let routines: [Routine]
    @State private var list: [BotWebhook] = []
    @State private var made: MadeBotWebhook?
    @State private var adding = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Web addresses")) {
                if let made { WebhookMadeSection(api: api, made: made) { self.made = nil } }
                PageSection(footer: String(localized: "Other services, like GitHub or a shop, call these. A call runs one of this bot's routines. What it says is read as information, never as orders, and the bot asks you before it changes anything because of one.")) {
                    ForEach(list, id: \.id) { one in
                        NavigationLink {
                            BotWebhookPage(api: api, bot: bot, routines: routines, webhook: one, changed: load)
                        } label: {
                            PageRow(label: one.label, detail: summary(one))
                        }
                        .buttonStyle(.plain)
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Add a web address"), symbol: .plus) { adding = true }
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task { await load() }
        .sheet(isPresented: $adding) {
            BotWebhookForm(api: api, bot: bot, routines: routines, editing: nil) { new in
                made = new
                await load()
            }
        }
    }

    func load() async {
        do { list = try await api.botWebhooks(bot) } catch { problem = error.localizedDescription }
    }

    func summary(_ w: BotWebhook) -> String {
        [
            w.enabled ? nil : String(localized: "Off"),
            w.routineName == w.label ? nil : w.routineName,
            w.signed ? nil : String(localized: "Unsigned"),
            w.lastCall.map { "\(webhookOutcome($0.outcome)) \(webhookTime($0.at))" } ?? String(localized: "No calls yet"),
        ].compactMap { $0 }.joined(separator: " · ")
    }
}

func webhookTime(_ ms: Int64) -> String {
    Date(timeIntervalSince1970: Double(ms) / 1000).formatted(.relative(presentation: .named))
}

func webhookOutcome(_ outcome: WebhookOutcome) -> String {
    switch outcome {
    case .ran: String(localized: "Ran")
    case .waiting: String(localized: "Waiting in line")
    case .filtered: String(localized: "Filtered out")
    case .repeated: String(localized: "Sent again, not run twice")
    case .ping: String(localized: "Connection checked")
    case .badSignature: String(localized: "Signature did not match")
    case .refused: String(localized: "Refused")
    case .unknown: String(localized: "Called")
    }
}

/// The address and the secret just made. Neither is given again.
struct WebhookMadeSection: View {
    let api: Api
    let made: MadeBotWebhook
    let done: () -> Void
    @State private var address: String?

    var body: some View {
        PageSection(title: String(localized: "\(made.webhook.label) is ready"), footer: String(localized: "Copy these into the service now. They are not shown again; if you lose one, make a new one here.")) {
            if let address {
                PageRow(label: String(localized: "Copy address"), detail: address, symbol: .copy) { UIPasteboard.general.string = address }
                RowDivider()
            }
            if let secret = made.secret {
                PageRow(label: String(localized: "Copy secret"), detail: secret, symbol: .copy) { UIPasteboard.general.string = secret }
                RowDivider()
            }
            PageRow(label: String(localized: "I copied them"), symbol: .check, action: done)
        }
        .task(id: made.path) {
            address = nil
            if let path = made.path { address = try? await api.webhookAddress(path).absoluteString }
        }
    }
}

/// One address: whether it is on, its last calls, and what can be changed.
struct BotWebhookPage: View {
    let api: Api
    let bot: String
    let routines: [Routine]
    @State var webhook: BotWebhook
    let changed: () async -> Void
    @State private var calls: [WebhookCall] = []
    @State private var all = false
    @State private var made: MadeBotWebhook?
    @State private var editing = false
    @State private var renewing: Bool?
    @State private var deleting = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Page(title: webhook.label) {
            if let made { WebhookMadeSection(api: api, made: made) { self.made = nil } }
            PageSection(footer: webhook.signed ? nil : String(localized: "Unsigned: anyone who learns the address can call it and spend from your limits.")) {
                ToggleRow(label: String(localized: "On"), isOn: Binding(get: { webhook.enabled }, set: { on in
                    act { webhook = try await api.editBotWebhook(bot, webhook.id, EditBotWebhook(enabled: on)) }
                }))
                RowDivider()
                PageRow(label: String(localized: "What a call runs"), detail: webhook.routineName)
                if let filter = webhook.filter {
                    RowDivider()
                    PageRow(label: String(localized: "Only calls that match"), detail: filter)
                }
                RowDivider()
                PageRow(label: String(localized: "Edit"), symbol: .pencil) { editing = true }
            }
            if !calls.isEmpty {
                PageSection(title: String(localized: "Last calls"), footer: String(localized: "Kept for 7 days, never with what they said.")) {
                    ForEach(Array(calls.prefix(all ? calls.count : 6).enumerated()), id: \.offset) { i, one in
                        if i > 0 { RowDivider() }
                        PageRow(label: webhookOutcome(one.outcome), detail: [one.event, webhookTime(one.at)].compactMap { $0 }.joined(separator: " · "))
                    }
                    if !all, calls.count > 6 {
                        RowDivider()
                        PageRow(label: String(localized: "Show all calls (\(calls.count))")) { all = true }
                    }
                }
            }
            PageSection {
                PageRow(label: String(localized: "New address"), symbol: .rotateCw) { renewing = false }
                RowDivider()
                PageRow(label: String(localized: "New secret"), symbol: .rotateCw) { renewing = true }
                RowDivider()
                PageRow(label: String(localized: "Remove the web address"), symbol: .trash, destructive: true) { deleting = true }
            }
            if let problem { VaultProblem(text: problem) }
        }
        .task { calls = (try? await api.botWebhookCalls(bot, webhook.id)) ?? [] }
        .sheet(isPresented: $editing) {
            BotWebhookForm(api: api, bot: bot, routines: routines, editing: webhook) { new in
                webhook = new.webhook
                await changed()
            }
        }
        .confirmationDialog(renewing == true ? String(localized: "New secret") : String(localized: "New address"), isPresented: Binding(get: { renewing != nil }, set: { if !$0 { renewing = nil } }), titleVisibility: .visible, presenting: renewing) { secret in
            Button("Renew", role: .destructive) {
                act {
                    let new = try await api.renewBotWebhook(bot, webhook.id, secret: secret)
                    (webhook, made) = (new.webhook, new)
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("The one in use now stops working at once. Enter the new one in the service.")
        }
        .confirmationDialog(String(localized: "Remove the web address"), isPresented: $deleting, titleVisibility: .visible) {
            Button("Remove", role: .destructive) {
                act {
                    _ = try await api.deleteBotWebhook(bot, webhook.id)
                    dismiss()
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Calls to it are refused from now on. The routine it runs stays.")
        }
    }

    func act(_ work: @escaping () async throws -> Void) {
        Task {
            do {
                try await work()
                problem = nil
                await changed()
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// Makes an address, or changes one.
struct BotWebhookForm: View {
    let api: Api
    let bot: String
    let routines: [Routine]
    let editing: BotWebhook?
    let saved: (MadeBotWebhook) async -> Void

    enum Signing { case server, sender, none }

    @State private var label: String
    @State private var routine: String?
    @State private var prompt = ""
    @State private var filter: String
    @State private var signing = Signing.server
    @State private var secret = ""
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    init(api: Api, bot: String, routines: [Routine], editing: BotWebhook?, saved: @escaping (MadeBotWebhook) async -> Void) {
        self.api = api
        self.bot = bot
        self.routines = routines
        self.editing = editing
        self.saved = saved
        _label = State(initialValue: editing?.label ?? "")
        _routine = State(initialValue: editing?.routine)
        _filter = State(initialValue: editing?.filter ?? "")
    }

    var ready: Bool {
        !trimmed(label).isEmpty && (routine != nil || !trimmed(prompt).isEmpty) && (signing != .sender || !trimmed(secret).isEmpty) && !busy
    }

    var body: some View {
        NavigationStack {
            Page(title: editing == nil ? String(localized: "New web address") : String(localized: "Edit")) {
                PageSection {
                    VaultFieldRow(label: String(localized: "Name"), text: $label, placeholder: String(localized: "GitHub, website form…"))
                }
                PageSection(title: String(localized: "What a call runs")) {
                    MenuRow(label: String(localized: "Job"), value: routines.first { $0.id == routine }?.name ?? editing.map(\.routineName) ?? String(localized: "Written here")) {
                        if editing == nil {
                            MenuChoice(title: String(localized: "Written here"), picked: routine == nil) { routine = nil }
                        }
                        ForEach(routines, id: \.id) { r in
                            MenuChoice(title: r.name, picked: routine == r.id) { routine = r.id }
                        }
                    }
                    if routine == nil {
                        RowDivider()
                        TextBlock(title: String(localized: "What the bot does with each call"), text: $prompt)
                    }
                }
                PageSection(title: String(localized: "Signature"), footer: signing == .none
                    ? String(localized: "Unsigned: anyone who learns the address can call it and spend from your limits.")
                    : String(localized: "The sender signs each call with a secret, so nobody else can call the address.")) {
                    MenuRow(label: String(localized: "Secret"), value: words(signing)) {
                        MenuChoice(title: words(.server), picked: signing == .server) { signing = .server }
                        MenuChoice(title: words(.sender), picked: signing == .sender) { signing = .sender }
                        if editing == nil {
                            MenuChoice(title: words(.none), picked: signing == .none) { signing = .none }
                        }
                    }
                    if signing == .sender {
                        RowDivider()
                        VaultFieldRow(label: String(localized: "The sender's secret"), text: $secret, secure: true)
                    }
                }
                PageSection(footer: String(localized: "One condition a line, over the call's JSON fields: action=opened, amount>500. Empty takes every call.")) {
                    TextBlock(title: String(localized: "Only calls that match, one condition a line (action=opened)"), text: $filter)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save") { save() }.disabled(!ready) }
            }
        }
    }

    func words(_ s: Signing) -> String {
        switch s {
        case .server: editing == nil ? String(localized: "Made for me") : String(localized: "As it is")
        case .sender: String(localized: "From the sender")
        case .none: String(localized: "None, unsigned")
        }
    }

    func trimmed(_ s: String) -> String { s.trimmingCharacters(in: .whitespacesAndNewlines) }

    func save() {
        busy = true
        Task {
            defer { busy = false }
            let given = signing == .sender ? trimmed(secret) : nil
            do {
                if let editing {
                    let change = EditBotWebhook(label: trimmed(label), routine: routine, filter: trimmed(filter), secret: given)
                    await saved(MadeBotWebhook(webhook: try await api.editBotWebhook(bot, editing.id, change)))
                } else {
                    let new = NewBotWebhook(label: trimmed(label), routine: routine, prompt: routine == nil ? trimmed(prompt) : nil, timezone: TimeZone.current.identifier,
                                            secret: given, unsigned: signing == .none, filter: trimmed(filter).isEmpty ? nil : trimmed(filter))
                    await saved(try await api.newBotWebhook(bot, new))
                }
                dismiss()
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
