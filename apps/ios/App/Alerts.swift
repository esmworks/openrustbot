import OrbKit
import SwiftUI

/// Open alerts under one title, the soonest due first: those of the person's routines, or what the assistant found while
/// following their work. The person closes one as seen to or as a kind they want none of, or puts it
/// off to the next morning.
struct AlertsSection: View {
    let title: String
    let alerts: [RoutineAlert]
    let store: ChatStore
    let api: Api
    let openChat: (String) -> Void
    let openRoutine: (String) -> Void
    /// Reads the day again; whether it could be.
    let readAgain: () async -> Bool
    /// Alerts closed or put off here, hidden before the day is read again, and until when: one put off comes back.
    @State private var hidden: [[String]: Date] = [:]
    /// Every one shows, not only the first few: the assistant keeps up to twenty.
    @State private var all = false
    private let first = 6

    var body: some View {
        let open = alerts.filter { (hidden[$0.matter] ?? .distantPast) <= Date() }
        if !open.isEmpty {
            PageSection(title: title) {
                ForEach(Array(open.prefix(all ? open.count : first).enumerated()), id: \.element.matter) { i, alert in
                    if i > 0 { RowDivider() }
                    row(alert)
                }
                if !all, open.count > first {
                    RowDivider()
                    Button { all = true } label: {
                        Text("Show all (\(open.count))").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    func row(_ alert: RoutineAlert) -> some View {
        // The chat its last run wrote in, which only the server knows; one too old to say leaves the bot's latest chat.
        let routine = store.routines.first { $0.id == alert.routine }
        return VStack(alignment: .leading, spacing: 2) {
            Button { if let routine { openChat(alert.chat ?? listedChats(store, bot: routine.bot).first?.id ?? routine.chat) } } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(alert.title).font(.system(size: 17)).foregroundStyle(late(alert) ? Palette.destructive : Palette.foreground)
                    Text(from(alert)).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                    if let detail = alert.detail {
                        Text(detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(6)
                    }
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(routine == nil)
            .accessibilityHint(Text("Open in chat"))
            HStack(spacing: 8) {
                closer(String(localized: "Done"), Palette.foreground) { close(alert, unwanted: false) }
                closer(String(localized: "Later"), Palette.mutedText) { putOff(alert) }
                closer(String(localized: "None like this"), Palette.mutedText) { close(alert, unwanted: true) }
            }
            .padding(.leading, -8)
        }
        .padding(.horizontal, 16)
        .padding(.top, 16)
        .padding(.bottom, 4)
        .contextMenu {
            if let routine, !routine.isWork { Button("Open routine") { openRoutine(routine.id) } }
        }
    }

    /// A button as tall as a finger needs, its word in line with the text above it.
    func closer(_ word: String, _ color: Color, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Text(word).font(.system(size: 15, weight: .medium)).foregroundStyle(color)
                .padding(.horizontal, 8)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// Where it comes from says more than which routine found it.
    func from(_ alert: RoutineAlert) -> String {
        let source = alert.source ?? alert.routineName
        guard let due = alert.due else { return source }
        let when = Date(timeIntervalSince1970: TimeInterval(due) / 1000).formatted(date: .abbreviated, time: .shortened)
        return String(localized: "\(source) · due \(when)")
    }

    func late(_ alert: RoutineAlert) -> Bool {
        guard let due = alert.due else { return false }
        return Date(timeIntervalSince1970: TimeInterval(due) / 1000) < Date()
    }

    func close(_ alert: RoutineAlert, unwanted: Bool) {
        away(alert, until: .distantFuture) { try await api.closeAlert(routine: alert.routine, CloseAlert(key: alert.key, unwanted: unwanted)) }
    }

    func putOff(_ alert: RoutineAlert) {
        away(alert, until: nextDay()) { try await api.putOffAlert(routine: alert.routine, PutOffAlert(key: alert.key)) }
    }

    /// Hides an alert while `act` tells the server, and shows it again when that fails.
    func away(_ alert: RoutineAlert, until: Date, _ act: @escaping () async throws -> Void) {
        let id = alert.matter
        hidden[id] = until
        Task {
            do {
                try await act()
                // The server knows the person's morning, so once the day is read again it says what shows and when.
                if await readAgain() { hidden[id] = nil }
            } catch {
                hidden[id] = nil
            }
        }
    }
}

/// When the person's next day begins: what they put off is back that morning.
func nextDay() -> Date {
    let today = Calendar.current.startOfDay(for: Date())
    return Calendar.current.date(byAdding: .day, value: 1, to: today) ?? Date(timeInterval: 86_400, since: today)
}

extension RoutineAlert {
    /// A key is its routine's own, so two routines may hold the same one.
    var matter: [String] { [routine, key] }
}
