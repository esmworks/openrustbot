import OrbKit
import SwiftUI

/// Whether each bot the person makes from now on is given a skill, as the bot it was chosen from has it.
struct SkillForNewBots: View {
    let api: Api
    let name: String
    /// The bot whose words are given; none when no bot has the skill any more.
    let giver: Bot?
    /// The skills new bots are given, as last read.
    @Binding var given: [NewBotSkill]
    @State private var busy = false
    @State private var problem: String?

    var on: Bool { given.contains { $0.name == name } }

    var body: some View {
        PageSection(footer: problem ?? (on ? String(localized: "Every new bot will have \(name).") : nil)) {
            ToggleRow(label: String(localized: "Give it to every new bot"), isOn: Binding { on } set: { give in
                busy = true
                Task {
                    do {
                        try await api.giveNewBots(name, from: give ? giver?.id : nil)
                        given = try await api.newBotSkills()
                        problem = nil
                    } catch { problem = error.localizedDescription }
                    busy = false
                }
            })
        }
        .disabled(busy)
    }
}

/// Whether a skill is given to all of the person's bots or to every bot on the server, and whether it is locked there.
struct SkillForAll: View {
    let api: Api
    let name: String
    /// The bot whose words are given.
    let giver: Bot
    let manages: Bool
    /// What every bot is given, as last read.
    @Binding var shared: [SharedSkill]
    let changed: () async -> Void
    @State private var busy = false
    @State private var problem: String?
    @State private var asking: Ask?

    /// What is asked before it is done, as it reaches many bots.
    enum Ask: Hashable {
        case everyone
        case stopMine, stopEveryone
    }

    func at(_ layer: SkillLayer) -> SharedSkill? { shared.first { $0.name == name && $0.layer == layer } }

    /// The one whose lock the person may change, their own before the server's.
    var held: SharedSkill? { at(.person) ?? (manages ? at(.server) : nil) }

    var body: some View {
        PageSection(title: String(localized: "Who else gets it"), footer: footer) {
            ToggleRow(label: String(localized: "All my bots"), isOn: Binding(get: { at(.person) != nil }, set: { on in
                if on { put(.person, PutSharedSkill(bot: giver.id)) } else { asking = .stopMine }
            }))
            if manages {
                RowDivider()
                ToggleRow(label: String(localized: "Every bot on this server"), isOn: Binding(get: { at(.server) != nil }, set: { on in
                    asking = on ? .everyone : .stopEveryone
                }))
            }
            if let held {
                RowDivider()
                ToggleRow(label: String(localized: "Not to be changed on one bot"), isOn: Binding(get: { held.locked == true }, set: { on in
                    put(held.layer, PutSharedSkill(locked: on))
                }))
            }
        }
        .disabled(busy)
        .confirmationDialog(question, isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), titleVisibility: .visible, presenting: asking) { ask in
            switch ask {
            case .everyone: Button(String(localized: "Give it to all")) { put(.server, PutSharedSkill(bot: giver.id)) }
            case .stopMine: Button(String(localized: "Stop giving it"), role: .destructive) { put(.person, nil) }
            case .stopEveryone: Button(String(localized: "Stop giving it"), role: .destructive) { put(.server, nil) }
            }
        } message: { ask in
            if ask == .everyone {
                Text("The bots of everyone on this server will follow \(name). Anyone can turn it off for their own bot unless you lock it.")
            } else {
                Text("\(name) goes from every bot it was given to. A bot that had it of its own keeps it.")
            }
        }
    }

    var question: String {
        asking == .everyone ? String(localized: "Give the skill to every bot on the server?") : String(localized: "Stop giving the skill to all bots?")
    }

    var footer: String {
        problem ?? String(localized: "A bot with its own version of the skill keeps that, unless the skill is locked.")
    }

    func put(_ layer: SkillLayer, _ change: PutSharedSkill?) {
        busy = true
        Task {
            do {
                try await api.shareSkill(layer, name: name, change)
                shared = try await api.sharedSkills()
                problem = nil
                await changed()
            } catch {
                problem = error.localizedDescription
            }
            busy = false
        }
    }
}
