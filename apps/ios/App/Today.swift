import OrbKit
import SwiftUI

/// The day on one page: what waits for the person, what their bots did, how their routines ran, and the week.
struct TodayView: View {
    let store: ChatStore
    let api: Api
    let openChat: (String) -> Void
    let openRoutine: (String) -> Void
    /// Opens a part of the settings.
    let openSettings: (SettingsSection) -> Void
    /// Opens a new routine's page filled from what the person keeps asking by hand.
    let makeRoutine: (RoutineIdea) -> Void
    @State private var today: Today?
    /// The person's routines whose runs show something to mend, the most pressing first.
    @State private var attention: [RoutineAttention] = []
    @State private var problem: String?
    @State private var loadedOnce = false
    /// Loose ends closed or put off here, hidden before the day is read again, and until when: one put off comes back.
    @State private var hidden: [String: Date] = [:]

    var body: some View {
        Page(title: String(localized: "Today")) {
            if let today {
                summary(today)
                SecondYesSection(waiting: today.second ?? [], api: api, readAgain: load)
                waitingSection(today)
                PromisesSection(promises: today.promises ?? [], api: api, openChat: openChat, readAgain: load)
                looseEndsSection(today)
                let alerts = today.alerts ?? []
                AlertsSection(title: String(localized: "What your assistant is following"), alerts: alerts.filter { isWork($0.routine) },
                              store: store, api: api, openChat: openChat, openRoutine: openRoutine, readAgain: load)
                AlertsSection(title: String(localized: "Routine alerts"), alerts: alerts.filter { !isWork($0.routine) },
                              store: store, api: api, openChat: openChat, openRoutine: openRoutine, readAgain: load)
                if let did = today.proactive {
                    ProactiveDaySection(day: did, api: api, botName: botName, openChat: openChat, readAgain: load)
                }
                if let flags = today.openFlags, flags > 0 {
                    PageSection { PageRow(label: String(localized: "Your bots found \(Int(flags)) things they don't know"), symbol: .circleQuestionMark) { openSettings(.memory) } }
                }
                RoutineIdeasSection(ideas: today.routineIdeas ?? [], api: api, botName: botName, openChat: openChat, make: makeRoutine)
                arrivalsSection(today)
                attentionSection
                botsSection(today)
                runsSection(today)
                weekSection(today)
            } else if let problem {
                Text(problem).font(.system(size: 15)).foregroundStyle(Palette.destructive)
            } else {
                Text("Loading…").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
        }
        .refreshable { _ = await load() }
        // Each move of the feed's revision reads the day again, a moment later so a burst of events costs one read.
        .task(id: store.lastRev) {
            if loadedOnce {
                try? await Task.sleep(for: .seconds(1))
                if Task.isCancelled { return }
            }
            await load()
            loadedOnce = true
        }
    }

    /// Reads the day; whether it could be.
    @discardableResult
    func load() async -> Bool {
        // The day starts at the phone's own midnight, whatever clock the server keeps.
        let since = Int64(Calendar.current.startOfDay(for: Date()).timeIntervalSince1970 * 1000)
        do {
            today = try await api.today(since: since)
            problem = nil
            // A server that cannot say which routines need a look still shows the day.
            attention = (try? await api.routinesHealth()) ?? attention
            return true
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
            return false
        }
    }

    // MARK: Routines that need a look

    @ViewBuilder
    var attentionSection: some View {
        let rows = attention.compactMap { a in store.routines.first { $0.id == a.routine && !$0.isWork }.map { (routine: $0, findings: a.findings) } }
        if !rows.isEmpty {
            PageSection(title: String(localized: "Routines that need a look")) {
                ForEach(Array(rows.enumerated()), id: \.element.routine.id) { i, row in
                    if i > 0 { RowDivider() }
                    PageRow(label: row.routine.name,
                            detail: row.findings.map { RoutineHealthPage.words($0, step: RoutineHealthPage.stepName($0.step, in: row.routine.steps ?? [])) }.joined(separator: "\n"),
                            symbol: .circleAlert) { openRoutine(row.routine.id) }
                }
            }
        }
    }

    /// Whether an alert or a run is of the person's work being followed rather than of a routine they made.
    func isWork(_ routine: String) -> Bool { store.routines.contains { $0.id == routine && $0.isWork } }

    // MARK: Summary

    func summary(_ d: Today) -> some View {
        let turns = (d.bots ?? []).reduce(0) { $0 + Int($1.turns) }
        let runs = (d.runs ?? []).filter { !isWork($0.routine) }.count
        let cost = dollars(d.costUsd ?? 0)
        return Text("So far today: \(turns) turns, \(runs) routine runs, \(cost) spent.")
            .font(.system(size: 16))
            .foregroundStyle(Palette.mutedText)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 4)
    }

    // MARK: Waiting

    /// The cards still waiting; the store's copy wins, since an answer given here or elsewhere closes it before the
    /// day is read again.
    func waitingCards(_ d: Today) -> [Card] {
        (d.waiting ?? []).map { store.cards[$0.id] ?? $0 }.filter { $0.state == .pending }
    }

    func waitingSection(_ d: Today) -> some View {
        let cards = waitingCards(d)
        let failing = (d.failing ?? []).compactMap { id in store.routines.first { $0.id == id } }
        return PageSection(title: String(localized: "Waiting for you")) {
            if cards.isEmpty && failing.isEmpty {
                PageRow(label: String(localized: "Nothing is waiting for you."))
            }
            ForEach(Array(cards.enumerated()), id: \.element.id) { i, card in
                if i > 0 { RowDivider() }
                VStack(alignment: .leading, spacing: 10) {
                    Button { openChat(card.chat) } label: {
                        HStack(spacing: 12) {
                            face(card.bot, size: 28)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(botName(card.bot)) is asking").font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground)
                                if let asked = asks(card.spec) {
                                    Text(asked).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(2)
                                }
                            }
                            Spacer(minLength: 8)
                            Glyph.chevronRight.image(18).foregroundStyle(Palette.mutedText)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint(Text("Open in chat"))
                    CardView(card: card, api: api, store: store)
                }
                .padding(16)
            }
            ForEach(Array(failing.enumerated()), id: \.element.id) { i, routine in
                if i > 0 || !cards.isEmpty { RowDivider() }
                PageRow(label: routine.isWork ? String(localized: "Its last look over your work did not finish") : String(localized: "\(routine.name) failed on its last run"), detail: botName(routine.bot), symbol: .triangleAlert, destructive: true) {
                    openRoutine(routine.id)
                }
            }
        }
    }

    // MARK: To follow up

    /// What the person still has to see to, noticed in their chats: each opens the chat it was noticed in and closes
    /// once seen to.
    @ViewBuilder
    func looseEndsSection(_ d: Today) -> some View {
        let ends = (d.looseEnds ?? []).filter { (hidden[$0.id] ?? .distantPast) <= Date() }
        if !ends.isEmpty {
            PageSection(title: String(localized: "To follow up")) {
                ForEach(Array(ends.enumerated()), id: \.element.id) { i, end in
                    if i > 0 { RowDivider() }
                    HStack(spacing: 0) {
                        PageRow(label: end.title, detail: looseEndDetail(end), destructive: looseEndLate(end), action: end.chat.map { chat in { openChat(chat) } })
                        Button(String(localized: "Later")) { away(end.id, until: nextDay()) { try await api.putOffLooseEnd(end.id) } }
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(Palette.mutedText)
                            .padding(.trailing, 16)
                        Button(String(localized: "Close")) { away(end.id, until: .distantFuture) { try await api.looseEndDone(end.id) } }
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(Palette.mutedText)
                            .padding(.trailing, 16)
                    }
                }
            }
        }
    }

    func looseEndDetail(_ end: LooseEnd) -> String {
        let kind = switch end.kind {
        case .deadline: String(localized: "Deadline")
        case .reply: String(localized: "Reply you owe")
        case .idea: String(localized: "Idea")
        case .next, .unknown: String(localized: "Next step")
        }
        guard let due = end.due else { return kind }
        let date = Date(timeIntervalSince1970: TimeInterval(due) / 1000)
        let when = end.allDay == true ? date.formatted(date: .abbreviated, time: .omitted) : date.formatted(date: .abbreviated, time: .shortened)
        return "\(kind) · \(when)"
    }

    /// Past its time; a day alone only once that day is over.
    func looseEndLate(_ end: LooseEnd) -> Bool {
        guard let due = end.due else { return false }
        let date = Date(timeIntervalSince1970: TimeInterval(due) / 1000)
        return end.allDay == true ? date < Calendar.current.startOfDay(for: Date()) : date < Date()
    }

    /// Hides a loose end while `act` tells the server, and shows it again when that fails.
    func away(_ id: String, until: Date, _ act: @escaping () async throws -> Void) {
        hidden[id] = until
        Task {
            do {
                try await act()
                // The server knows the person's morning, so once the day is read again it says what shows and when.
                if await load() { hidden[id] = nil }
            } catch {
                hidden[id] = nil
            }
        }
    }

    /// What a card asks, in one line; nil for a card that asks nothing.
    func asks(_ spec: CardSpec) -> String? {
        switch spec {
        case .question(let q): q.questions.first?.question
        case .form(let f): f.title
        default: nil
        }
    }

    // MARK: Bots

    func botsSection(_ d: Today) -> some View {
        let days = d.bots ?? []
        return PageSection(title: String(localized: "What your bots did")) {
            if days.isEmpty {
                PageRow(label: String(localized: "No bot has run today yet."))
            }
            ForEach(Array(days.enumerated()), id: \.element.bot) { i, day in
                if i > 0 { RowDivider() }
                botRow(day)
            }
        }
    }

    @ViewBuilder
    func botRow(_ day: BotDay) -> some View {
        let chat = store.chats(of: day.bot).first?.id
        let count = Int(day.turns)
        let failed = Int(day.failed)
        let jobs = String(localized: "\(count) turns")
        let row = HStack(spacing: 12) {
            face(day.bot, size: 28)
            VStack(alignment: .leading, spacing: 2) {
                Text(botName(day.bot)).font(.system(size: 16, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                if failed > 0 {
                    Text("\(failed) failed").font(.system(size: 13)).foregroundStyle(Palette.destructive)
                }
            }
            Spacer(minLength: 8)
            Text(jobs).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(1)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
        .contentShape(Rectangle())
        if let chat {
            Button { openChat(chat) } label: { row }
                .buttonStyle(Pressed(shape: Rectangle()))
                .accessibilityHint(Text("Open the bot's chat"))
        } else {
            row
        }
    }

    // MARK: Routines

    func runsSection(_ d: Today) -> some View {
        let runs = (d.runs ?? []).compactMap { run in store.routines.first { $0.id == run.routine && !$0.isWork }.map { (run, $0) } }
        return PageSection(title: String(localized: "Routines")) {
            if runs.isEmpty {
                PageRow(label: String(localized: "No routine has run today."))
            }
            ForEach(Array(runs.enumerated()), id: \.element.0.id) { i, pair in
                if i > 0 { RowDivider() }
                let (run, routine) = pair
                let detail = "\(shortTime(run.startedAt)) · \(botName(routine.bot)) · \(statusWords(run.status))"
                PageRow(label: routine.name, detail: detail, symbol: run.status == .failed ? .triangleAlert : nil, destructive: run.status == .failed) {
                    // The run's own chat when it has one, else the chat the routine writes to.
                    openChat(run.chat ?? routine.chat)
                }
                .contextMenu {
                    Button("Open routine") { openRoutine(routine.id) }
                    Button("Open in chat") { openChat(run.chat ?? routine.chat) }
                }
            }
        }
    }

    func statusWords(_ status: RunStatus) -> String {
        switch status {
        case .running: String(localized: "running")
        case .waiting: String(localized: "waiting")
        case .done: String(localized: "done")
        case .failed: String(localized: "failed")
        case .stopped: String(localized: "stopped")
        case .skipped: String(localized: "skipped")
        case .unknown: String(localized: "unknown")
        }
    }

    // MARK: New on the server

    @ViewBuilder
    func arrivalsSection(_ d: Today) -> some View {
        let arrivals = d.arrivals ?? []
        if !arrivals.isEmpty {
            PageSection(title: String(localized: "New on the server")) {
                ForEach(Array(arrivals.enumerated()), id: \.element.id) { i, person in
                    if i > 0 { RowDivider() }
                    let day = Date(timeIntervalSince1970: TimeInterval(person.at) / 1000).formatted(date: .abbreviated, time: .omitted)
                    PageRow(label: person.name, detail: String(localized: "Joined \(day)"), symbol: .userRound) { openSettings(.people) }
                }
            }
        }
    }

    // MARK: Week

    /// The last seven days, only what was not none; no section at all when everything was.
    @ViewBuilder
    func weekSection(_ d: Today) -> some View {
        let lines = weekLines(d)
        if !lines.isEmpty {
            PageSection(title: String(localized: "Last 7 days")) {
                ForEach(Array(lines.enumerated()), id: \.offset) { i, line in
                    if i > 0 { RowDivider() }
                    PageRow(label: line.words, action: line.opens.map { part in { openSettings(part) } })
                }
            }
        }
    }

    /// Each line, with the part of the settings that tells more of it.
    func weekLines(_ d: Today) -> [(words: String, opens: SettingsSection?)] {
        guard let w = d.week else { return [] }
        let turns = Int(w.turns), done = Int(w.runsDone), failed = Int(w.runsFailed)
        let answered = Int(w.cardsAnswered ?? 0), minutes = Int(w.minutes ?? 0), mails = Int(w.mailsReceived ?? 0)
        var lines: [(words: String, opens: SettingsSection?)] = []
        if turns > 0 { lines.append((String(localized: "Your bots ran \(turns) times"), nil)) }
        if done > 0 { lines.append((String(localized: "\(done) routine runs completed"), .routines)) }
        if failed > 0 { lines.append((String(localized: "\(failed) routine runs failed"), .routines)) }
        if answered > 0 { lines.append((String(localized: "\(answered) questions answered"), nil)) }
        if minutes > 0 { lines.append((String(localized: "\(minutes) meetings' minutes written"), nil)) }
        if mails > 0 { lines.append((String(localized: "\(mails) mails to your bots"), nil)) }
        if w.costUsd > 0 { lines.append((String(localized: "\(dollars(w.costUsd)) spent"), .usage)) }
        return lines
    }

    // MARK: Helpers

    func botName(_ id: String) -> String {
        store.bots.first { $0.id == id }?.name ?? String(localized: "Deleted bot")
    }

    @ViewBuilder
    func face(_ id: String, size: CGFloat) -> some View {
        if let bot = store.bots.first(where: { $0.id == id }) {
            BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: size)
        }
    }
}
