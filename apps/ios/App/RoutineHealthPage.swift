import OrbKit
import SwiftUI

/// How a routine's runs of the last 30 days went: how many ended well, said nothing or failed, what they cost, what
/// keeps a trigger from working, and what the runs show could be mended, each with what can be done about it.
struct RoutineHealthPage: View {
    let api: Api
    let store: ChatStore
    let routine: Routine
    let steps: [RoutineStep]
    let openChat: (String) -> Void
    /// Turns the routine on again after it turned itself off.
    let turnOn: () -> Void

    @State private var health: RoutineHealth?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        Page(title: String(localized: "Health")) {
            if let health {
                numbers(health)
                let problems = (health.triggerProblems ?? []).map(Self.problemWords)
                if !problems.isEmpty {
                    PageSection(title: String(localized: "What keeps it from starting")) {
                        ForEach(Array(problems.enumerated()), id: \.offset) { i, words in
                            if i > 0 { RowDivider() }
                            PageRow(label: words, symbol: .triangleAlert)
                        }
                    }
                }
                findingsSection(health.findings ?? [])
            } else if problem == nil {
                PageSection { PageRow(label: String(localized: "Reading…")) }
            }
            if let problem { ProblemLine(text: problem) }
        }
        .task { await load() }
    }

    func numbers(_ h: RoutineHealth) -> some View {
        PageSection(title: String(localized: "Last 30 days"), footer: h.since.map { String(localized: "Measuring since \(RoutineRunsSection.time($0))") }) {
            if h.total == 0 && h.skipped == 0 {
                PageRow(label: String(localized: "No runs measured yet."))
            } else {
                PageRow(label: String(localized: "Ended well"), value: String(h.ok))
                RowDivider()
                PageRow(label: String(localized: "Had nothing to say"), value: String(h.quiet))
                RowDivider()
                PageRow(label: String(localized: "Failed"), value: String(h.failed))
                if h.skipped > 0 {
                    RowDivider()
                    PageRow(label: String(localized: "Skipped at their time"), value: String(h.skipped))
                }
                if let ms = h.avgMs {
                    RowDivider()
                    PageRow(label: String(localized: "Average per run"), value: Duration.milliseconds(ms).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .abbreviated, maximumUnitCount: 2)))
                }
                RowDivider()
                PageRow(label: String(localized: "Spent"), value: (h.costUnknown == true ? String(localized: "at least ") : "") + (h.costUsd ?? 0).formatted(.currency(code: "USD")),
                        detail: h.costUnknown == true ? String(localized: "A model's price is not known.") : nil)
            }
        }
    }

    @ViewBuilder
    func findingsSection(_ findings: [HealthFinding]) -> some View {
        if findings.isEmpty {
            PageSection { PageRow(label: String(localized: "Nothing to mend."), symbol: .circleCheck) }
        }
        ForEach(Array(findings.enumerated()), id: \.offset) { _, f in
            PageSection {
                PageRow(label: Self.words(f, step: stepName(f.step)), symbol: .circleAlert)
                if f.code == "wait-times-out" {
                    RowDivider()
                    PageRow(label: String(localized: "Wait twice as long"), symbol: .clock) { act(f, apply: true) }.disabled(busy)
                }
                if f.code == "turned-off", !routine.enabled {
                    RowDivider()
                    PageRow(label: String(localized: "Turn on again"), symbol: .play) { turnOn() }.disabled(busy)
                }
                if let words = Self.question(f, name: routine.name, step: stepName(f.step)) {
                    RowDivider()
                    PageRow(label: String(localized: "Ask the bot"), detail: String(localized: "It reads the routine and its runs, says why, and asks before it changes anything."), symbol: .messageCircle) {
                        store.keepDraft(words, in: routine.chat)
                        openChat(routine.chat)
                    }
                }
                RowDivider()
                PageRow(label: String(localized: "Hide for 30 days"), symbol: .x) { act(f, apply: false) }.disabled(busy)
            }
        }
    }

    func stepName(_ id: String?) -> String { Self.stepName(id, in: steps) }

    /// A step a finding is about, by its place and kind.
    static func stepName(_ id: String?, in steps: [RoutineStep]) -> String {
        guard let id, let i = steps.firstIndex(where: { $0.id == id }) else { return id ?? "" }
        return RoutineStepsPage.label(of: steps[i], at: i)
    }

    func load() async {
        do {
            health = try await api.routineHealth(routine.id)
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    func act(_ f: HealthFinding, apply: Bool) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                health = try await api.actOnFinding(routine.id, FindingAction(code: f.code, step: f.step, apply: apply))
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// A finding in words; one of a code this app does not know yet is shown by its code.
    static func words(_ f: HealthFinding, step: String) -> String {
        let n = Int(f.count ?? 0)
        switch f.code {
        case "failing": return n <= 1 ? String(localized: "Its last run failed.") : String(localized: "Its last \(n) runs failed.")
        case "turned-off": return n <= 1 ? String(localized: "It turned itself off after a failed run.") : String(localized: "It turned itself off after \(n) failed runs in a row.")
        case "step-fails": return n <= 1 ? String(localized: "\(step) failed once and has no way to go on.") : String(localized: "\(step) failed \(n) times and has no way to go on.")
        case "wait-times-out": return n <= 1 ? String(localized: "\(step) ran out of time once before it was answered.") : String(localized: "\(step) ran out of time \(n) times before it was answered.")
        case "mostly-quiet":
            let cost = f.costUsd.map { " " + String(localized: "They cost \($0.formatted(.currency(code: "USD"))).") } ?? ""
            return String(localized: "Most of its last \(n) runs had nothing to say; a check before them could save those turns.") + cost
        case "idle": return String(localized: "It has not run for 30 days.")
        case "signed-out": return String(localized: "Its bot's sign-in was refused, so its times are skipped; sign the bot's provider in again and run it by hand once.")
        // Today lists a trigger that cannot work among the findings, by the same codes the health page shows.
        default: return problemWords(f.code)
        }
    }

    /// What the person can send the routine's bot about a finding; none for one a button already settles.
    static func question(_ f: HealthFinding, name: String, step: String) -> String? {
        switch f.code {
        case "failing": String(localized: "My routine “\(name)” keeps failing in its recent runs. Read the routine and its recent runs, tell me why it fails and suggest a fix. Ask me before you change the routine.")
        case "turned-off": String(localized: "My routine “\(name)” switched itself off after failing too many times in a row. Read the routine and its recent runs, tell me why and suggest a fix. Ask me before you change the routine or turn it on.")
        case "step-fails": String(localized: "\(step) of my routine “\(name)” keeps ending in an error. Read the routine and its recent runs, tell me why that step fails and suggest a fix. Ask me before you change the routine.")
        case "mostly-quiet": String(localized: "My routine “\(name)” finds nothing to report in most of its runs. Read the routine and see whether it could start only when what it waits for happens (a mail, a call to its web address, a new table row, a WhatsApp message) instead of on its clock. If not, suggest a check that can run without AI before you do (a page, a file, a mail, a number). Ask me before you change the routine.")
        case "idle": String(localized: "My routine “\(name)” has not run in 30 days. Read the routine, find out why what it waits for never came, and suggest what to do. Ask me before you change the routine.")
        default: nil
        }
    }

    static func problemWords(_ code: String) -> String {
        switch code {
        case "email-needs-gmail": String(localized: "The email trigger cannot read your Gmail. Connect it in Settings, under Connections.")
        case "email-needs-outlook": String(localized: "The email trigger cannot read your Outlook. Connect it in Settings, under Connections.")
        case "calendar-needs-google": String(localized: "The calendar trigger cannot read your Google Calendar. Connect it in Settings, under Connections.")
        case "signin-lost": String(localized: "Its bot's sign-in was refused, so its times are skipped; sign the bot's provider in again and run it by hand once.")
        default: code
        }
    }
}
