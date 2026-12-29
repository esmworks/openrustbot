import OrbKit
import SwiftUI

/// What the person's bots start by themselves: how much, and within which limits. The server holds them to it.
struct ProactivitySection: View {
    let api: Api
    @State private var loaded: MemorySettings?
    @State private var problem: String?
    @State private var busy = false

    var body: some View {
        // A stack rather than a group, so the load has a view to start from before anything is shown.
        VStack(alignment: .leading, spacing: 20) {
            if let loaded {
                if let level = loaded.proactivity {
                    levels(loaded, level)
                    if level != .off { ReminderSettings(loaded: loaded, save: save) }
                } else {
                    // A server from before the levels has only the assistant's switch.
                    WorkFinderSection(api: api)
                }
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .disabled(busy)
        .task {
            do { loaded = try await api.memorySettings() } catch { problem = error.localizedDescription }
        }
    }

    func levels(_ loaded: MemorySettings, _ level: Proactivity) -> some View {
        PageSection(title: String(localized: "What bots start by themselves"), footer: Self.hint(level)) {
            SettingsChoiceRow(
                label: String(localized: "Without being asked, they"),
                choices: [("off", String(localized: "Do nothing")), ("remind", String(localized: "Remind me")), ("assist", String(localized: "Follow my work too"))],
                value: Binding(
                    get: { switch level { case .off: "off"; case .remind, .unknown: "remind"; case .assist: "assist" } },
                    set: { chosen in
                        let to: Proactivity = chosen == "off" ? .off : chosen == "assist" ? .assist : .remind
                        guard to != level else { return }
                        Task { await save(EditMemorySettings(timezone: TimeZone.current.identifier, proactivity: to)) }
                    }
                )
            )
            if level != .off {
                RowDivider()
                turns(Int(loaded.proactiveTurns ?? 20))
                RowDivider()
                cost(loaded.proactiveUsd ?? 0)
            }
        }
    }

    static func hint(_ level: Proactivity) -> String {
        switch level {
        case .off: String(localized: "No bot starts anything by itself and quiet chats are not looked over. Your messages, your routines and the reminders you ask for still come.")
        case .remind, .unknown: String(localized: "They remind you of deadlines and promises they noticed, come back to what they said they would check, and go on once with work whose goal is not met. Your messages, your routines and the reminders you ask for are not limited by this.")
        case .assist: String(localized: "Besides reminding you, your assistant goes over what you said to your bots and the apps you connected (mail, calendar, WhatsApp and others) on weekdays, in the morning, after noon and at 17:50. It prepares what it can and puts what is open on Today. It only reads: it sends and changes nothing until you say so. It uses your AI allowance.")
        }
    }

    /// The server takes only these numbers; one it was given otherwise is shown among them.
    func turns(_ now: Int) -> some View {
        let all = Set([3, 5, 10, 20, 50, now]).sorted()
        return SettingsChoiceRow(
            label: String(localized: "Turns a day at most"),
            hint: String(localized: "What does not fit waits for the next morning; a reminder that could not come for a week is dropped."),
            choices: all.map { (value: String($0), title: String($0)) },
            value: Binding(
                get: { String(now) },
                set: { chosen in
                    if let n = UInt32(chosen), Int(n) != now { Task { await save(EditMemorySettings(proactiveTurns: n)) } }
                }
            )
        )
    }

    func cost(_ now: Double) -> some View {
        let all = Set([0, 0.5, 1, 2, 5, 10, now]).sorted()
        return SettingsChoiceRow(
            label: String(localized: "Cost a day at most"),
            hint: String(localized: "For what they start by themselves only, besides your spending limits. On a subscription this is what the turns would have cost."),
            choices: all.map { (value: String($0), title: $0 == 0 ? String(localized: "No limit of its own") : dollars($0)) },
            value: Binding(
                get: { String(now) },
                set: { chosen in
                    if let usd = Double(chosen), usd != now { Task { await save(EditMemorySettings(proactiveUsd: usd)) } }
                }
            )
        )
    }

    /// Shows what the server kept, or its reason when it kept nothing.
    func save(_ change: EditMemorySettings) async {
        busy = true
        problem = nil
        defer { busy = false }
        do { loaded = try await api.editMemorySettings(change) } catch { problem = error.localizedDescription }
    }
}

/// Whether quiet chats are looked over for what the person has to see to, and the hours they are reminded in.
struct ReminderSettings: View {
    let loaded: MemorySettings
    let save: (EditMemorySettings) async -> Void

    var body: some View {
        PageSection(
            title: String(localized: "To follow up"),
            footer: String(localized: "A minute after a chat goes quiet, a small model reads its latest messages and puts deadlines, replies you owe, next steps and ideas on Today. A deadline is brought up in that chat before it is due. At most 12 looks a day at your chats, the rest the next day; what looks like a key or token is masked.")
        ) {
            ToggleRow(
                label: String(localized: "Notice what to follow up"),
                isOn: Binding(
                    get: { loaded.looseEnds ?? true },
                    set: { on in Task { await save(EditMemorySettings(looseEnds: on)) } }
                )
            )
        }
        if let from = loaded.remindFrom, let until = loaded.remindUntil, 0 <= from, from < until, until < 24 {
            PageSection(
                title: String(localized: "Reminder hours"),
                footer: String(localized: "The hours of your day in which a deadline or a promise is brought up, in the time zone of the app you used last.")
            ) {
                hourRow(String(localized: "Remind me from"), 0..<until, from) { EditMemorySettings(remindFrom: $0, timezone: TimeZone.current.identifier) }
                RowDivider()
                hourRow(String(localized: "Remind me until"), (from + 1)..<24, until) { EditMemorySettings(remindUntil: $0, timezone: TimeZone.current.identifier) }
            }
        }
    }

    /// One end of the hours the person is reminded in, offered only on its side of the other.
    func hourRow(_ label: String, _ hours: Range<Int64>, _ now: Int64, _ change: @escaping (Int64) -> EditMemorySettings) -> some View {
        SettingsChoiceRow(
            label: label,
            choices: hours.map { (value: String($0), title: String(format: "%02d:00", Int($0))) },
            value: Binding(
                get: { String(now) },
                set: { chosen in
                    if let hour = Int64(chosen), hour != now { Task { await save(change(hour)) } }
                }
            )
        )
    }
}

/// On Today: what bots started by themselves, and the button that pauses it till the next morning.
struct ProactiveDaySection: View {
    let day: ProactiveDay
    let api: Api
    let botName: (String) -> String
    let openChat: (String) -> Void
    let readAgain: () async -> Bool
    @State private var busy = false
    @State private var problem: String?

    /// The chats hold the rest.
    static let shown = 5

    var body: some View {
        if !day.did.isEmpty || day.looks > 0 || day.held > 0 || day.pausedUntil != nil {
            PageSection(title: String(localized: "What bots started by themselves"), footer: problem) {
                PageRow(label: stands)
                // Switched off, only what was done before is left to show.
                if day.level != .off {
                    RowDivider()
                    PageRow(label: day.pausedUntil == nil ? String(localized: "Pause until tomorrow") : String(localized: "Go on")) { Task { await pause(day.pausedUntil == nil) } }
                        .disabled(busy)
                }
                ForEach(Array(day.did.prefix(Self.shown).enumerated()), id: \.offset) { _, turn in
                    RowDivider()
                    PageRow(label: turn.what.isEmpty ? Self.word(turn.kind) : turn.what, detail: detail(turn), action: turn.chat.map { chat in { openChat(chat) } })
                }
                if day.did.count > Self.shown {
                    RowDivider()
                    PageRow(label: String(localized: "\(day.did.count - Self.shown) more in the chats"))
                }
            }
        }
    }

    var stands: String {
        if let until = day.pausedUntil {
            let when = Date(timeIntervalSince1970: TimeInterval(until) / 1000).formatted(date: .abbreviated, time: .shortened)
            return String(localized: "Paused until \(when)")
        }
        var out = [String(localized: "\(Int(day.turns)) of \(Int(day.turnsMax)) turns")]
        if let max = day.costMaxUsd {
            out.append(String(localized: "\(dollars(day.costUsd)) of \(dollars(max)) spent"))
        } else if day.costUsd > 0 {
            out.append(dollars(day.costUsd))
        }
        if day.looks > 0 { out.append(String(localized: "Quiet chats looked over: \(Int(day.looks))")) }
        if day.held > 0 { out.append(String(localized: "Reminders waiting: \(Int(day.held))")) }
        return out.joined(separator: " · ")
    }

    func detail(_ turn: ProactiveTurn) -> String {
        let at = Date(timeIntervalSince1970: TimeInterval(turn.at) / 1000).formatted(date: .omitted, time: .shortened)
        return ((turn.what.isEmpty ? [] : [Self.word(turn.kind)]) + [botName(turn.bot), at]).joined(separator: " · ")
    }

    static func word(_ kind: ProactiveKind) -> String {
        switch kind {
        case .reminder: String(localized: "Reminder")
        case .followUp, .unknown: String(localized: "Came back to it")
        case .goal: String(localized: "Went on to reach the goal")
        case .look: String(localized: "Looked over your work")
        }
    }

    func pause(_ paused: Bool) async {
        busy = true
        problem = nil
        defer { busy = false }
        do {
            _ = try await api.editMemorySettings(EditMemorySettings(timezone: TimeZone.current.identifier, proactivePaused: paused))
            _ = await readAgain()
        } catch {
            problem = error.localizedDescription
        }
    }
}
