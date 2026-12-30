import OrbKit
import SwiftUI

/// Makes a routine of a bot, or changes one. The page holds the routine as it is being written: its name, what it
/// does and when, and behind rows of their own its steps, settings and checks. Those pages write into this one, and
/// Save sends what changed in one go. A saved routine also has its runs, rehearsals, health and saved versions.
struct RoutineEditor: View {
    let store: ChatStore
    let api: Api
    /// The bot the routine belongs to.
    let bot: String
    /// None makes a new routine.
    let routine: Routine?
    let openChat: (String) -> Void
    /// Opens another routine, as a copy is opened once it is made.
    var openRoutine: (String) -> Void = { _ in }

    /// The pages a routine's parts are written and read on.
    enum Part: Hashable, Identifiable {
        case steps, settings, checks, trials, health, versions, templates
        var id: Self { self }
    }

    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    @State private var prompt: String
    @State private var enabled: Bool
    @State private var draft: ScheduleDraft
    @State private var steps: [RoutineStep]
    @State private var settings: RoutineSettings
    @State private var part: Part?
    @State private var runs: [RoutineRun]?
    @State private var runsProblem: String?
    @State private var busy = false
    @State private var problem: String?
    @State private var note: String?
    /// What just came into the page, said at its top: a template or a version changes what is there.
    @State private var said: String?
    @State private var asking = false
    @State private var runningWith = false
    /// The routine as the page opened it, which the fields started from. The routine given to the page follows the
    /// feed while it is open (a run, a change from another device): what differs from it was not all written here.
    @State private var openedAs: Routine?

    init(store: ChatStore, api: Api, bot: String, routine: Routine?, start: (words: String, schedule: Schedule?)? = nil,
         openChat: @escaping (String) -> Void, openRoutine: @escaping (String) -> Void = { _ in }) {
        self.store = store
        self.api = api
        self.bot = bot
        self.routine = routine
        self.openChat = openChat
        self.openRoutine = openRoutine
        _openedAs = State(initialValue: routine)
        // A new one can start from words the person keeps sending: they are what it does, and their beginning its name.
        _name = State(initialValue: routine?.name ?? start.map { String($0.words.split(whereSeparator: \.isWhitespace).prefix(6).joined(separator: " ").prefix(60)) } ?? "")
        _prompt = State(initialValue: routine?.prompt ?? start?.words ?? "")
        // A new routine starts on, as the desktop's does.
        _enabled = State(initialValue: routine?.enabled ?? true)
        _draft = State(initialValue: (routine?.schedule ?? start?.schedule).map { ScheduleDraft($0) } ?? ScheduleDraft())
        _steps = State(initialValue: routine?.steps ?? [])
        _settings = State(initialValue: routine?.settings ?? RoutineSettings())
    }

    /// The time zone the schedule is read in: the routine's own, the phone's for a new one.
    var zone: String { routine?.timezone ?? TimeZone.current.identifier }
    var trimmedName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    var trimmedPrompt: String { prompt.trimmingCharacters(in: .whitespacesAndNewlines) }
    var engine: String { store.bots.first { $0.id == bot }?.engine ?? "claude" }

    /// Only what differs from the saved routine is sent. Steps and settings are sent whole, so they go only when
    /// they were changed here; a schedule this app cannot write is never sent.
    var change: EditRoutine {
        var c = EditRoutine()
        guard let routine = openedAs else { return c }
        if trimmedName != routine.name { c.name = trimmedName }
        if trimmedPrompt != routine.prompt { c.prompt = trimmedPrompt }
        if enabled != routine.enabled { c.enabled = enabled }
        if draft != ScheduleDraft(routine.schedule), let schedule = draft.schedule { c.schedule = schedule }
        if steps != (routine.steps ?? []) { c.steps = steps }
        if settings.tidied != (routine.settings ?? RoutineSettings()) { c.settings = settings.tidied }
        return c
    }

    var changed: Bool {
        routine == nil ? !(trimmedName.isEmpty && trimmedPrompt.isEmpty) : change != EditRoutine()
    }

    var ready: Bool {
        !trimmedName.isEmpty && !trimmedPrompt.isEmpty && draft.problem == nil && (routine == nil || change != EditRoutine())
    }

    var body: some View {
        Page(title: routine == nil ? String(localized: "New routine") : String(localized: "Edit routine")) {
            if let routine, let run = runs?.first, run.status == .waiting {
                RoutineWaitingSection(api: api, routine: routine, run: run) { said in
                    self.said = said
                    await loadRuns()
                }
            }
            if let said { Text(said).font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16) }
            if routine == nil {
                PageSection {
                    PageRow(label: String(localized: "Start from a template"), detail: String(localized: "It fills the page; change anything before you save."), symbol: .layoutGrid) { part = .templates }
                }
            }
            PageSection {
                TextRow(title: String(localized: "Name"), text: $name)
                RowDivider()
                ToggleRow(label: String(localized: "On"), isOn: $enabled)
            }
            PageSection(title: String(localized: "What should it do?"), footer: String(localized: "Each time the routine runs, the bot does this first.")) {
                TextBlock(title: String(localized: "Summarize the day's calendar and important emails"), text: $prompt)
            }
            PageSection(title: String(localized: "When"), footer: String(localized: "Times follow the \(zone) time zone.")) {
                RoutineSchedule(draft: $draft)
            }
            if let problem = draft.problem { ProblemLine(text: problem) }
            partsSection
            if let routine {
                RoutineRunsSection(routine: routine, runs: runs, problem: runsProblem, busy: busy,
                                   runNow: { runNow(routine) }, runWith: { runningWith = true },
                                   retry: { retry(routine, $0) }, openChat: openChat)
                testSection
            }
            if let problem { ProblemLine(text: problem, comes: true) }
            if let note { Text(note).font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16) }
            if let routine {
                PageSection {
                    PageRow(label: String(localized: "Make a copy"), detail: String(localized: "The copy starts off, so a change can be tried without touching what runs."), symbol: .copy) { copy(routine) }
                    RowDivider()
                    PageRow(label: String(localized: "Delete routine"), symbol: .trash, destructive: true) { asking = true }
                }
                .disabled(busy)
                .confirmationDialog(String(localized: "Delete routine"), isPresented: $asking, titleVisibility: .visible) {
                    Button("Delete", role: .destructive) { delete(routine) }
                    Button("Cancel", role: .cancel) {}
                } message: {
                    Text("Delete the routine \"\(routine.name)\"? Its chat stays.")
                }
            }
        }
        .navigationBarBackButtonHidden(true)
        .interactiveDismissDisabled(changed)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            ToolbarItem(placement: .confirmationAction) {
                Button("Save") { save() }.disabled(!ready || busy)
            }
        }
        .navigationDestination(item: $part) { part in destination(part) }
        .sheet(isPresented: $runningWith) {
            if let routine {
                RoutineRunWith(api: api, routine: routine) { started in
                    runningWith = false
                    if started {
                        note = String(localized: "Started.")
                        Task { await loadRuns() }
                    }
                }
            }
        }
        .task { await loadRuns() }
        .task(id: runsGoing) {
            // A run that is working is read again until it ends, so one started here is seen to finish; one that
            // waits for a reply or a mail can wait for days and is left to the next time the page opens.
            guard runsGoing else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(3))
                await loadRuns()
            }
        }
    }

    var runsGoing: Bool { runs?.contains { $0.status == .running } == true }

    // MARK: Parts

    var partsSection: some View {
        PageSection(title: String(localized: "How it runs")) {
            PageRow(label: String(localized: "Steps"), value: steps.isEmpty ? String(localized: "None") : String(steps.count), symbol: .listTodo) { part = .steps }
            RowDivider()
            PageRow(label: String(localized: "Triggers and settings"), value: triggerCount == 0 ? nil : String(triggerCount), symbol: .slidersHorizontal) { part = .settings }
            RowDivider()
            PageRow(label: String(localized: "Checks before a run"), value: checkCount == 0 ? String(localized: "None") : String(checkCount), symbol: .shieldCheck) { part = .checks }
        }
    }

    var testSection: some View {
        PageSection(title: String(localized: "Try and look back")) {
            PageRow(label: String(localized: "Rehearse and get advice"), detail: String(localized: "Runs the instructions once without changing anything, or has the bot read the last runs."), symbol: .sparkles) { part = .trials }
            RowDivider()
            PageRow(label: String(localized: "Health"), detail: String(localized: "How its runs of the last 30 days went."), symbol: .trendingUp) { part = .health }
            RowDivider()
            PageRow(label: String(localized: "Saved versions"), symbol: .history) { part = .versions }
        }
    }

    /// How many ways besides its clock start it.
    var triggerCount: Int {
        let s = settings
        return [s.email != nil, s.table != nil, s.slack != nil, s.teams != nil, s.telegram != nil, s.calendar != nil, s.whatsapp != nil, s.onStartup == true, routine?.webhook != nil]
            .filter { $0 }.count
    }

    /// How many checks with no AI hold a run back.
    var checkCount: Int {
        let s = settings
        let plain = [s.watchUrl, s.checkUrl, s.checkFile].compactMap { $0 }.filter { !$0.isEmpty }.count
        return (s.checks ?? []).count + plain + (s.watchTool != nil ? 1 : 0) + (s.checkTable != nil ? 1 : 0) + ((s.checkArrived ?? []).isEmpty ? 0 : 1)
    }

    @ViewBuilder
    func destination(_ part: Part) -> some View {
        switch part {
        case .templates:
            RoutineTemplatesPage { fill($0) }
        case .steps:
            RoutineStepsPage(steps: $steps, bot: bot, bots: store.bots)
        case .settings:
            RoutineSettingsPage(api: api, routine: routine, bot: bot, engine: engine, settings: $settings)
        case .checks:
            RoutineChecksPage(api: api, bot: bot, settings: $settings, timed: draft.kind != .manual)
        case .trials:
            if let routine {
                RoutineTrialsPage(api: api, routine: routine, steps: steps, engine: engine,
                                  changedPrompt: trimmedPrompt != routine.prompt ? trimmedPrompt : nil,
                                  openChat: openChat) { take($0) }
            }
        case .health:
            if let routine {
                RoutineHealthPage(api: api, store: store, routine: routine, steps: steps, openChat: openChat) { turnOn(routine) }
            }
        case .versions:
            if let routine {
                RoutineVersionsPage(api: api, routine: routine) { restore($0, whole: $1) }
            }
        }
    }

    /// A template goes into the new routine's page, to be changed and saved as the person likes.
    func fill(_ t: RoutineTemplate) {
        name = t.name
        prompt = t.prompt
        draft = ScheduleDraft(t.schedule)
        steps = t.steps
        settings = t.settings
        part = nil
        said = t.id == "urgent" ? String(localized: "The template is on the page. It reads mail sent to the bot's own address; nothing is saved yet.")
            : String(localized: "The template is on the page; nothing is saved yet.")
    }

    /// A saved version's instructions go into the page, and with `whole` its steps, model and checks too; a save
    /// keeps them.
    func restore(_ version: RoutineVersion, whole: Bool) {
        prompt = version.prompt
        if whole {
            steps = version.steps ?? []
            settings.model = version.model
            // A version kept before versions held checks leaves the present ones.
            if let checks = version.checks { settings.checks = checks }
        }
        part = nil
        said = String(localized: "The version is written into the page. Save to keep it.")
    }

    /// A bot's advice goes into the page, to be saved or not. A step taken out since it was asked is left out of it.
    func take(_ advice: RoutineAdvice) {
        prompt = advice.prompt
        for a in advice.steps ?? [] {
            if let i = steps.firstIndex(where: { $0.id == a.id }) { steps[i].prompt = a.prompt }
        }
        part = nil
        said = String(localized: "The suggestion is in the instructions; save to keep it.")
    }

    // MARK: Runs

    func loadRuns() async {
        guard let routine else { return }
        do {
            runs = try await api.routineRuns(routine.id)
            runsProblem = nil
        } catch {
            // A read the page dropped as it went away, or as a newer one began, is no failure.
            if !Task.isCancelled { runsProblem = error.localizedDescription }
        }
    }

    func retry(_ routine: Routine, _ run: RoutineRun) {
        act {
            _ = try await api.retryRoutineRun(routine.id, run: run.id)
            note = String(localized: "It goes on from the step it stopped at.")
            await loadRuns()
        }
    }

    /// Turns a routine on that turned itself off after failures; the page's switch follows, so a later save keeps
    /// it on.
    func turnOn(_ routine: Routine) {
        enabled = true
        act {
            var c = EditRoutine()
            c.enabled = true
            _ = try await api.editRoutine(routine.id, c)
            // Saved now, so it is no change of the page's.
            openedAs?.enabled = true
            note = String(localized: "It is on again.")
        }
    }

    /// Starts a run of the routine as it is saved; its answer arrives in the routine's chat.
    func runNow(_ routine: Routine) {
        act {
            try await api.runRoutine(routine.id)
            note = changed ? String(localized: "Started with the routine as it was saved.") : String(localized: "Started.")
            await loadRuns()
        }
    }

    // MARK: Actions

    func act(_ work: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        note = nil
        said = nil
        Task {
            defer { busy = false }
            do { try await work() } catch { problem = error.localizedDescription }
        }
    }

    func save() {
        if let wrong = settings.tidied.problem {
            problem = wrong.words
            return
        }
        act {
            if let routine {
                _ = try await api.editRoutine(routine.id, change)
            } else if let schedule = draft.schedule {
                _ = try await api.newRoutine(
                    bot: bot,
                    NewRoutine(name: trimmedName, prompt: trimmedPrompt, schedule: schedule, timezone: zone, enabled: enabled,
                               steps: steps.isEmpty ? nil : steps, settings: settings.tidied == RoutineSettings() ? nil : settings.tidied)
                )
            }
            dismiss()
        }
    }

    func delete(_ routine: Routine) {
        act {
            try await api.deleteRoutine(routine.id)
            dismiss()
        }
    }

    /// Makes a copy, off, and opens it in place of this page.
    func copy(_ routine: Routine) {
        act {
            let copy = try await api.copyRoutine(routine.id)
            store.putRoutine(copy)
            openRoutine(copy.id)
        }
    }
}
