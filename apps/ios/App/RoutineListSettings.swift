import OrbKit
import SwiftUI
import UIKit

/// Every routine of the person's bots, the soonest first: each opens its own page and is turned on or off here. All
/// of them can be paused at once, before a trip or while a service is down, and put back. Under them are the days
/// ahead and the address a calendar app shows them from.
struct RoutineListSettings: View {
    let store: ChatStore
    let api: Api
    let open: (MainView.Route) -> Void

    /// How many routines the list shows before the rest are asked for.
    static let first = 8

    @State private var paused: [String] = []
    @State private var attention: [RoutineAttention] = []
    @State private var onlyTroubled = false
    @State private var whole = false
    @State private var busy = false
    @State private var note: String?
    @State private var problem: String?

    /// An archived bot's routines do not run and come back with it.
    var routines: [Routine] {
        let archived = Set(store.bots.filter { $0.archived == true }.map(\.id))
        return store.routines.filter { !$0.isWork && !archived.contains($0.bot) }
            .sorted { ($0.enabled ? 0 : 1, $0.nextRunAt ?? .max, $0.name) < ($1.enabled ? 0 : 1, $1.nextRunAt ?? .max, $1.name) }
    }

    func findings(_ r: Routine) -> [HealthFinding] { attention.first { $0.routine == r.id }?.findings ?? [] }

    var body: some View {
        let all = routines
        let troubled = all.filter { !findings($0).isEmpty }
        let list = onlyTroubled && !troubled.isEmpty ? troubled : all
        let held = all.filter { !$0.enabled && paused.contains($0.id) }
        VStack(alignment: .leading, spacing: 24) {
            if !troubled.isEmpty {
                PageSection {
                    MenuRow(label: String(localized: "Show"), value: onlyTroubled ? String(localized: "Those that need a look") : String(localized: "All")) {
                        MenuChoice(title: String(localized: "All"), picked: !onlyTroubled) { onlyTroubled = false }
                        MenuChoice(title: String(localized: "\(troubled.count) need a look"), picked: onlyTroubled) { onlyTroubled = true }
                    }
                }
            }
            PageSection(footer: String(localized: "A routine is made on its bot's page.")) {
                if all.isEmpty { PageRow(label: String(localized: "No routines yet.")) }
                ForEach(Array((whole ? list[...] : list.prefix(Self.first)).enumerated()), id: \.element.id) { i, r in
                    if i > 0 { RowDivider() }
                    row(r)
                }
                if !whole, list.count > Self.first {
                    RowDivider()
                    PageRow(label: String(localized: "Show all (\(list.count))")) { whole = true }
                }
            }
            if all.contains(where: \.enabled) || !held.isEmpty {
                PageSection {
                    if all.contains(where: \.enabled) {
                        PageRow(label: String(localized: "Pause all"), symbol: .pause) { pause() }
                    } else {
                        PageRow(label: String(localized: "Resume paused"), symbol: .play) { resume() }
                    }
                }
                .disabled(busy)
            }
            if let note { SettingsNote(text: note, failed: false) }
            if let problem { ProblemLine(text: problem, comes: true) }
            if !all.isEmpty { RoutineDays(api: api, on: all.filter(\.enabled).map(\.id)) }
            RoutineFeedSection(api: api)
        }
        .task { await load() }
    }

    func row(_ r: Routine) -> some View {
        let wrong = findings(r)
        let bot = store.bots.first { $0.id == r.bot }?.name
        let about = [bot, r.enabled ? r.nextRunAt.map(RoutineRunsSection.time) : nil].compactMap { $0 }.joined(separator: " · ")
        let trouble = wrong.map { RoutineHealthPage.words($0, step: RoutineHealthPage.stepName($0.step, in: r.steps ?? [])) }
        return HStack(spacing: 0) {
            PageRow(label: r.name, detail: ([about] + trouble).joined(separator: "\n"), symbol: wrong.isEmpty ? nil : .circleAlert) {
                open(.routine(bot: r.bot, id: r.id))
            }
            Toggle(isOn: Binding { r.enabled } set: { turn(r, on: $0) }) { Text(r.name) }
                .labelsHidden().tint(Palette.brand).padding(.trailing, 16).disabled(busy)
        }
    }

    func load() async {
        paused = (try? await api.pausedRoutines()) ?? paused
        // A server that cannot say which routines need a look still lists them.
        attention = (try? await api.routinesHealth()) ?? attention
    }

    func turn(_ r: Routine, on: Bool) {
        act {
            var c = EditRoutine()
            c.enabled = on
            store.putRoutine(try await api.editRoutine(r.id, c))
        }
    }

    func pause() {
        act {
            let ids = try await api.pauseAllRoutines()
            note = ids.isEmpty ? String(localized: "No routine was on.") : String(localized: "\(ids.count) routines paused")
            await load()
        }
    }

    func resume() {
        act {
            let ids = try await api.resumeRoutines()
            note = ids.isEmpty ? String(localized: "No routine is held by Pause all.") : String(localized: "\(ids.count) routines on again")
            await load()
        }
    }

    func act(_ work: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        note = nil
        Task {
            defer { busy = false }
            do { try await work() } catch { problem = error.localizedDescription }
        }
    }
}

/// The days ahead of the person's routines: each day and the times they will run, so a week is read before it comes.
private struct RoutineDays: View {
    let api: Api
    /// The routines that are on: the days are read again when one is turned on or off.
    let on: [String]
    @State private var days = 14
    @State private var ahead: UpcomingRuns?

    /// The day opened, which names all its times.
    @State private var opened: Date?
    @State private var whole = false

    /// How many of a day's times its line names before it counts the rest, and how many days show at first.
    static let named = 2, first = 7

    private struct Read: Equatable {
        let days: Int
        let on: Set<String>
    }

    struct Day: Identifiable {
        let id: Date
        var times: [String]
    }

    var list: [Day] {
        var out: [Day] = []
        for run in ahead?.runs ?? [] {
            let at = Date(timeIntervalSince1970: Double(run.at) / 1000)
            let day = Calendar.current.startOfDay(for: at)
            let words = "\(at.formatted(date: .omitted, time: .shortened)) \(run.name)"
            if out.last?.id == day { out[out.count - 1].times.append(words) } else { out.append(Day(id: day, times: [words])) }
        }
        return out
    }

    var body: some View {
        VStack(spacing: 0) {
            if let ahead {
                PageSection(title: String(localized: "The days ahead"),
                            footer: (ahead.more ?? []).isEmpty ? nil : String(localized: "A routine that runs often shows only its first times.")) {
                    MenuRow(label: String(localized: "Days shown"), value: days == 14 ? String(localized: "2 weeks") : String(localized: "4 weeks")) {
                        MenuChoice(title: String(localized: "2 weeks"), picked: days == 14) { days = 14 }
                        MenuChoice(title: String(localized: "4 weeks"), picked: days == 28) { days = 28 }
                    }
                    if list.isEmpty {
                        RowDivider()
                        PageRow(label: String(localized: "No routine is set to run in these days."))
                    }
                    ForEach(whole ? list : Array(list.prefix(Self.first))) { day in
                        RowDivider()
                        if day.times.count <= Self.named + 1 {
                            PageRow(label: Self.name(day.id), detail: day.times.joined(separator: "\n"))
                        } else {
                            PageRow(label: Self.name(day.id), value: String(day.times.count), detail: opened == day.id ? nil : Self.words(day.times)) {
                                opened = opened == day.id ? nil : day.id
                            }
                            if opened == day.id { PageHint(day.times.joined(separator: "\n")) }
                        }
                    }
                    if !whole, list.count > Self.first {
                        RowDivider()
                        PageRow(label: String(localized: "Show all (\(list.count))")) { whole = true }
                    }
                }
            }
        }
        .task(id: Read(days: days, on: Set(on))) { ahead = (try? await api.upcomingRuns(days: days)) ?? ahead }
    }

    static func words(_ times: [String]) -> String {
        (times.prefix(named) + [String(localized: "\(times.count - named) more")]).joined(separator: "\n")
    }

    static func name(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return String(localized: "Today") }
        if Calendar.current.isDateInTomorrow(day) { return String(localized: "Tomorrow") }
        return day.formatted(.dateTime.weekday(.wide).day().month(.wide))
    }
}

/// The address a calendar app subscribes to, to show the coming runs among the person's own events.
private struct RoutineFeedSection: View {
    let api: Api
    @State private var address: String?
    @State private var known = false
    @State private var busy = false
    @State private var problem: String?
    @State private var ask: Ask?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            PageSection(title: String(localized: "Routines in your calendar"),
                        footer: String(localized: "Your calendar app (Apple, Google, Outlook) can subscribe to an address that shows the next two weeks of your switched-on routines. Anyone who has the address sees their names and times.")) {
                if let address {
                    if let here = Self.subscription(address) {
                        PageRow(label: String(localized: "Add to this phone's calendar"), symbol: .plus) { UIApplication.shared.open(here) }
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Copy the address"), symbol: .copy) { UIPasteboard.general.string = address }
                    RowDivider()
                    PageRow(label: String(localized: "New address"), symbol: .rotateCw) {
                        ask = Ask(title: String(localized: "New address"), words: String(localized: "The current address stops working, and a calendar that follows it no longer shows the runs."),
                                  yes: String(localized: "New address"), destroys: true) { set { try await api.newRoutineFeed() } }
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Take it away"), symbol: .trash, destructive: true) {
                        ask = Ask(title: String(localized: "Take it away"), words: String(localized: "The current address stops working, and a calendar that follows it no longer shows the runs."),
                                  yes: String(localized: "Take it away"), destroys: true) { set { try await api.dropRoutineFeed(); return nil } }
                    }
                } else {
                    PageRow(label: String(localized: "Make the address"), symbol: .link2) { set { try await api.newRoutineFeed() } }.disabled(!known)
                }
            }
            .disabled(busy)
            if let problem { ProblemLine(text: problem, comes: true) }
        }
        .asks($ask) { problem = $0 }
        .task { await read() }
    }

    /// The same address as the phone's calendar opens it, to ask whether to subscribe. A calendar reads only addresses
    /// on the web's own secure protocol or plain one, which `webcal` stands for.
    static func subscription(_ address: String) -> URL? {
        guard let colon = address.range(of: "://") else { return nil }
        return URL(string: "webcal" + address[colon.lowerBound...])
    }

    func read() async {
        guard let path = try? await api.routineFeed() else { known = true; return }
        address = try? await api.address(of: path)
        known = true
    }

    func set(_ work: @escaping @MainActor () async throws -> String?) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                if let path = try await work() { address = try await api.address(of: path) } else { address = nil }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
