import OrbKit
import SwiftUI

/// What the server can do beyond its usual work, each off until those who look after it turn it on, in groups by what it
/// touches, as on the desktop. A feature a server does not know stays off.
struct FeatureSettings: View {
    let api: Api
    @State private var now: Features?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            if let now {
                PageSection(
                    title: String(localized: "Learning"),
                    footer: String(localized: "Once a week each bot's small model looks over what its owner asked it in the last weeks and proposes a skill for work that keeps coming back. Nothing is added until the owner accepts. A look costs a little of the bot's usage; a person who turned updating notes from conversations off is left out.")
                ) {
                    toggle(String(localized: "Propose skills for repeated work"), now.proactiveSkillProposals) { EditFeatures(proactiveSkillProposals: $0) }
                }
                PageSection(
                    title: String(localized: "Managing the server"),
                    footer: String(localized: "The owner and the admins can let a bot of their own see the server's health, usage and access log, and with their yes on a card repair it and change spending limits. You choose on each bot's page. Turning this off takes back what every bot was given.")
                ) {
                    toggle(String(localized: "Bots that look after the server"), now.botAdmin) { EditFeatures(botAdmin: $0) }
                }
                SettingsNote(text: String(localized: "What this server can do beyond its usual work, for everyone on it. Turning one off stops it at once and keeps what it made."))
            } else if problem == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .disabled(busy)
        .task {
            do { now = try await api.serverSettings().features ?? Features() } catch { problem = error.localizedDescription }
        }
    }

    func toggle(_ label: String, _ on: Bool?, _ change: @escaping (Bool) -> EditFeatures) -> some View {
        ToggleRow(label: label, isOn: Binding(get: { on == true }, set: { on in save(change(on)) }))
    }

    func save(_ change: EditFeatures) {
        Task {
            busy = true
            defer { busy = false }
            do {
                now = try await api.editServerSettings(EditServerSettings(features: change)).features ?? Features()
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
