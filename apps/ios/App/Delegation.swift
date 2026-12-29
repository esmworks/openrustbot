import OrbKit
import SwiftUI

/// The row on a bot's page that leads to whom it gives work to; none on a server from before such rules.
struct DelegationRow: View {
    let api: Api
    let bot: Bot
    @State private var rule: Delegation?
    @State private var open = false

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let rule {
                PageSection {
                    PageRow(label: String(localized: "Working with other bots"), detail: DelegationView.summary(rule)) { open = true }
                }
            }
        }
        .task { rule = try? await api.delegation(bot.id).rule }
        .sheet(isPresented: $open, onDismiss: { Task { rule = try? await api.delegation(bot.id).rule } }) {
            DelegationView(api: api, bot: bot.id)
        }
    }
}

/// The labels a bot goes by, whom it may give work to and who takes over when it can't go on. Kept as it is changed.
struct DelegationView: View {
    let api: Api
    let bot: String
    @State private var page: DelegationPage?
    @State private var others: [Bot] = []
    @State private var labels = ""
    /// The order the list was read in, what is picked first: a switch moves no line from under the finger.
    @State private var picked: [Delegation.Whom] = []
    @State private var all = false
    @State private var sent = 0
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    private static let first = 6

    static func summary(_ rule: Delegation) -> String {
        guard rule.limited == true else { return String(localized: "Gives work to any bot") }
        let count = rule.to?.count ?? 0
        return count == 0 ? String(localized: "Gives work to no bot") : String(localized: "Gives work to those you chose: \(count)")
    }

    static func name(_ way: DelegateWay) -> String {
        switch way {
        case .send: String(localized: "Give work")
        case .task: String(localized: "Give tasks")
        default: String(localized: "Ask questions")
        }
    }

    static func detail(_ line: DelegateTo?) -> String {
        guard let line else { return String(localized: "May not") }
        let ways = line.ways ?? []
        return [ways.isEmpty ? String(localized: "Every way") : ways.map(name).joined(separator: " · "), line.askFirst == true ? String(localized: "you are asked first") : nil]
            .compactMap { $0 }.joined(separator: " · ")
    }

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Working with other bots")) {
                if let page {
                    labelled(page.rule)
                    whom(page)
                    instead(page.rule)
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { keepLabels(); dismiss() } } }
        }
        .task { await load() }
    }

    func labelled(_ rule: Delegation) -> some View {
        PageSection(footer: String(localized: "What this bot is for, separated by commas. Other bots see them when they look for someone to give work to, and a rule can name a label instead of a bot.")) {
            VaultFieldRow(label: String(localized: "Labels"), text: $labels, placeholder: String(localized: "review, books"))
                .onSubmit(keepLabels)
        }
    }

    func whom(_ page: DelegationPage) -> some View {
        PageSection(title: String(localized: "Gives work to"), footer: String(localized: "Another bot always works with its own accounts, connections and approvals.")) {
            ToggleRow(label: String(localized: "Only the bots I choose"), isOn: Binding(get: { page.rule.limited == true }, set: { on in change { $0.limited = on } }))
            if page.rule.limited == true {
                let list = choices(page)
                ForEach(all ? list : Array(list.prefix(Self.first)), id: \.self) { one in
                    RowDivider()
                    NavigationLink {
                        Page(title: title(one)) { ways(one) }
                    } label: {
                        PageRow(label: title(one), detail: page.rule.line(one) == nil ? byLabel(page, one) ?? Self.detail(nil) : Self.detail(page.rule.line(one)))
                    }
                    .buttonStyle(.plain)
                }
                if !all, list.count > Self.first {
                    RowDivider()
                    PageRow(label: String(localized: "Show all (\(list.count))")) { all = true }
                }
            }
        }
    }

    @ViewBuilder func ways(_ one: Delegation.Whom) -> some View {
        if let rule = page?.rule {
            PageSection {
                ForEach(Array(Delegation.ways.enumerated()), id: \.offset) { i, way in
                    if i > 0 { RowDivider() }
                    VaultGiveRow(label: Self.name(way), detail: about(way), on: rule.allows(one, way)) { on in change { $0.allow(one, way, on) } }
                }
            }
            if let line = rule.line(one) {
                PageSection(footer: String(localized: "A card asks you each time before anything is given.")) {
                    ToggleRow(label: String(localized: "Ask me first"), isOn: Binding(get: { line.askFirst == true }, set: { on in change { $0.askFirst(one, on) } }))
                }
            }
            if let problem { VaultProblem(text: problem) }
        }
    }

    func about(_ way: DelegateWay) -> String {
        switch way {
        case .send: String(localized: "Hands work over and goes on; the answer comes back later.")
        case .task: String(localized: "Puts a task on the board for it.")
        default: String(localized: "Asks a question and waits for the answer.")
        }
    }

    func instead(_ rule: Delegation) -> some View {
        PageSection(title: String(localized: "When it can't go on"), footer: String(localized: "The bot knows who takes over and hands over what it can't do itself.")) {
            let now = rule.escalate?.bot
            MenuRow(label: String(localized: "Who takes over"), value: others.first { $0.id == now }?.name ?? String(localized: "Nobody")) {
                MenuChoice(title: String(localized: "Nobody, I look myself"), picked: now == nil) { change { $0.escalate = nil } }
                ForEach(others, id: \.id) { other in
                    MenuChoice(title: other.name, picked: other.id == now) {
                        // The first pick starts with what no other try will mend.
                        change { $0.escalate = Escalation(bot: other.id, on: $0.escalate?.on ?? [.failed, .timeout]) }
                    }
                }
            }
            if let escalate = rule.escalate {
                reason(escalate, .limit, String(localized: "When its accounts are used up"), String(localized: "It may also go on by itself once its limit resets."))
                reason(escalate, .failed, String(localized: "When its turn fails"), String(localized: "An error it could not get past."))
                reason(escalate, .timeout, String(localized: "When I don't answer a card"), String(localized: "What needs your yes still waits for you."))
            }
        }
    }

    @ViewBuilder func reason(_ now: Escalation, _ why: EscalateOn, _ label: String, _ detail: String) -> some View {
        RowDivider()
        VaultGiveRow(label: label, detail: detail, on: now.on?.contains(why) == true) { on in
            let picked = (now.on ?? []).filter { $0 != why } + (on ? [why] : [])
            change { $0.escalate?.on = picked }
        }
    }

    /// Every label and bot, what was picked when the page opened first. A label no bot has any more stays in sight.
    func choices(_ page: DelegationPage) -> [Delegation.Whom] {
        let known = page.knownLabels ?? []
        let gone = (page.rule.to ?? []).compactMap(\.label).filter { !known.contains($0) }
        let list = (known + gone).map(Delegation.Whom.label) + others.map { .bot($0.id) }
        return picked.filter(list.contains) + list.filter { !picked.contains($0) }
    }

    func title(_ one: Delegation.Whom) -> String {
        switch one {
        case .label(let label): String(localized: "Every bot labelled \(label)")
        case .bot(let id): others.first { $0.id == id }?.name ?? ""
        }
    }

    /// How a bot not named itself is open by a label it has.
    func byLabel(_ page: DelegationPage, _ one: Delegation.Whom) -> String? {
        guard case .bot(let id) = one, let labels = page.labelled?.first(where: { $0.bot == id })?.labels.map({ $0.lowercased() }) else { return nil }
        guard let line = page.rule.to?.first(where: { $0.label.map { labels.contains($0.lowercased()) } == true }), let label = line.label else { return nil }
        return String(localized: "By the label \(label): \(Self.detail(line))")
    }

    func load() async {
        do {
            others = try await api.state().bots.filter { $0.id != bot && $0.archived != true }
            let read = try await api.delegation(bot)
            picked = (read.rule.to ?? []).compactMap { $0.label.map(Delegation.Whom.label) ?? $0.bot.map(Delegation.Whom.bot) }
            labels = (read.rule.labels ?? []).joined(separator: ", ")
            page = read
        } catch { problem = error.localizedDescription }
    }

    func keepLabels() {
        let typed = labels.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        if let page, typed != page.rule.labels ?? [] { change { $0.labels = typed } }
    }

    func change(_ edit: (inout Delegation) -> Void) {
        guard var now = page else { return }
        let before = now
        edit(&now.rule)
        page = now
        sent += 1
        let mine = sent
        Task {
            do {
                let kept = try await api.setDelegation(bot, now.rule)
                // An answer to an earlier change does not undo a later one on the screen.
                if mine == sent { page = kept; problem = nil }
            } catch {
                if mine == sent { page = before }
                problem = error.localizedDescription
            }
        }
    }
}
