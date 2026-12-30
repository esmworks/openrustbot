import OrbKit
import SwiftUI

/// An amount in US dollars, in which the server counts what is spent.
func dollars(_ amount: Double) -> String { amount.formatted(.currency(code: "USD")) }

/// The bot's daily, monthly and per-turn spending limits, with what it spent today and this month in all its chats.
/// Saved with a button of its own, as on the desktop; hidden from someone the server shows no limits to.
struct LimitsSection: View {
    let api: Api
    let bot: String
    @State private var limits: Limits?
    @State private var day = ""
    @State private var month = ""
    @State private var turn = ""
    @State private var problem: String?
    @State private var saved = false

    var spent: String {
        guard let limits else { return "" }
        let today = limits.today.limitUsd.map { String(localized: "Today \(dollars(limits.today.costUsd)) / \(dollars($0))") }
            ?? String(localized: "Today \(dollars(limits.today.costUsd))")
        let month = limits.month.limitUsd.map { String(localized: "this month \(dollars(limits.month.costUsd)) / \(dollars($0))") }
            ?? String(localized: "this month \(dollars(limits.month.costUsd))")
        return "\(today) · \(month)"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if limits != nil {
                VStack(alignment: .leading, spacing: 6) {
                    PageSection(title: String(localized: "Spending limit"),
                                footer: String(localized: "When the limit is reached the bot starts no new work; work in progress finishes. Empty or 0 means no limit.")) {
                        PageRow(label: spent)
                        RowDivider()
                        field(String(localized: "Daily ($)"), $day)
                        RowDivider()
                        field(String(localized: "Monthly ($)"), $month)
                        RowDivider()
                        field(String(localized: "Per turn ($)"), $turn)
                        RowDivider()
                        PageRow(label: saved ? String(localized: "Saved.") : String(localized: "Save"), symbol: .check) { save() }
                    }
                    Text("A turn that spends past its limit stops, and Continue carries it on. Only Claude tells what a turn spends as it goes, so on the other engines a turn is not stopped midway.")
                        .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    if let problem { ProblemLine(text: problem, comes: true) }
                }
            }
        }
        .task(id: bot) {
            // Read quietly: someone the server shows no limits to has none to set.
            guard let read = try? await api.botLimits(bot) else { return }
            show(read)
        }
    }

    func field(_ label: String, _ text: Binding<String>) -> some View {
        HStack(spacing: 12) {
            Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
            Spacer(minLength: 8)
            TextField("—" as String, text: text)
                .keyboardType(.decimalPad)
                .multilineTextAlignment(.trailing)
                .font(.system(size: 17))
                .frame(maxWidth: 140)
                .onChange(of: text.wrappedValue) { _, _ in saved = false }
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 52)
    }

    func show(_ read: Limits) {
        limits = read
        let words = { (v: Double?) in v.map { $0.formatted(.number.grouping(.never)) } ?? "" }
        day = words(read.today.limitUsd)
        month = words(read.month.limitUsd)
        turn = words(read.turnLimitUsd)
    }

    /// A field left empty is no limit; a comma is taken as the decimal point, as a Turkish keyboard writes it.
    func amount(_ text: String) -> Double? {
        let t = text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".")
        return t.isEmpty ? nil : Double(t)
    }

    func save() {
        problem = nil
        Task {
            do {
                show(try await api.setBotLimits(bot, SetLimits(dailyLimitUsd: amount(day), monthlyLimitUsd: amount(month), turnLimitUsd: amount(turn))))
                saved = true
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// What the bot keeps for itself to come back to: each wakes it once, in the chat it was set in, at its time. They are
/// not routines and are not among them. The person can drop one.
struct FollowUpsSection: View {
    let api: Api
    let bot: String
    @State private var list: [FollowUp]?
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let list {
                VStack(alignment: .leading, spacing: 6) {
                    PageSection(title: String(localized: "Follow-ups"),
                                footer: String(localized: "Each is a follow-up the bot keeps for itself, not a routine; they do not appear among the routines. When the time comes the bot wakes once with its own note. You can ask your bot what it is following, or tell it to drop one.")) {
                        if list.isEmpty { PageRow(label: String(localized: "No open follow-ups.")) }
                        ForEach(Array(list.enumerated()), id: \.element.id) { i, f in
                            if i > 0 { RowDivider() }
                            HStack(spacing: 12) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(f.note).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                                    Text(when(f))
                                        .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                                }
                                Spacer(minLength: 8)
                                Button(String(localized: "Drop")) { drop(f.id) }
                                    .font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                            }
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                        }
                    }
                    if let problem { ProblemLine(text: problem, comes: true) }
                }
            }
        }
        // Read quietly: the server shows a bot's follow-ups to its owner alone, and for anyone else the section stays
        // away rather than saying there are none.
        .task(id: bot) { list = try? await api.followUps(bot: bot) }
    }

    /// When a follow-up comes up: its time, or for one that waits for something, what it waits for, how often it is
    /// looked at and until when, with the trouble of its last look.
    func when(_ f: FollowUp) -> String {
        let until = Date(timeIntervalSince1970: TimeInterval(f.dueAt) / 1000).formatted(date: .numeric, time: .shortened)
        guard let w = f.watch else { return until }
        let words = w.holds?.replacingOccurrences(of: "\n", with: "; ")
        let what: String
        switch (w.kind, words) {
        case (.file, _): what = String(localized: "Waits for the file \(w.target)")
        case (.page, let words?): what = String(localized: "Waits for \(w.target) to say: \(words)")
        case (.page, nil): what = String(localized: "Waits for \(w.target) to change")
        case (.mail, _): what = String(localized: "Waits for mail from \(w.target)")
        // A kind a newer server knows: what it watches, without saying for what.
        default: what = w.target
        }
        var out = what + " · " + String(localized: "looked at every \(Int(w.everyMinutes)) min, until \(until)")
        if let trouble = w.trouble { out += " · " + String(localized: "last look failed: \(trouble)") }
        return out
    }

    func drop(_ id: String) {
        problem = nil
        Task {
            do {
                try await api.dropFollowUp(id)
                list = try await api.followUps(bot: bot)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// The tables the bot keeps its data in. One pressed opens its rows, the newest first.
struct TablesSection: View {
    let api: Api
    let bot: String
    @State private var list: [BotTable]?
    @State private var opened: BotTable?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let list {
                PageSection(title: String(localized: "Tables"),
                            footer: String(localized: "What the bot keeps in order is here as tables. The bot adds and changes the rows.")) {
                    if list.isEmpty { PageRow(label: String(localized: "No tables yet.")) }
                    ForEach(Array(list.enumerated()), id: \.element.id) { i, t in
                        if i > 0 { RowDivider() }
                        PageRow(label: t.name, detail: String(localized: "\(t.rows) rows · \(t.columns.map(\.name).joined(separator: ", "))"), symbol: .table) {
                            opened = t
                        }
                    }
                }
            }
        }
        // Read quietly, as the follow-ups are: someone the server shows no tables to has no section.
        .task(id: bot) { list = try? await api.tables(bot: bot) }
        .sheet(item: $opened) { t in
            TableSheet(api: api, table: t) { list = list?.filter { $0.id != t.id } }
        }
    }
}

extension BotTable: @retroactive Identifiable {}

/// A table's rows, the newest first, each as its columns and their values, with a search over their words. The
/// desktop puts a cell right where it is in a grid; here the rows are read, and the whole table can be deleted.
struct TableSheet: View {
    let api: Api
    let table: BotTable
    let deleted: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var rows: TableRows?
    @State private var query = ""
    @State private var problem: String?
    @State private var deleting = false

    var body: some View {
        NavigationStack {
            Page(title: table.name) {
                if let rows {
                    if let found = rows.found {
                        Text("\(found) rows found").font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    } else if rows.rows.count < Int(table.rows) {
                        Text("Showing the first \(rows.rows.count) rows; the table has \(table.rows) rows.")
                            .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    }
                    if rows.rows.isEmpty {
                        Text("The table has no rows.").font(.system(size: 16)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    }
                    ForEach(rows.rows, id: \.id) { row in
                        PageSection {
                            ForEach(Array(table.columns.enumerated()), id: \.offset) { i, column in
                                if i > 0 { RowDivider() }
                                PageRow(label: column.name, value: i < row.cells.count ? shown(row.cells[i], column.kind) : "")
                            }
                        }
                    }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
                if let problem { ProblemLine(text: problem, comes: true) }
            }
            .searchable(text: $query, prompt: String(localized: "Search the table"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(String(localized: "Close")) { dismiss() } }
                ToolbarItem(placement: .destructiveAction) {
                    Button(String(localized: "Delete"), role: .destructive) { deleting = true }
                }
            }
            .confirmationDialog(String(localized: "Delete table"), isPresented: $deleting, titleVisibility: .visible) {
                Button(String(localized: "Delete"), role: .destructive) { delete() }
            } message: {
                Text("Delete the table \"\(table.name)\" and its \(table.rows) rows? Apps that show this table will no longer find it. This cannot be undone.")
            }
            .task(id: query) {
                // Typing waits a moment, so each letter is not its own search.
                if !query.isEmpty { try? await Task.sleep(for: .milliseconds(300)) }
                guard !Task.isCancelled else { return }
                do { rows = try await api.tableRows(table.id, query: query) } catch { problem = error.localizedDescription }
            }
        }
    }

    /// A checkbox's value reads as yes or no; the rest as written.
    func shown(_ cell: String, _ kind: ColumnKind) -> String {
        switch (kind, cell) {
        case (.checkbox, "true"): String(localized: "Yes")
        case (.checkbox, _): String(localized: "No")
        default: cell
        }
    }

    func delete() {
        Task {
            do {
                try await api.deleteTable(table.id)
                deleted()
                dismiss()
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
