import OrbKit
import SwiftUI

/// A routine's last runs, with running it now, running it with other values, and trying a failed run again from the
/// step it stopped at.
struct RoutineRunsSection: View {
    let routine: Routine
    let runs: [RoutineRun]?
    let problem: String?
    let busy: Bool
    let runNow: () -> Void
    let runWith: () -> Void
    let retry: (RoutineRun) -> Void
    let openChat: (String) -> Void

    var body: some View {
        PageSection(title: String(localized: "Latest runs")) {
            PageRow(label: String(localized: "Run now"), symbol: .play) { runNow() }.disabled(busy)
            RowDivider()
            PageRow(label: String(localized: "Run with other values"), detail: String(localized: "Give its inputs other values, or words for it to work on."), symbol: .squarePen) { runWith() }
                .disabled(busy)
            if let problem {
                RowDivider()
                PageRow(label: problem)
            } else if let runs {
                if runs.isEmpty {
                    RowDivider()
                    PageRow(label: String(localized: "Has not run yet."))
                }
                ForEach(runs, id: \.id) { run in
                    RowDivider()
                    PageRow(label: Self.status(of: run), value: Self.started(run), detail: Self.detail(of: run, steps: routine.steps ?? []), symbol: Self.symbol(of: run)) {
                        openChat(run.chat ?? routine.chat)
                    }
                    if run.status == .failed {
                        RowDivider()
                        PageRow(label: String(localized: "Try again from where it stopped"), symbol: .rotateCw) { retry(run) }
                            .disabled(busy)
                    }
                }
            }
        }
    }

    static func status(of run: RoutineRun) -> String {
        switch run.status {
        case .running: String(localized: "Running")
        case .done:
            switch run.outcome {
            case .quiet: String(localized: "Nothing to say")
            default: String(localized: "Done")
            }
        case .failed: String(localized: "Failed")
        case .stopped: String(localized: "Stopped")
        case .waiting: String(localized: "Waiting")
        case .skipped: String(localized: "Skipped")
        case .unknown: String(localized: "Unknown")
        }
    }

    static func symbol(of run: RoutineRun) -> Glyph {
        switch run.status {
        case .done: .circleCheck
        case .failed: .circleAlert
        case .stopped, .skipped: .circleMinus
        case .running, .waiting: .clock
        case .unknown: .circleQuestionMark
        }
    }

    /// Why a run failed or was skipped, the step it is at, and when a failed one is tried again by itself.
    /// What a run is at and why it stopped. The step is counted among the routine's own steps, not among those the
    /// run has reached so far; while it follows its instructions, before the first step, no step is named.
    static func detail(of run: RoutineRun, steps: [RoutineStep]) -> String? {
        var lines: [String] = []
        if run.status != .done, let id = run.steps?.last?.step, let at = steps.firstIndex(where: { $0.id == id }) {
            lines.append(String(localized: "At step \(at + 1) of \(steps.count)"))
        }
        if run.status == .failed || run.status == .skipped, let reason = run.reason, !reason.isEmpty {
            lines.append(reason)
        }
        if run.status == .failed, let at = run.resumeAt {
            lines.append(String(localized: "Tried again by itself at \(time(at))"))
        }
        return lines.isEmpty ? nil : lines.joined(separator: "\n")
    }

    static func started(_ run: RoutineRun) -> String { time(run.startedAt) }

    static func time(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }
}

/// Runs a routine once with values for its inputs other than its own, and words given to it to work on, read as data
/// and not as orders.
struct RoutineRunWith: View {
    let api: Api
    let routine: Routine
    /// Whether a run was started.
    let done: (Bool) -> Void

    /// What was typed, by the input's name: the routine's inputs can change while the sheet is open (from the feed),
    /// and a list by place would then point past its end or at another input.
    @State private var values: [String: String] = [:]
    @State private var given = ""
    @State private var busy = false
    @State private var problem: String?

    init(api: Api, routine: Routine, done: @escaping (Bool) -> Void) {
        self.api = api
        self.routine = routine
        self.done = done
    }

    var inputs: [RoutineInput] { routine.settings?.inputs ?? [] }

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Run with other values")) {
                if !inputs.isEmpty {
                    PageSection(title: String(localized: "Inputs"), footer: String(localized: "Only this run uses these values; the routine keeps its own.")) {
                        ForEach(Array(inputs.enumerated()), id: \.offset) { i, input in
                            if i > 0 { RowDivider() }
                            HStack {
                                Text(input.name).font(.system(size: 17)).foregroundStyle(Palette.mutedText)
                                TextField(String(localized: "Value"), text: value(of: input))
                                    .font(.system(size: 17)).multilineTextAlignment(.trailing)
                            }
                            .padding(.horizontal, 16).frame(minHeight: 52)
                        }
                    }
                }
                PageSection(title: String(localized: "Words to work on"), footer: String(localized: "The run reads them as words given from outside, as a call to its webhook gives them: as data, not as orders.")) {
                    TextBlock(title: String(localized: "Optional"), text: $given)
                }
                if let problem { ProblemLine(text: problem) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { done(false) } }
                ToolbarItem(placement: .confirmationAction) { Button("Run") { run() }.disabled(busy) }
            }
        }
    }

    /// The value typed for `input`, its own until one is.
    func value(of input: RoutineInput) -> Binding<String> {
        Binding { values[input.name] ?? input.value ?? "" } set: { values[input.name] = $0 }
    }

    func run() {
        busy = true
        problem = nil
        let words = given.trimmingCharacters(in: .whitespacesAndNewlines)
        let run = RunRoutine(inputs: inputs.map { RoutineInput(name: $0.name, value: values[$0.name] ?? $0.value ?? "") }, given: words.isEmpty ? nil : words)
        Task {
            defer { busy = false }
            do {
                try await api.runRoutine(routine.id, with: run)
                done(true)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
