import OrbKit
import SwiftUI

/// What runs after a routine's own instructions, in order: steps are added, opened to be written, moved and taken
/// out here, and kept by the routine's page until it is saved.
struct RoutineStepsPage: View {
    @Binding var steps: [RoutineStep]
    /// The routine's own bot.
    let bot: String
    let bots: [Bot]

    /// The step being written, by id.
    struct Opened: Hashable, Identifiable {
        let id: String
    }

    @State private var opened: Opened?

    var writable: Bool { RoutineSteps.writable(steps) }

    var body: some View {
        Page(title: String(localized: "Steps")) {
            PageSection(footer: writable
                ? String(localized: "After its instructions, the routine runs these in order. Each step is given what the one before it gave.")
                : String(localized: "A step of this routine is of a kind this app cannot write, so the steps are shown and left as they are.")) {
                if steps.isEmpty {
                    PageRow(label: String(localized: "No steps yet: only its instructions run."))
                }
                ForEach(Array(steps.enumerated()), id: \.element.id) { i, step in
                    if i > 0 { RowDivider() }
                    if writable {
                        PageRow(label: Self.label(of: step, at: i), detail: Self.summary(of: step, in: steps, bots: bots)) { opened = Opened(id: step.id) }
                    } else {
                        PageRow(label: Self.label(of: step, at: i), detail: Self.summary(of: step, in: steps, bots: bots))
                    }
                }
            }
            if writable {
                PageSection {
                    if steps.count < RoutineSteps.max {
                        Menu {
                            ForEach(Array(Self.kinds.enumerated()), id: \.offset) { _, kind in
                                Button(Self.title(of: kind)) { add(kind) }
                            }
                        } label: {
                            PageRow(label: String(localized: "Add a step"), symbol: .plus).content(chevron: false)
                        }
                    } else {
                        PageRow(label: String(localized: "A routine holds \(RoutineSteps.max) steps at most."))
                    }
                }
            }
        }
        .navigationDestination(item: $opened) { opened in
            RoutineStepEditor(steps: $steps, id: opened.id, bot: bot, bots: bots) { self.opened = nil }
        }
    }

    func add(_ kind: StepKind) {
        guard let out = RoutineSteps.inserted(steps, kind: kind, at: steps.count) else { return }
        steps = out
        if let new = out.last { opened = Opened(id: new.id) }
    }

    static let kinds: [StepKind] = [.agent, .notify, .approval, .wait, .fetch, .extract, .command]

    static func label(of step: RoutineStep, at i: Int) -> String {
        String(localized: "Step \(i + 1): \(title(of: step.kind))")
    }

    static func title(of kind: StepKind) -> String {
        switch kind {
        case .agent: String(localized: "Bot step")
        case .notify: String(localized: "Notification")
        case .fetch: String(localized: "Read address")
        case .extract: String(localized: "Take values")
        case .wait: String(localized: "Wait")
        case .approval: String(localized: "Approval")
        case .command: String(localized: "Command")
        case .unknown(let kind): kind
        }
    }

    /// The lines that say what a step does and where it goes, or that nothing is written yet.
    static func summary(of step: RoutineStep, in steps: [RoutineStep], bots: [Bot]) -> String {
        let text: String? = switch step.kind {
        case .agent: step.prompt
        // The server writes a field a step does not use as empty, not as missing.
        case .notify: step.text.flatMap { $0.isEmpty ? nil : $0 } ?? (step.withBefore == true ? String(localized: "What the step before gave") : nil)
        case .fetch: step.url
        case .extract: step.fields
        case .wait: waitWords(step)
        case .approval: step.question
        case .command: step.command
        case .unknown: nil
        }
        var lines: [String] = []
        let line = text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        lines.append(line.isEmpty ? String(localized: "Nothing written yet") : line)
        if case .agent = step.kind, let other = step.bot, let name = bots.first(where: { $0.id == other })?.name {
            lines.append(String(localized: "Asks \(name)"))
        }
        if step.when != nil { lines.append(String(localized: "Only under a condition")) }
        let name = { (id: String) -> String in
            steps.firstIndex { $0.id == id }.map { String(localized: "step \($0 + 1)") } ?? id
        }
        if let next = step.next {
            lines.append(next == RoutineSteps.end ? String(localized: "Then the run ends") : String(localized: "Then goes to \(name(next))"))
        }
        if let to = step.onError { lines.append(String(localized: "If it fails, goes to \(name(to))")) }
        if let to = step.onReject { lines.append(String(localized: "If turned down, goes to \(name(to))")) }
        return lines.joined(separator: "\n")
    }

    static func waitWords(_ step: RoutineStep) -> String {
        switch step.on {
        case .webhook: String(localized: "Until its webhook is called")
        case .mail: String(localized: "Until a mail arrives")
        case .reply: String(localized: "Until you answer in its chat")
        case .unknown(let on): on
        case nil: String(localized: "\(Int(step.minutes ?? 60)) minutes")
        }
    }
}
