import OrbKit
import SwiftUI

/// The run that waits, with the answers it takes: an approval is approved, turned down or sent back with what to
/// change, and a wait goes on now or stops.
struct RoutineWaitingSection: View {
    let api: Api
    let routine: Routine
    let run: RoutineRun
    /// Called with what to say once the answer is in.
    let answered: (String) async -> Void

    @State private var change = ""
    @State private var busy = false
    @State private var whole = false
    @State private var problem: String?

    var at: StepRun? { (run.steps ?? []).last { $0.status == .waiting } }
    var step: RoutineStep? { at?.step.flatMap { id in (routine.steps ?? []).first { $0.id == id } } }
    var asks: Bool { step?.kind == .approval || !(at?.reason ?? "").isEmpty }
    /// What the step before it brought, which is what the approval is about.
    var brought: String? {
        guard asks, let at else { return nil }
        return (run.steps ?? []).last { $0.position < at.position && !($0.output ?? "").isEmpty }?.output
    }
    var until: String? { run.resumeAt.map(RoutineRunsSection.time) }

    var body: some View {
        PageSection(title: asks ? String(localized: "Waiting for your approval") : until.map { String(localized: "Waiting until \($0)") } ?? String(localized: "Waiting"),
                    footer: asks ? until.map { String(localized: "Without an answer by \($0), the run stops.") } : nil) {
            if asks, let question = at?.reason, !question.isEmpty {
                Text(question).font(.system(size: 17)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(16)
                RowDivider()
            }
            if let brought {
                PageRow(label: String(localized: "Result"), detail: whole ? nil : brought, symbol: nil) { whole.toggle() }
                if whole { PageHint(brought) }
                RowDivider()
            }
            PageRow(label: asks ? String(localized: "Approve") : String(localized: "Go on now"), symbol: .check) { answer(yes: true) }
            RowDivider()
            PageRow(label: asks ? String(localized: "Turn down") : String(localized: "Stop"), symbol: .x, destructive: true) { answer(yes: false) }
            // Only an approval after a bot step has a bot to send it back to.
            if step?.kind == .approval {
                RowDivider()
                TextBlock(title: String(localized: "Or say what to change"), text: $change)
                PageHint(String(localized: "The bot step before it does its work again with these words, and you are asked again."))
                if !words.isEmpty {
                    RowDivider()
                    PageRow(label: String(localized: "Send back with this"), symbol: .reply) { answer(yes: false, change: words) }
                }
            }
        }
        .disabled(busy)
        if let problem { ProblemLine(text: problem, comes: true) }
    }

    var words: String { change.trimmingCharacters(in: .whitespacesAndNewlines) }

    func answer(yes: Bool, change: String? = nil) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                try await api.answerRun(routine.id, AnswerRun(yes: yes, change: change))
                self.change = ""
                await answered(change != nil ? String(localized: "Sent back; the bot is doing it again.")
                    : yes ? String(localized: "The run goes on.") : String(localized: "The run was turned down."))
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
