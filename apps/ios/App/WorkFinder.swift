import OrbKit
import SwiftUI

/// Whether the person's assistant follows their work, from what they say in chats and what comes in the apps they
/// connected. One switch; the server makes the routine behind it and keeps its times.
struct WorkFinderSection: View {
    let api: Api
    @State private var on: Bool?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        // A stack rather than a group, so the load has a view to start from before anything is shown.
        VStack(alignment: .leading, spacing: 8) {
            if let on {
                PageSection(
                    title: String(localized: "Assistant"),
                    footer: String(localized: "On weekdays, in the morning, after noon and at 17:50, it goes over what you said to your bots and the apps you connected (mail, calendar, WhatsApp and others). It finds what is yours to do, prepares what it can, such as an answer or a search, and puts what is open on Today. It sends and changes nothing until you say so. It uses your AI allowance.")
                ) {
                    ToggleRow(
                        label: String(localized: "Have my assistant follow my work"),
                        isOn: Binding(get: { on }, set: { wanted in Task { await save(wanted) } })
                    )
                    .disabled(busy)
                }
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .task {
            // A server that does not know the switch yet leaves it out of its answer, and the card with it.
            do { on = try await api.memorySettings().workFinder } catch { problem = error.localizedDescription }
        }
    }

    /// Its times are read on this phone's clock. The switch goes back when the server refuses, with its reason.
    func save(_ wanted: Bool) async {
        let before = on
        on = wanted
        busy = true
        problem = nil
        defer { busy = false }
        do {
            on = try await api.editMemorySettings(EditMemorySettings(workFinder: wanted, timezone: TimeZone.current.identifier)).workFinder
        } catch {
            on = before
            problem = error.localizedDescription
        }
    }
}
