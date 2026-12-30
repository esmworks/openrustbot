import OrbKit
import SwiftUI
import UIKit

/// Every routine of the person's bots, each opening its own page.
struct RoutineListSettings: View {
    let store: ChatStore
    let open: (MainView.Route) -> Void

    var body: some View {
        let routines = store.routines.filter { !$0.isWork }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        PageSection(footer: String(localized: "A routine is made on its bot's page.")) {
            if routines.isEmpty {
                PageRow(label: String(localized: "No routines yet."))
            }
            ForEach(Array(routines.enumerated()), id: \.element.id) { i, r in
                if i > 0 { RowDivider() }
                PageRow(label: r.name, value: r.enabled ? String(localized: "On") : String(localized: "Off"),
                        detail: store.bots.first { $0.id == r.bot }?.name) {
                    open(.routine(bot: r.bot, id: r.id))
                }
            }
        }
    }
}

/// What reaches this phone and the person's other phones: whether the system lets notifications through, each phone
/// that gets them, and the bots muted for now.
struct NoticeSettings: View {
    let store: ChatStore
    let api: Api
    @State private var push: PushDevices?
    @State private var problem: String?
    /// What came of a test notification.
    @State private var tested: String?

    var body: some View {
        if Notices.shared.refused {
            PageSection(footer: String(localized: "Notifications are not allowed. Allow them to hear when bots answer or are waiting for you.")) {
                PageRow(label: String(localized: "Open the phone's settings"), symbol: .externalLink) {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
            }
        }
        PageSection(
            title: String(localized: "Phones"),
            footer: push?.available == false ? push?.reason : String(localized: "A phone removed here gets no more notifications until the app is opened on it again.")
        ) {
            if let push, !push.devices.isEmpty {
                ForEach(Array(push.devices.enumerated()), id: \.element.id) { i, d in
                    if i > 0 { RowDivider() }
                    MenuRow(label: d.name ?? String(localized: "Phone"), value: levelWords(d.level)) {
                        ForEach(Array([PushLevel.all, .needsYou, .off].enumerated()), id: \.offset) { _, level in
                            MenuChoice(title: levelWords(level), picked: level == d.level) { set(d, level) }
                        }
                    }
                        .swipeToDelete(String(localized: "Remove")) { forget(d) }
                }
                RowDivider()
                PageRow(label: String(localized: "Send a test notification"), detail: tested, symbol: .bell) { test() }
            } else {
                PageRow(label: problem ?? (push == nil ? String(localized: "Loading…") : String(localized: "No phone gets notifications.")))
            }
        }
        .task { await load() }
        .onChange(of: store.noticeChoicesChanges) { Task { await load() } }
        if let away = push?.away {
            PageSection(title: String(localized: "When you are at a computer"), footer: String(localized: "News shows on the computer first; the phones hear of it once you have not touched the computer for this long. A question still waiting then is sent too.")) {
                MenuRow(label: String(localized: "Tell the phones"), value: awayWords(away.afterSeconds)) {
                    ForEach(Self.waits, id: \.self) { wait in
                        Button(awayWords(wait)) { tell(after: wait) }
                    }
                }
            }
        }
        if let choices = push?.choices {
            NoticeKinds(bots: store.bots, api: api, choices: choices) { push?.choices = $0 }
        }
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        let mutes = (push?.mutes ?? []).filter { ($0.until ?? .max) > now }
        if !mutes.isEmpty {
            PageSection(title: String(localized: "Muted bots")) {
                ForEach(Array(mutes.enumerated()), id: \.element.bot) { i, m in
                    if i > 0 { RowDivider() }
                    PageRow(label: store.bots.first { $0.id == m.bot }?.name ?? String(localized: "Deleted bot"),
                            detail: m.until.map { String(localized: "Until \(Date(timeIntervalSince1970: TimeInterval($0) / 1000).formatted(date: .abbreviated, time: .shortened))") },
                            symbol: .bellOff)
                        .swipeToDelete(String(localized: "Unmute")) { unmute(m.bot) }
                }
            }
        }
    }

    /// The waits offered, in seconds; none tells the phones at once.
    static let waits: [UInt32?] = [30, 60, 120, 300, 600, nil]

    func awayWords(_ after: UInt32?) -> String {
        guard let after else { return String(localized: "At once") }
        let wait = Duration.seconds(Int64(after)).formatted(.units(allowed: [.minutes, .seconds], width: .abbreviated))
        return String(localized: "After \(wait)")
    }

    func tell(after: UInt32?) {
        Task {
            do {
                push?.away = try await api.setPushAway(afterSeconds: after)
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func levelWords(_ level: PushLevel) -> String {
        switch level {
        case .all: String(localized: "All")
        case .needsYou: String(localized: "Needs you")
        case .off: String(localized: "Off")
        case .unknown(let other): other
        }
    }

    func load() async {
        do {
            push = try await api.pushDevices()
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }

    func set(_ device: PushDevice, _ level: PushLevel) {
        attempt { problem = $0 } _: {
            try await api.setPushLevel(device.id, level)
            await load()
        }
    }

    func test() {
        attempt { tested = $0 ?? tested } _: {
            let sent = try await api.testPush()
            tested = switch sent {
            case 0: String(localized: "The test notification went to no phone.")
            case 1: String(localized: "The test notification was sent.")
            default: String(localized: "The test notification was sent to \(sent) phones.")
            }
        }
    }

    func forget(_ device: PushDevice) {
        Task {
            do {
                try await api.forgetPushDevice(device.id)
                await load()
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func unmute(_ bot: String) {
        Task {
            do {
                try await api.unmute(bot: bot)
                await load()
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
