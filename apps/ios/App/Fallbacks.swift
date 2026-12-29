import OrbKit
import SwiftUI

/// The row on a bot's page that leads to its fallback models; none on a server from before them.
struct FallbacksRow: View {
    let api: Api
    let bot: Bot
    @State private var list: Fallbacks?
    @State private var open = false

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let list {
                PageSection {
                    PageRow(label: String(localized: "Fallback models"), detail: list.targets.isEmpty ? String(localized: "None") : list.targets.map(FallbacksView.name).joined(separator: " → ")) { open = true }
                }
            }
        }
        .task { list = try? await api.fallbacks(bot.id) }
        .sheet(isPresented: $open, onDismiss: { Task { list = try? await api.fallbacks(bot.id) } }) {
            FallbacksView(api: api, bot: bot.id)
        }
    }
}

/// Where a bot goes on when none of its accounts can answer, tried from the top. Kept as it is changed.
struct FallbacksView: View {
    let api: Api
    let bot: String
    @State private var list: Fallbacks?
    @State private var agents: [AgentInfo] = []
    @State private var accounts: [AiAccountInfo] = []
    @State private var path: [Int] = []
    @State private var sent = 0
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    static func engineName(_ id: String) -> String {
        switch id {
        case "claude": "Claude"
        case "codex": "Codex"
        case "opencode": "OpenCode"
        case "antigravity": "Antigravity"
        case "codezal": "Codezal"
        default: id
        }
    }

    static func name(_ target: FallbackTarget) -> String {
        guard let model = target.model else { return engineName(target.engine) }
        return target.engine == "codezal" ? model : "\(engineName(target.engine)) \(model)"
    }

    var body: some View {
        NavigationStack(path: $path) {
            Page(title: String(localized: "Fallback models")) {
                if let list {
                    lines(list.targets)
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .navigationDestination(for: Int.self) { at in
                FallbackEditor(api: api, agents: agents, accounts: accounts, target: target(at), at: at, count: list?.targets.count ?? 0) { change in
                    path = []
                    apply(change, at)
                }
            }
        }
        .task { await load() }
    }

    func target(_ at: Int) -> FallbackTarget {
        guard let targets = list?.targets, targets.indices.contains(at) else { return FallbackTarget(engine: "claude") }
        return targets[at]
    }

    func lines(_ targets: [FallbackTarget]) -> some View {
        PageSection(footer: String(localized: "Where this bot goes on when none of its accounts can answer. They are tried from the top, and after them the server's own fallback model if it has one. Work already half done is never started over on another model.")) {
            ForEach(Array(targets.enumerated()), id: \.offset) { i, target in
                if i > 0 { RowDivider() }
                PageRow(label: "\(i + 1). \(Self.name(target))", detail: account(target)) { path = [i] }
            }
            if targets.count < Fallbacks.most {
                if !targets.isEmpty { RowDivider() }
                PageRow(label: String(localized: "Add a fallback")) { path = [targets.count] }
            }
        }
    }

    /// Nothing to say while the engine has only the server's own sign-in.
    func account(_ target: FallbackTarget) -> String? {
        let own = OrbKit.accounts(accounts, for: target.engine)
        guard let id = target.account else { return own.isEmpty ? nil : String(localized: "First free account") }
        return own.first { $0.id == id }?.label ?? (id == "default" ? nil : String(localized: "Removed account"))
    }

    func apply(_ change: FallbackEditor.Change, _ at: Int) {
        guard var next = list else { return }
        let exists = next.targets.indices.contains(at)
        switch change {
        case .keep(let target):
            if exists { next.targets[at] = target } else { next.targets.append(target) }
        case .up where exists && at > 0: next.targets.swapAt(at, at - 1)
        case .remove where exists: next.targets.remove(at: at)
        default: return
        }
        let before = list
        list = next
        problem = nil
        sent += 1
        let mine = sent
        Task {
            do {
                let kept = try await api.setFallbacks(bot, next)
                if mine == sent { list = kept }
            } catch {
                // A change the server did not take is taken back on the screen.
                if mine == sent { list = before }
                problem = error.localizedDescription
            }
        }
    }

    func load() async {
        do {
            list = try await api.fallbacks(bot)
        } catch {
            problem = error.localizedDescription
        }
        agents = (try? await api.agents()) ?? []
        accounts = (try? await api.aiAccounts()) ?? []
    }
}

/// One fallback: what it runs on, its model and its account.
struct FallbackEditor: View {
    enum Change {
        case keep(FallbackTarget)
        case up
        case remove
    }

    let api: Api
    let agents: [AgentInfo]
    let accounts: [AiAccountInfo]
    let at: Int
    let count: Int
    let done: (Change) -> Void
    @State private var target: FallbackTarget
    @State private var model: String
    @State private var effort = ""

    init(api: Api, agents: [AgentInfo], accounts: [AiAccountInfo], target: FallbackTarget, at: Int, count: Int, done: @escaping (Change) -> Void) {
        self.api = api
        self.agents = agents
        self.accounts = accounts
        self.at = at
        self.count = count
        self.done = done
        _target = State(initialValue: target)
        _model = State(initialValue: target.model ?? "")
    }

    var body: some View {
        Page(title: at < count ? FallbacksView.name(target) : String(localized: "Add a fallback")) {
            PageSection(footer: target.engine == "codezal" ? String(localized: "Runs on a provider's API key from Settings → Providers; write the model with its provider.") : nil) {
                MenuRow(label: String(localized: "Connection"), value: FallbacksView.engineName(target.engine)) {
                    ForEach(engines, id: \.self) { engine in
                        MenuChoice(title: FallbacksView.engineName(engine), picked: engine == target.engine) { pick(engine) }
                    }
                }
                RowDivider()
                if target.engine == "codezal" {
                    TextRow(title: String(localized: "Model"), text: $model, capitalization: .never)
                } else {
                    ModelPicker(api: api, engine: target.engine, account: target.account == "default" ? "" : target.account ?? "", model: $model, effort: $effort, showsEffort: false)
                }
                if !own.isEmpty {
                    RowDivider()
                    MenuRow(label: String(localized: "Account"), value: own.first { $0.id == target.account }?.label ?? String(localized: "First free account")) {
                        MenuChoice(title: String(localized: "First free account"), picked: target.account == nil) { target.account = nil }
                        ForEach(own) { account in
                            MenuChoice(title: account.label, picked: account.id == target.account) { target.account = account.id }
                        }
                    }
                }
            }
            if at < count {
                PageSection {
                    if at > 0 {
                        PageRow(label: String(localized: "Move up")) { done(.up) }
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Remove"), destructive: true) { done(.remove) }
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(at < count ? String(localized: "Save") : String(localized: "Add")) { done(.keep(written)) }.disabled(!written.complete)
            }
        }
    }

    var own: [AiAccountInfo] { OrbKit.accounts(accounts, for: target.engine) }

    var written: FallbackTarget {
        let name = model.trimmingCharacters(in: .whitespacesAndNewlines)
        return FallbackTarget(engine: target.engine, model: name.isEmpty ? nil : name, account: target.account)
    }

    var engines: [String] {
        var list = ["claude", "codex"] + agents.filter(\.installed).map(\.id) + ["codezal"]
        if !list.contains(target.engine) { list.append(target.engine) }
        return list
    }

    /// Another engine has other models and accounts.
    func pick(_ engine: String) {
        guard engine != target.engine else { return }
        target = FallbackTarget(engine: engine)
        model = ""
    }
}
