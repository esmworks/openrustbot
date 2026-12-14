import OrbKit
import SwiftUI

/// Tries a routine without touching what runs: a rehearsal runs its instructions once and only writes down each step
/// that would change something; advice has the bot read the last runs and propose better instructions. A rehearsal
/// may run on another model, with the words a past run was given, or try one bot step alone.
struct RoutineTrialsPage: View {
    let api: Api
    let routine: Routine
    /// The steps as the routine's page holds them, saved or not.
    let steps: [RoutineStep]
    let engine: String
    /// The instructions written on the routine's page when they differ from the saved ones: a rehearsal tries them.
    let changedPrompt: String?
    let openChat: (String) -> Void
    /// Puts a bot's advice into the routine's page.
    let take: (RoutineAdvice) -> Void

    /// The past runs a rehearsal may take words from, at most as many as the server rehearses one after another.
    static let runsOffered = 5

    @State private var trials: [RoutineTrial]?
    @State private var runs: [RoutineRun] = []
    @State private var model = ""
    @State private var effort = ""
    @State private var replay: String?
    @State private var replayAll = false
    @State private var step: String?
    @State private var busy = false
    @State private var problem: String?
    @State private var opened: OpenedTrial?

    var agentSteps: [(index: Int, step: RoutineStep)] {
        steps.enumerated().filter { $0.element.kind == .agent }.map { (index: $0.offset, step: $0.element) }
    }

    var offered: [RoutineRun] { Array(runs.filter { $0.status != .skipped }.prefix(Self.runsOffered)) }

    var body: some View {
        Page(title: String(localized: "Rehearse and get advice")) {
            PageSection(footer: changedPrompt == nil
                ? String(localized: "Nothing of the routine is touched: no run is recorded, and each step that would change something is only written down.")
                : String(localized: "The rehearsal tries the instructions as written on the page, not yet saved.")) {
                PageRow(label: String(localized: "Rehearse"), detail: madeWith, symbol: .play) { rehearse() }.disabled(busy)
                RowDivider()
                PageRow(label: String(localized: "Suggest improvements"), detail: String(localized: "The bot reads the last runs and proposes better instructions."), symbol: .sparkles) {
                    start(StartTrial(kind: .advice))
                }
                .disabled(busy)
            }
            PageSection(title: String(localized: "More ways to rehearse")) {
                ModelPicker(api: api, engine: engine, model: $model, effort: $effort, showsEffort: false)
                if !agentSteps.isEmpty {
                    RowDivider()
                    MenuRow(label: String(localized: "What it rehearses"), value: stepName(step)) {
                        MenuChoice(title: String(localized: "The whole routine"), picked: step == nil) { step = nil }
                        ForEach(agentSteps, id: \.step.id) { s in
                            MenuChoice(title: RoutineStepsPage.label(of: s.step, at: s.index), picked: step == s.step.id) { step = s.step.id }
                        }
                    }
                }
                if !offered.isEmpty {
                    RowDivider()
                    MenuRow(label: String(localized: "With what a past run was given"), value: replayName) {
                        MenuChoice(title: String(localized: "None"), picked: replay == nil && !replayAll) { (replay, replayAll) = (nil, false) }
                        ForEach(offered, id: \.id) { run in
                            MenuChoice(title: RoutineRunsSection.started(run), picked: !replayAll && replay == run.id) { (replay, replayAll) = (run.id, false) }
                        }
                        if offered.count > 1 {
                            MenuChoice(title: String(localized: "All \(offered.count), one after another"), picked: replayAll) { (replay, replayAll) = (nil, true) }
                        }
                    }
                }
            }
            if let problem { ProblemLine(text: problem) }
            if let trials, !trials.isEmpty {
                PageSection(title: String(localized: "Latest trials")) {
                    ForEach(Array(trials.enumerated()), id: \.element.id) { i, trial in
                        if i > 0 { RowDivider() }
                        PageRow(label: Self.title(of: trial), value: RoutineRunsSection.time(trial.startedAt),
                                detail: Self.line(of: trial), symbol: Self.symbol(of: trial)) { opened = OpenedTrial(trial: trial) }
                    }
                }
            }
        }
        .navigationDestination(item: $opened) { o in
            RoutineTrialView(trial: trials?.first { $0.id == o.trial.id } ?? o.trial, steps: steps, openChat: openChat, take: take)
        }
        .task { await load() }
        .task(id: running) {
            // A trial's bot works in a chat of its own; while one runs it is read again until it ends.
            guard running else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(3))
                await load()
            }
        }
    }

    var running: Bool { trials?.contains { $0.status == .running } == true }

    var madeWith: String {
        var parts: [String] = []
        if !model.isEmpty { parts.append(String(localized: "On \(model)")) }
        if replay != nil || replayAll { parts.append(String(localized: "A past run's words")) }
        if let step { parts.append(stepName(step)) }
        return parts.isEmpty ? String(localized: "As written") : parts.joined(separator: " · ")
    }

    var replayName: String {
        if replayAll { return String(localized: "All \(offered.count), one after another") }
        guard let replay, let run = offered.first(where: { $0.id == replay }) else { return String(localized: "None") }
        return RoutineRunsSection.started(run)
    }

    func stepName(_ id: String?) -> String {
        guard let id, let i = steps.firstIndex(where: { $0.id == id }) else { return String(localized: "The whole routine") }
        return RoutineStepsPage.label(of: steps[i], at: i)
    }

    func rehearse() {
        start(StartTrial(kind: .rehearsal, prompt: changedPrompt, replay: replayAll ? nil : replay,
                         replays: replayAll ? offered.map(\.id) : nil, model: model.isEmpty ? nil : model, step: step))
    }

    func start(_ trial: StartTrial) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let started = try await api.startRoutineTrial(routine.id, trial)
                trials = [started] + (trials ?? []).filter { $0.id != started.id }
                await load()
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func load() async {
        do {
            trials = try await api.routineTrials(routine.id)
            if runs.isEmpty { runs = (try? await api.routineRuns(routine.id)) ?? [] }
        } catch {
            // The reading again while a trial runs is dropped as soon as none runs; that is no failure.
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    static func title(of trial: RoutineTrial) -> String {
        trial.kind == .advice ? String(localized: "Suggestion") : String(localized: "Rehearsal")
    }

    static func line(of trial: RoutineTrial) -> String? {
        switch trial.status {
        case .running: return trial.kind == .advice ? String(localized: "Reading the last runs…") : String(localized: "Rehearsing…")
        case .failed: return trial.error.map { String(localized: "The trial did not finish: \($0)") }
        default:
            if trial.kind == .advice { return trial.advice?.why }
            let would = (trial.steps ?? []).filter { $0.done != true }.count
            return would == 0 ? String(localized: "It would change nothing.") : String(localized: "It would change \(would) things.")
        }
    }

    static func symbol(of trial: RoutineTrial) -> Glyph {
        switch trial.status {
        case .running: .clock
        case .failed, .unknown: .circleAlert
        case .done: trial.kind == .advice ? .sparkles : .circleCheck
        }
    }
}

/// A trial as a page to open: trials are compared by id only, as a running one changes while it is open.
struct OpenedTrial: Hashable, Identifiable {
    let trial: RoutineTrial
    var id: String { trial.id }
    static func == (a: Self, b: Self) -> Bool { a.id == b.id }
    func hash(into h: inout Hasher) { h.combine(id) }
}

/// One trial: what the bot looked at and would have done, its answer, or its advice to take.
struct RoutineTrialView: View {
    let trial: RoutineTrial
    let steps: [RoutineStep]
    let openChat: (String) -> Void
    let take: (RoutineAdvice) -> Void

    var body: some View {
        Page(title: RoutineTrialsPage.title(of: trial)) {
            if let line = RoutineTrialsPage.line(of: trial) {
                PageSection { PageRow(label: line, symbol: RoutineTrialsPage.symbol(of: trial)) }
            }
            let done = trial.steps ?? []
            if !done.isEmpty {
                PageSection(title: String(localized: "What it did"), footer: String(localized: "It only read where it looked; each step that would change something was only written down.")) {
                    ForEach(Array(done.enumerated()), id: \.offset) { i, s in
                        if i > 0 { RowDivider() }
                        PageRow(label: s.done == true ? String(localized: "Looked: \(s.tool)") : String(localized: "Would: \(s.tool)"), detail: s.summary,
                                symbol: s.done == true ? .search : .pencil)
                    }
                }
            }
            if let answer = trial.answer, !answer.isEmpty {
                PageSection(title: String(localized: "Its answer")) {
                    Text(answer).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(16)
                }
            }
            if let advice = trial.advice {
                adviceSection(advice)
            }
            PageSection {
                PageRow(label: String(localized: "Open its chat"), symbol: .messageCircle) { openChat(trial.chat) }
            }
        }
    }

    @ViewBuilder
    func adviceSection(_ advice: RoutineAdvice) -> some View {
        PageSection(title: String(localized: "Why")) {
            Text(advice.why).font(.system(size: 16)).foregroundStyle(Palette.foreground)
                .frame(maxWidth: .infinity, alignment: .leading).padding(16)
        }
        PageSection(title: String(localized: "New instructions")) {
            Text(advice.prompt).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading).padding(16)
        }
        ForEach(advice.steps ?? [], id: \.id) { a in
            let name = steps.firstIndex { $0.id == a.id }.map { RoutineStepsPage.label(of: steps[$0], at: $0) } ?? a.id
            PageSection(title: String(localized: "New instructions for \(name)")) {
                Text(a.prompt).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(16)
            }
        }
        PageSection(footer: String(localized: "They go into the routine's page; save it to keep them.")) {
            PageRow(label: String(localized: "Use these instructions"), symbol: .check) { take(advice) }
        }
    }
}
