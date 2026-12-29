import OrbKit
import SwiftUI

/// The row on a bot's page that leads to what it may do on the server; there only while the server has the feature on
/// and the person looks after it.
struct BotAdminRow: View {
    let api: Api
    let bot: Bot
    @State private var now: BotAdmin?
    @State private var open = false

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let now, now.offered {
                PageSection {
                    PageRow(label: String(localized: "Looking after the server"), detail: BotAdminView.summary(now)) { open = true }
                }
            }
        }
        .task { now = try? await api.botAdmin(bot.id) }
        .sheet(isPresented: $open, onDismiss: { Task { now = try? await api.botAdmin(bot.id) } }) {
            BotAdminView(api: api, bot: bot.id)
        }
    }
}

/// The rights a bot has over the server, and until when they stand. Kept as they are changed.
struct BotAdminView: View {
    let api: Api
    let bot: String
    @State private var now: BotAdmin?
    @State private var sent = 0
    @State private var all = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    /// How many of its last calls show before all are asked for.
    private static let first = 6
    private static let every: [AdminRight] = [.health, .usage, .people, .repair, .limits]
    private static let days: [UInt32] = [1, 7, 30, 90]

    static func summary(_ now: BotAdmin) -> String {
        let names = every.filter { now.rights?.contains($0) == true }.map(name)
        return names.isEmpty ? String(localized: "None") : names.joined(separator: " · ")
    }

    static func name(_ right: AdminRight) -> String {
        switch right {
        case .usage: String(localized: "See everyone's usage")
        case .people: String(localized: "See people and the access log")
        case .repair: String(localized: "Repair what the check found")
        case .limits: String(localized: "Change spending limits")
        default: String(localized: "See the server's health")
        }
    }

    static func about(_ right: AdminRight) -> String {
        switch right {
        case .usage: String(localized: "What every bot on the server used and cost.")
        case .people: String(localized: "Who is on the server, their role and spending, and who changed who may do what.")
        case .repair: String(localized: "End turns and cards left hanging, move folders left behind aside, take a problem as dealt with. Asks you each time.")
        case .limits: String(localized: "A person's monthly limit. Asks you each time.")
        default: String(localized: "The server's check of its data and the errors it kept.")
        }
    }

    static func day(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .abbreviated, time: .omitted)
    }

    static func date(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Looking after the server")) {
                if let now {
                    rights(now)
                    if now.rights?.isEmpty == false { until(now) }
                    if let recent = now.recent, !recent.isEmpty { did(recent) }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task {
            do { now = try await api.botAdmin(bot) } catch { problem = error.localizedDescription }
        }
    }

    func rights(_ now: BotAdmin) -> some View {
        PageSection(footer: String(localized: "It works only when you ask in your own chat with it, never in a routine, for another bot or for something that came from outside. A change asks you on a card first. Keys, accounts, the vault, settings, invites and roles are never given.")) {
            ForEach(Array(Self.every.enumerated()), id: \.offset) { i, right in
                if i > 0 { RowDivider() }
                VaultGiveRow(label: Self.name(right), detail: Self.about(right), on: now.rights?.contains(right) == true) { on in
                    var next = (now.rights ?? []).filter { $0 != right }
                    if on { next.append(right) }
                    save(next, days: nil)
                }
            }
        }
    }

    func until(_ now: BotAdmin) -> some View {
        let rights = now.rights ?? []
        return PageSection(footer: now.recent?.isEmpty == false ? nil : String(localized: "Not used yet. What it does with these rights is listed here.")) {
            MenuRow(label: String(localized: "Stands"), value: now.expiresAt.map { String(localized: "Until \(Self.day($0))") } ?? String(localized: "Until I take it back")) {
                MenuChoice(title: String(localized: "Until I take it back"), picked: now.expiresAt == nil) { save(rights, days: 0) }
                ForEach(Self.days, id: \.self) { days in
                    MenuChoice(title: String(localized: "Days from now: \(Int(days))"), picked: false) { save(rights, days: days) }
                }
            }
        }
    }

    /// What it did last, the first few until all are asked for.
    func did(_ recent: [BotAction]) -> some View {
        PageSection(title: String(localized: "What it did")) {
            ForEach(Array((all ? recent : Array(recent.prefix(Self.first))).enumerated()), id: \.element.id) { i, one in
                if i > 0 { RowDivider() }
                PageRow(label: Self.did(one), detail: Self.how(one))
            }
            if !all, recent.count > Self.first {
                RowDivider()
                PageRow(label: String(localized: "Show all (\(recent.count))")) { all = true }
            }
        }
    }

    /// The operation a line starts with, and what it was given.
    static func parts(_ one: BotAction) -> (String, String) {
        let what = one.what ?? ""
        guard let end = what.firstIndex(where: { $0 == "," || $0 == " " }) else { return (what, "") }
        return (String(what[..<end]), what[what.index(after: end)...].trimmingCharacters(in: .whitespaces))
    }

    static func did(_ one: BotAction) -> String {
        let (op, _) = parts(one)
        return switch op {
        case "health": String(localized: "Looked at the server's health")
        case "problems": String(localized: "Looked at the errors")
        case "usage": String(localized: "Looked at the usage")
        case "people": String(localized: "Looked at the people")
        case "access_log": String(localized: "Looked at the access log")
        case "repair": String(localized: "Repairing")
        case "problem_done": String(localized: "Taking a problem as dealt with")
        case "limit": String(localized: "Changing a spending limit")
        default: op
        }
    }

    static func how(_ one: BotAction) -> String {
        let answered: String? = switch one.how {
        case "answer": String(localized: "you allowed it")
        case "refused": String(localized: "not allowed")
        default: nil
        }
        return [date(one.at), answered, parts(one).1].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    func save(_ rights: [AdminRight], days: UInt32?) {
        let before = now
        now?.rights = rights
        problem = nil
        sent += 1
        let mine = sent
        Task {
            do {
                let kept = try await api.setBotAdmin(bot, SetBotAdmin(rights: rights, days: days))
                if mine == sent { now = kept }
            } catch {
                // A change the server did not take is taken back on the screen.
                if mine == sent {
                    now = before
                    problem = error.localizedDescription
                }
            }
        }
    }
}
