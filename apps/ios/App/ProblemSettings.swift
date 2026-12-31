import OrbKit
import SwiftUI
import UIKit

/// What went wrong on the server and in its apps, for its owner, and the check of the server's own data, for those who
/// look after it.
struct ProblemSettings: View {
    let api: Api
    let owner: Bool
    let manages: Bool
    @State private var shown: Problems?
    @State private var why: String?
    @State private var find = ""

    var body: some View {
        // A stack rather than a group, so the load has a view to start from before anything is shown.
        VStack(alignment: .leading, spacing: 20) {
            if manages { ServerHealth(api: api) }
            if !owner {
                PageSection { PageRow(label: String(localized: "Only the server's owner sees its problems.")) }
            } else if let shown {
                lists(shown)
            } else if why == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
            if let why { SettingsNote(text: why, failed: true) }
        }
        .task { if owner { change { try await api.problems() } } }
    }

    @ViewBuilder func lists(_ all: Problems) -> some View {
        let found = all.problems.filter(matches)
        PageSection(footer: String(localized: "At most one notice every three hours. It says that there is a problem, not what it is.")) {
            ToggleRow(label: String(localized: "Tell my phones of new problems"), isOn: Binding { all.tells } set: { on in
                change { try await api.tellProblems(on) }
            })
        }
        if all.problems.count > ProblemList.first {
            SearchField(text: $find, prompt: String(localized: "Search the problems"))
        }
        if found.isEmpty, !find.typed.isEmpty {
            PageSection { PageRow(label: String(localized: "No problem matches.")) }
        } else {
            ProblemList(
                api: api, title: String(localized: "Errors"),
                about: String(localized: "What the server could not do, a line for each kind. \"Dealt with\" takes one away; if it comes again, it is new. Crashes of the desktop and phone apps come here too."),
                problems: found.filter(\.matters), reports: all.reports == true, change: change)
            if found.contains(where: { !$0.matters }) {
                ProblemList(
                    api: api, title: String(localized: "Probably nothing to do"),
                    about: String(localized: "Warnings, trouble in the network or a library, and what you silenced. You are not told of these."),
                    problems: found.filter { !$0.matters }, reports: all.reports == true, change: change)
            }
        }
        if !all.problems.isEmpty {
            PageSection {
                PageRow(label: String(localized: "Clear all"), symbol: .trash, destructive: true) {
                    change { try await api.clearProblems() }
                }
            }
        }
    }

    func matches(_ p: Problem) -> Bool {
        let all = "\(p.sample) \(p.source) \(p.kind)"
        return find.split(whereSeparator: \.isWhitespace).allSatisfy { all.localizedStandardContains($0) }
    }

    func change(_ work: @escaping @MainActor () async throws -> Problems) {
        attempt { why = $0 } _: { shown = try await work() }
    }
}

/// Problems under a heading, the first few until all are asked for.
private struct ProblemList: View {
    static let first = 6
    let api: Api
    let title: String
    let about: String
    let problems: [Problem]
    let reports: Bool
    let change: (@escaping @MainActor () async throws -> Problems) -> Void
    @State private var all = false
    @State private var open: Problem?

    var body: some View {
        PageSection(title: title, footer: about) {
            if problems.isEmpty { PageRow(label: String(localized: "Nothing has gone wrong.")) }
            ForEach(Array((all ? problems : Array(problems.prefix(Self.first))).enumerated()), id: \.element.id) { i, p in
                if i > 0 { RowDivider() }
                PageRow(label: p.sample.split(separator: "\n").first.map(String.init) ?? p.sample,
                        value: p.count > 1 ? "\(p.count)×" : nil,
                        detail: [levelName(p), appName(p), vaultWhen(p.lastAt), p.muted == true ? String(localized: "Silenced") : nil]
                            .compactMap { $0 }.joined(separator: " · "),
                        symbol: p.level == .warning ? .triangleAlert : .circleAlert) { open = p }
                    .lineLimit(2)
                    .swipeToDelete(String(localized: "Dealt with")) { change { try await api.clearProblems(p.id) } }
            }
            if !all, problems.count > Self.first {
                RowDivider()
                PageRow(label: String(localized: "Show all (\(problems.count))"), symbol: .chevronDown) { all = true }
            }
        }
        .sheet(item: $open) { ProblemSheet(api: api, problem: $0, reports: reports, change: change) }
    }
}

extension Problem: @retroactive Identifiable {}

private func levelName(_ p: Problem) -> String {
    switch p.level {
    case .crash: String(localized: "Crash")
    case .warning: String(localized: "Warning")
    case .error, .unknown: String(localized: "Error")
    }
}

private func appName(_ p: Problem) -> String? {
    switch p.app {
    case .desktop: String(localized: "Desktop app")
    case .phone: String(localized: "Phone app")
    case .server, .unknown, nil: nil
    }
}

/// One problem whole: its words, where it comes from, and what can be done about it.
private struct ProblemSheet: View {
    let api: Api
    let problem: Problem
    let reports: Bool
    let change: (@escaping @MainActor () async throws -> Problems) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var ask: Ask?
    @State private var failure: String?
    @State private var said: String?

    /// What is copied and sent, in English whatever the app speaks, since those who mend it read it.
    var report: String {
        let day = Date.ISO8601FormatStyle().year().month().day()
        func when(_ ms: Int64) -> String { Date(timeIntervalSince1970: TimeInterval(ms) / 1000).formatted(day) }
        let app = switch problem.app {
        case .desktop: "desktop"
        case .phone: "phone"
        case .server, .unknown, nil: "server"
        }
        let level = switch problem.level {
        case .crash: "crash"
        case .warning: "warning"
        case .error, .unknown: "error"
        }
        return """
        \(level): \(problem.source)
        \(problem.sample)
        \(problem.count)× · \(when(problem.firstAt)) – \(when(problem.lastAt)) · OpenRustBot \(app) \(problem.version)
        """
    }

    var body: some View {
        NavigationStack {
            Page(title: levelName(problem)) {
                Text(verbatim: problem.sample)
                    .font(.system(size: 14, design: .monospaced))
                    .foregroundStyle(Palette.foreground)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                SettingsNote(text: String(localized: "From \(problem.source) · first \(vaultWhen(problem.firstAt)) · version \(problem.version)"))
                PageSection {
                    PageRow(label: String(localized: "Copy report"), symbol: .copy) {
                        UIPasteboard.general.string = report
                        said = String(localized: "The report is copied.")
                    }
                    if reports {
                        RowDivider()
                        PageRow(label: String(localized: "Send report"), symbol: .arrowUp) {
                            ask = Ask(title: String(localized: "Send this report?"),
                                      words: String(localized: "It goes to the makers of OpenRustBot, through openrustbot.com, so that they can mend it. They also see which server it came from. Only what you read here is sent.") + "\n\n" + report,
                                      yes: String(localized: "Send"), destroys: false) {
                                try await api.sendReport(report)
                                said = String(localized: "The report is sent. Thank you.")
                            }
                        }
                    }
                    RowDivider()
                    PageRow(label: problem.muted == true ? String(localized: "Stop silencing") : String(localized: "Silence"),
                            symbol: problem.muted == true ? .bell : .bellOff) {
                        change { try await api.muteProblem(problem.id, problem.muted != true) }
                        dismiss()
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Dealt with"), symbol: .check) {
                        change { try await api.clearProblems(problem.id) }
                        dismiss()
                    }
                }
                if let failure { SettingsNote(text: failure, failed: true) } else if let said { SettingsNote(text: said) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .asks($ask) { failure = $0 }
    }
}

/// Checks what a crash or a full disk can leave wrong in the server's own data, and mends it.
struct ServerHealth: View {
    let api: Api
    @State private var report: DoctorReport?
    @State private var busy = false
    @State private var why: String?

    var body: some View {
        PageSection(
            title: String(localized: "Server health"),
            footer: String(localized: "Checks what a crash or a full disk can leave wrong. Repairs lose nothing: a turn left running ends as a restart would end it, and folders left behind are moved aside, not deleted.")
        ) {
            PageRow(label: String(localized: "Check the server's own data"),
                    value: busy ? String(localized: "Checking…") : nil,
                    detail: why.map { String(localized: "The check did not come back: \($0)") },
                    symbol: .shieldCheck) { run { try await api.doctor() } }
            ForEach(report?.checks ?? [], id: \.id) { check in
                RowDivider()
                row(check)
            }
            if let to = report?.movedTo {
                RowDivider()
                PageRow(label: String(localized: "Moved to, in the data folder"), detail: to)
            }
        }
    }

    @ViewBuilder func row(_ check: DoctorCheck) -> some View {
        let (title, words) = Self.words(check)
        if check.repairable {
            PageRow(label: title, value: String(localized: "Repair"), detail: words, symbol: .triangleAlert) {
                run { try await api.repair([check.id]) }
            }
        } else {
            PageRow(label: title, detail: words, symbol: check.status == .ok ? .circleCheck : .circleAlert)
        }
    }

    func run(_ work: @escaping @MainActor () async throws -> DoctorReport) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                report = try await work()
                why = nil
            } catch { why = error.localizedDescription }
        }
    }

    static func words(_ c: DoctorCheck) -> (String, String?) {
        let n = Int(c.count)
        let size = c.bytes.map { Int64(clamping: $0).formatted(.byteCount(style: .file)) } ?? ""
        switch c.id {
        case "stuck_turns":
            return (String(localized: "Turns left running"),
                    n == 0 ? String(localized: "doctor.none", defaultValue: "None") : String(localized: "\(n) turn(s) marked running that no bot is working on"))
        case "stale_cards":
            return (String(localized: "Questions left waiting"),
                    n == 0 ? String(localized: "doctor.none", defaultValue: "None") : String(localized: "\(n) question(s) waiting outside any running turn"))
        case "stray_folders":
            return (String(localized: "Folders left behind"),
                    n == 0 ? String(localized: "doctor.none", defaultValue: "None") : String(localized: "\(n) folder(s) of bots or chats that are gone, \(size)"))
        case "refused_events":
            return (String(localized: "Script events no routine took"),
                    n == 0 ? String(localized: "doctor.none", defaultValue: "None") : String(localized: "\(n) event(s) set aside while the server was off"))
        case "database":
            return (String(localized: "Database"), c.status == .ok ? String(localized: "doctor.sound", defaultValue: "Sound")
                : String(localized: "The database check found a problem; restore a backup or contact support"))
        case "disk":
            let words = c.bytes == nil ? String(localized: "Cannot be read on this system")
                : c.status == .ok ? String(localized: "\(size) free") : String(localized: "Only \(size) free; the server may stop saving soon")
            return (String(localized: "Free disk space"), words)
        default:
            return (c.id, nil)
        }
    }
}

/// A search over a long list inside a page.
struct SearchField: View {
    @Binding var text: String
    let prompt: String

    var body: some View {
        HStack(spacing: 10) {
            Glyph.search.image(18).foregroundStyle(Palette.mutedText)
            TextField(prompt, text: $text)
                .font(.system(size: 17))
                .foregroundStyle(Palette.foreground)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}
