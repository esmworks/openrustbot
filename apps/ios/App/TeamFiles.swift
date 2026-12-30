import OrbKit
import SwiftUI
import UniformTypeIdentifiers

/// A team just written or opened from a file, and what the file that made it left out.
struct KeptTeam: Identifiable {
    let entry: TemplateEntry
    var left: [String] = []
    var id: String { entry.id }
}

/// Reads a team file and keeps it among the person's own.
@MainActor func keepTeamFile(_ url: URL, api: Api) async throws -> KeptTeam {
    let open = url.startAccessingSecurityScopedResource()
    defer { if open { url.stopAccessingSecurityScopedResource() } }
    do {
        let file = try Data(contentsOf: url)
        guard (try? JSONSerialization.jsonObject(with: file)) != nil else { throw SettingsInputError(words: String(localized: "this is not a team file")) }
        return KeptTeam(entry: try await api.keepTeam(file))
    } catch {
        throw SettingsInputError(words: String(localized: "The file could not be opened: \(error.localizedDescription)"))
    }
}

/// A team as the file others open.
func teamFile(_ team: TeamTemplate) throws -> URL {
    let writer = JSONEncoder()
    writer.outputFormatting = [.prettyPrinted, .sortedKeys]
    return try shownFile(try writer.encode(team), name: "\(team.name.replacingOccurrences(of: "/", with: "-")).json")
}

/// Some of the person's bots written as a team, to make the same team again or on another server.
struct NewTeamSheet: View {
    let api: Api
    let bots: [Bot]
    let made: (KeptTeam) -> Void
    @State private var name = ""
    @State private var about = ""
    @State private var chosen: Set<String> = []
    @State private var routines = false
    @State private var tasks = false
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Make a team of your bots")) {
                PageHint(String(localized: "The bots you pick become a team file with their instructions, skills and rules, to make the same team again or on another server. Chats, files, accounts and connections do not go into it."))
                PageSection {
                    SettingsFieldRow(label: String(localized: "The team's name"), text: $name, placeholder: String(localized: "For example: Support team"))
                    RowDivider()
                    SettingsFieldRow(label: String(localized: "What is it for?"), text: $about, placeholder: String(localized: "One sentence is enough"))
                }
                PageSection(title: String(localized: "Bots")) {
                    ForEach(Array(bots.enumerated()), id: \.element.id) { i, bot in
                        if i > 0 { RowDivider() }
                        PickRow(name: bot.name, detail: bot.description, isOn: Binding { chosen.contains(bot.id) } set: { on in
                            if on { chosen.insert(bot.id) } else { chosen.remove(bot.id) }
                        }) { BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32) }
                    }
                }
                PageSection(footer: String(localized: "They come switched off in the new team.")) {
                    ToggleRow(label: String(localized: "Take their routines too"), isOn: $routines)
                }
                PageSection(footer: String(localized: "They wait unstarted in the new team.")) {
                    ToggleRow(label: String(localized: "Take their open tasks too"), isOn: $tasks)
                }
                if let problem { ProblemLine(text: problem, comes: true) }
                Button(action: make) {
                    if busy { ProgressView() } else { Text("Make the team file") }
                }
                .buttonStyle(PrimaryButton())
                .disabled(busy || name.typed.isEmpty || chosen.isEmpty)
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .interactiveDismissDisabled(busy)
    }

    func make() {
        busy = true
        problem = nil
        Task {
            do {
                // In the order the list shows them, as the team's bots are made in it.
                let out = try await api.exportTeam(ExportTemplate(name: name.typed, description: about.typed, bots: bots.map(\.id).filter(chosen.contains), routines: routines, tasks: tasks))
                made(KeptTeam(entry: try await api.keepTeam(try JSONEncoder().encode(out.template)), left: out.left ?? []))
            } catch {
                problem = String(localized: "The team file could not be made: \(error.localizedDescription)")
            }
            busy = false
        }
    }
}
