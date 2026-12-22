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

/// The same switch on the assistant's page, with when it last looked over the person's work and looks next. The server
/// keeps a routine behind it, but the person made none, so it is not among the routines.
struct WorkFinderPanel: View {
    let routine: Routine?
    let api: Api
    let openChat: (String) -> Void
    /// What the switch was just set to, until the server's word of it comes.
    @State private var wanted: Bool?
    /// The setting itself, for a server that does not say yet which routine it is.
    @State private var setting: Bool?
    @State private var looking = false
    @State private var problem: String?

    var body: some View {
        let on = wanted ?? routine?.enabled ?? setting ?? false
        VStack(alignment: .leading, spacing: 8) {
            PageSection(
                title: String(localized: "Work follow-up"),
                footer: on ? nil : String(localized: "Switched on, it goes over your chats and the apps you connected on weekdays, in the morning, after noon and at 17:50, and finds what is yours to do.")
            ) {
                ToggleRow(label: String(localized: "Have my assistant follow my work"),
                          isOn: Binding(get: { on }, set: { to in Task { await save(to) } }))
                    .disabled(wanted != nil)
                if on, let routine {
                    if let at = routine.lookedAt {
                        RowDivider()
                        PageRow(label: String(localized: "Last look"), value: when(at))
                    }
                    if let at = routine.nextRunAt {
                        RowDivider()
                        PageRow(label: String(localized: "Next look"), value: when(at))
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Look now")) { Task { await look(routine) } }
                        .disabled(looking)
                }
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .task { if routine == nil { setting = try? await api.memorySettings().workFinder } }
    }

    func when(_ at: Int64) -> String { DayLine.format.string(from: Date(timeIntervalSince1970: Double(at) / 1000)) }

    /// Its times are read on this phone's clock. The switch goes back when the server refuses, with its reason.
    func save(_ to: Bool) async {
        wanted = to
        problem = nil
        do {
            setting = try await api.editMemorySettings(EditMemorySettings(workFinder: to, timezone: TimeZone.current.identifier)).workFinder
        } catch {
            problem = error.localizedDescription
        }
        wanted = nil
    }

    /// Has it look now, and opens the chat it writes in.
    func look(_ routine: Routine) async {
        looking = true
        problem = nil
        defer { looking = false }
        do {
            let run = try await api.startRoutine(routine.id)
            openChat(run.chat ?? routine.chat)
        } catch {
            problem = error.localizedDescription
        }
    }
}

extension Routine {
    /// Whether it is what follows the person's work rather than a routine they made.
    var isWork: Bool { followsWork == true }
}
