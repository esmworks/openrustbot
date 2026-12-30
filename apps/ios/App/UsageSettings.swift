import Charts
import OrbKit
import SwiftUI
import UniformTypeIdentifiers

/// What was spent and on what, today and this month against the limits, how much of each plan is used, and for those
/// who look after the server, the limits themselves.
struct UsageSettings: View {
    let store: ChatStore
    let api: Api
    let me: Person?
    let people: [PersonInfo]
    let manages: Bool
    @AppStorage("usageDays") private var days = 30
    @State private var report: UsageReport?
    @State private var problem: String?
    @State private var sheet: Sheet?
    @State private var limiting: PersonUsage?
    @State private var turn = 0

    static let ranges = [7, 30, 90]

    struct Sheet: Identifiable {
        let id = UUID()
        let file: URL
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Picker("Usage", selection: $days) {
                ForEach(Self.ranges, id: \.self) { Text("Last \($0) days").tag($0) }
            }
            .pickerStyle(.segmented)
            if let report {
                total(report)
                PlanMeters(store: store, api: api)
                if manages { PlanFeeCard(api: api, value: report.plans) }
                if manages { SpendingLimitCard(api: api) }
                parts(report)
            } else {
                PageSection { PageRow(label: problem ?? String(localized: "Loading…")) }
            }
        }
        .task(id: [days, turn]) {
            do {
                report = try await api.usage(days: UInt32(days))
                problem = nil
            } catch { if !Task.isCancelled { problem = error.localizedDescription } }
        }
        .sheet(item: $sheet) { ShareFile(file: $0.file) }
        .sheet(item: $limiting) { p in
            PersonLimitForm(name: name(p.person), now: p.monthlyLimitUsd) { limit in
                _ = try await api.setPersonLimits(p.person, SetLimits(monthlyLimitUsd: limit))
                turn += 1
            }
        }
    }

    @ViewBuilder func total(_ r: UsageReport) -> some View {
        PageSection(footer: (r.everyone ? String(localized: "Everyone's spending on this server.") : String(localized: "Your own spending.")) + " "
            + String(localized: "Amounts are the cost the engine reports; when it reports none, they are worked out from the models.dev price list. On a Claude subscription this is an estimate at API prices, not a bill.")) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: dollars(r.total.costUsd)).font(.system(size: 28, weight: .semibold)).foregroundStyle(Palette.foreground)
                Text(verbatim: counted(r.total)).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                if let daily = r.daily, daily.count > 1 {
                    Chart(daily, id: \.date) { d in
                        BarMark(x: .value("Day", d.date), y: .value("Cost", d.costUsd)).foregroundStyle(Palette.brand)
                    }
                    .chartXAxis(.hidden)
                    .frame(height: 110)
                    .padding(.top, 8)
                    if let peak = daily.map(\.costUsd).max(), peak > 0 {
                        Text("Peak day: \(dollars(peak))").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    }
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            RowDivider()
            PageRow(label: String(localized: "Today"), value: spent(r.today))
            RowDivider()
            PageRow(label: String(localized: "This month"), value: spent(r.month))
            RowDivider()
            PageRow(label: String(localized: "Download CSV"), symbol: .download) { export() }
        }
        if let problem { SettingsNote(text: problem, failed: true) }
    }

    @ViewBuilder func parts(_ r: UsageReport) -> some View {
        Part(title: String(localized: "By bot"), rows: (r.bots ?? []).map { b in
            (store.bots.first { $0.id == b.bot }?.name ?? String(localized: "Someone else's or a deleted bot"), dollars(b.costUsd), String(localized: "\(Int(b.turns)) turns"))
        })
        Part(title: String(localized: "By model"), rows: (r.models ?? []).map { m in
            (m.model, dollars(m.costUsd), String(localized: "\(m.engine) · \(Int(m.turns)) turns · \(tokens(m.tokens.input)) in, \(tokens(m.tokens.output)) out, \(tokens(m.tokens.cacheRead)) from cache"))
        })
        Part(title: String(localized: "By routine"), rows: (r.routines ?? []).map { u in
            (u.name, dollars(u.costUsd), String(localized: "\(Int(u.runs)) runs"))
        })
        Part(title: String(localized: "Skills"),
             about: String(localized: "How often the bots loaded each skill. The tokens are its instructions' size, an estimate; a skill whose file was not found counts none."),
             rows: (r.skills ?? []).map { u in
                 (u.skill, String(localized: "\(Int(u.loads)) loads"), String(localized: "\(Int(u.bots)) bots · about \(tokens(u.tokens)) tokens"))
             })
        if r.everyone, let list = r.people, !list.isEmpty {
            PageSection(title: String(localized: "By person (this month)"),
                        footer: String(localized: "All work in a person's chats counts toward them, including routines and requests from other bots.")) {
                ForEach(Array(list.enumerated()), id: \.element.person) { i, p in
                    if i > 0 { RowDivider() }
                    let owner = people.first { $0.id == p.person }?.role == .owner
                    PageRow(label: name(p.person), detail: words(p, owner), symbol: .userRound, action: manages && !owner ? { limiting = p } : nil)
                }
            }
        }
    }

    func name(_ person: String) -> String {
        people.first { $0.id == person }?.name ?? (person == me?.id ? me?.name : nil) ?? String(localized: "Someone")
    }

    func words(_ p: PersonUsage, _ owner: Bool) -> String {
        let spent = dollars(p.monthUsd)
        if owner { return String(localized: "\(spent) this month · the owner has no limit") }
        guard let limit = p.monthlyLimitUsd, limit > 0 else { return String(localized: "\(spent) this month · no limit") }
        return String(localized: "\(spent) this month · monthly limit \(dollars(limit))")
    }

    func counted(_ t: UsageTotal) -> String {
        // A turn whose agent gave no token count cannot be priced later either, so it is told apart.
        let blind = Int(t.noTokens ?? 0), unknown = max(0, Int(t.unpriced) - blind)
        return [String(localized: "\(Int(t.turns)) turns"),
                unknown > 0 ? String(localized: "\(unknown) of them have an unknown cost") : nil,
                blind > 0 ? String(localized: "\(blind) of them gave no token count") : nil].compactMap { $0 }.joined(separator: " · ")
    }

    func tokens(_ n: UInt64) -> String { Int(clamping: n).formatted(.number.notation(.compactName)) }

    /// What was spent, and of how much when there is a limit.
    func spent(_ s: Spend) -> String {
        guard let limit = s.limitUsd, limit > 0 else { return dollars(s.costUsd) }
        return String(localized: "\(dollars(s.costUsd)) of \(dollars(limit))")
    }

    func export() {
        attempt { problem = $0 } _: {
            let data = try await api.usageCsv(days: UInt32(days))
            // One file, written over each time, so that nothing gathers in the phone's own folder.
            let file = FileManager.default.temporaryDirectory.appending(path: String(localized: "Usage, last \(days) days") + ".csv")
            try data.write(to: file)
            sheet = Sheet(file: file)
        }
    }

    /// A list by what the money went to, the first few until all are asked for.
    private struct Part: View {
        let title: String
        var about: String?
        let rows: [(String, String, String)]
        @State private var all = false

        var body: some View {
            if !rows.isEmpty {
                PageSection(title: title, footer: about) {
                    ForEach(Array((all ? rows : Array(rows.prefix(6))).enumerated()), id: \.offset) { i, r in
                        if i > 0 { RowDivider() }
                        PageRow(label: r.0, value: r.1, detail: r.2)
                    }
                    if !all, rows.count > 6 {
                        RowDivider()
                        PageRow(label: String(localized: "Show all (\(rows.count))"), symbol: .chevronDown) { all = true }
                    }
                }
            }
        }
    }
}

/// How much one person may spend in a month.
private struct PersonLimitForm: View {
    let name: String
    let save: @MainActor (Double) async throws -> Void
    @State private var limit: String

    init(name: String, now: Double?, save: @escaping @MainActor (Double) async throws -> Void) {
        self.name = name
        self.save = save
        _limit = State(initialValue: SpendingLimitCard.written(now))
    }

    var body: some View {
        VaultForm(title: name) {
            guard let value = SpendingLimitCard.limit(limit) else { throw Said(String(localized: "\"\(limit)\" is not an amount.")) }
            try await save(value)
        } fields: {
            PageSection(footer: String(localized: "When the limit is reached, no new work starts; work in progress finishes. The month and the day begin at midnight in the server's time zone. Empty or 0 means no limit.")) {
                SettingsFieldRow(label: String(localized: "Monthly limit ($)"), text: $limit, keyboard: .decimalPad)
            }
        }
    }
}

/// What the work done on plans this month would have cost, beside what the plans cost.
private struct PlanFeeCard: View {
    let api: Api
    let value: PlanValue?
    @State private var fee = ""

    var body: some View {
        if let value, value.monthUsd > 0 || value.feeUsd != nil {
            ServerSettingsCard(api: api, fill: { fee = SpendingLimitCard.written($0.plansMonthlyUsd) }, change: {
                guard let f = SpendingLimitCard.limit(fee) else { return .failure(SettingsInputError(words: String(localized: "\"\(fee)\" is not an amount."))) }
                return .success(EditServerSettings(plansMonthlyUsd: f))
            }) {
                PageSection(title: String(localized: "What the plans saved"),
                            footer: String(localized: "Work done this month on plans such as Claude or ChatGPT, at API prices, beside what the plans cost.")) {
                    PageRow(label: String(localized: "Worth \(dollars(value.monthUsd)) at API prices this month"), detail: told(value))
                    RowDivider()
                    SettingsFieldRow(label: String(localized: "Plans' monthly cost ($)"), text: $fee, keyboard: .decimalPad)
                }
            }
        }
    }

    func told(_ v: PlanValue) -> String {
        guard let fee = v.feeUsd, fee > 0 else { return String(localized: "Enter what the plans cost a month to see what they saved.") }
        return v.monthUsd >= fee
            ? String(localized: "\(dollars(v.monthUsd - fee)) saved after the plans' \(dollars(fee))")
            : String(localized: "\(Int(v.monthUsd / fee * 100))% of the plans' \(dollars(fee)) earned back so far")
    }
}

extension PersonUsage: @retroactive Identifiable {
    public var id: String { person }
}
