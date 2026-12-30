import OrbKit
import SwiftUI

/// One skill: when it is used, its steps, and the person's bots, each given it or having it taken away with a press.
struct SkillSheet: View {
    let api: Api
    let bots: [Bot]
    var manages = false
    /// The folder name the bots know it by.
    let name: String
    /// The catalog's copy, when it is one of the catalog's.
    let entry: CatalogSkill?
    /// Each bot's skills as the page read them.
    @State var have: [String: [Skill]]
    /// The skills new bots are given; none until read, or from a server that gives none.
    @Binding var forNew: [NewBotSkill]?
    /// Reads a bot's skills again once one is given or taken.
    let changed: (String) async -> Void
    @State private var text: SkillText?
    @State private var shared: [SharedSkill]?
    @State private var problem: String?
    @State private var busy: String?
    @State private var taking: Bot?
    @Environment(\.dismiss) private var dismiss

    func kept(_ bot: Bot) -> Skill? { have[bot.id]?.first { $0.name == name } }
    func has(_ bot: Bot) -> Bool { kept(bot).map { $0.off != true } == true }

    /// What a bot's line says of a skill every bot is given.
    func words(_ bot: Bot) -> String? {
        guard let skill = kept(bot) else { return nil }
        if skill.off == true { return String(localized: "Turned off for this bot") }
        if skill.locked == true { return String(localized: "Locked") }
        return skill.overrides == nil ? nil : String(localized: "This bot's own version")
    }

    var title: String { entry?.title ?? skillTitle(name) }
    var description: String? { entry?.description ?? text?.description ?? have.values.flatMap { $0 }.first { $0.name == name }?.description }
    var steps: String? { entry?.body ?? text?.body }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let problem { PartNote(text: problem, problem: true) }
                    if let description {
                        PageSection(title: String(localized: "When to use it")) {
                            Text(description).font(.system(size: 16)).foregroundStyle(Palette.foreground)
                                .padding(16).frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    PageSection(title: String(localized: "Bots"), footer: String(localized: "A bot that has it does that job with these steps when asked. Press a bot to add it, or to take it away.")) {
                        if bots.isEmpty {
                            PageRow(label: String(localized: "Add a bot first."))
                        }
                        ForEach(Array(bots.enumerated()), id: \.element.id) { i, bot in
                            if i > 0 { RowDivider().padding(.leading, 44) }
                            Button { toggle(bot) } label: {
                                HStack(spacing: 12) {
                                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(bot.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                                        if let words = words(bot) {
                                            Text(words).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                                        }
                                    }
                                    Spacer()
                                    if busy == bot.id {
                                        ProgressView()
                                    } else if kept(bot)?.locked == true {
                                        Glyph.lock.image(22).foregroundStyle(Palette.mutedText)
                                    } else if has(bot) {
                                        Glyph.circleCheck.image(26).foregroundStyle(Palette.success)
                                    } else {
                                        Glyph.plus.image(26).foregroundStyle(Palette.mutedText)
                                    }
                                }
                                .padding(.horizontal, 16)
                                .frame(minHeight: 52)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(Pressed(shape: Rectangle()))
                            .disabled(busy != nil || have[bot.id] == nil || kept(bot)?.locked == true)
                            .accessibilityValue(has(bot) ? Text("Added") : Text(""))
                        }
                    }
                    // A server that cannot give a skill to every bot has said nothing.
                    if shared != nil, let giver = bots.first(where: { has($0) && kept($0)?.unreadable != true }) {
                        SkillForAll(api: api, name: name, giver: giver, manages: manages, shared: Binding(get: { shared ?? [] }, set: { shared = $0 })) { await reread() }
                    }
                    if let given = forNew {
                        let giver = bots.first { has($0) && kept($0)?.unreadable != true }
                        if giver != nil || given.contains(where: { $0.name == name }) {
                            SkillForNewBots(api: api, name: name, giver: giver, given: Binding { forNew ?? [] } set: { forNew = $0 })
                        }
                    }
                    if let steps {
                        PageSection(title: String(localized: "Steps")) {
                            Text(steps).font(.system(size: 15)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                                .padding(16).frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
                .padding(16)
            }
            .background(Palette.background)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .task { shared = try? await api.sharedSkills() }
            .task { await readText() }
            .confirmationDialog(String(localized: "Take the skill away?"), isPresented: Binding(get: { taking != nil }, set: { if !$0 { taking = nil } }), titleVisibility: .visible, presenting: taking) { bot in
                Button(String(localized: "Take away"), role: .destructive) { take(from: bot) }
            } message: { bot in
                if kept(bot)?.layer != nil {
                    Text("All bots have \(title). Turn it off for \(bot.name) only?")
                } else {
                    Text("Take \(title) away from \(bot.name)? Its copy in the bot's folder is deleted.")
                }
            }
        }
    }

    /// The steps of a skill the catalog does not have, read from a bot that has it.
    func readText() async {
        guard entry == nil, text == nil, let bot = bots.first(where: has) else { return }
        do { text = try await api.skill(bot: bot.id, name: name) } catch { problem = error.localizedDescription }
    }

    func toggle(_ bot: Bot) {
        if has(bot) { taking = bot } else { give(to: bot) }
    }

    /// Every bot's skills again, after something changed for all of them.
    func reread() async {
        for bot in bots {
            if let list = try? await api.skills(bot: bot.id) { have[bot.id] = list }
            await changed(bot.id)
        }
        // The first bot that has it may have another text now, as a locked skill replaces its own.
        if entry == nil, let bot = bots.first(where: has), let now = try? await api.skill(bot: bot.id, name: name) { text = now }
    }

    func give(to bot: Bot) {
        if kept(bot)?.off == true {
            busy = bot.id
            Task {
                do {
                    try await api.turnOnSkill(bot: bot.id, name: name)
                    problem = nil
                    await reread()
                } catch {
                    problem = error.localizedDescription
                }
                busy = nil
            }
            return
        }
        guard let steps, let description else {
            problem = String(localized: "Still reading the chosen bots' skills; try again in a moment.")
            return
        }
        busy = bot.id
        Task {
            do {
                _ = try await api.putSkill(bot: bot.id, name: name, description: description, body: steps)
                have[bot.id, default: []].append(Skill(name: name, description: description))
                problem = nil
                await changed(bot.id)
            } catch {
                problem = String(localized: "Could not add the skill: \(error.localizedDescription)")
            }
            busy = nil
        }
    }

    func take(from bot: Bot) {
        busy = bot.id
        Task {
            do {
                try await api.deleteSkill(bot: bot.id, name: name)
                problem = nil
                // A shared one of the name may stand in its place, or be listed as turned off.
                have[bot.id] = try await api.skills(bot: bot.id)
                await changed(bot.id)
            } catch {
                problem = error.localizedDescription
            }
            busy = nil
        }
    }
}

/// A skill written by the person: its name, when to use it and its steps, written into each bot they pick.
struct NewSkillSheet: View {
    let api: Api
    let bots: [Bot]
    let have: [String: [Skill]]
    let changed: (String) async -> Void
    @State private var name = ""
    @State private var description = ""
    @State private var steps = ""
    @State private var chosen: Set<String> = []
    @State private var problem: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var cleanName: String { name.trimmingCharacters(in: .whitespaces) }

    /// Lowercase letters and digits joined by hyphens, as the server takes it.
    var nameOK: Bool { cleanName.range(of: "^[a-z0-9]+(-[a-z0-9]+)*$", options: .regularExpression) != nil }

    var ready: Bool {
        nameOK && !description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !steps.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !chosen.isEmpty
    }

    var body: some View {
        NavigationStack {
            Form {
                if let problem { Section { Text(problem).foregroundStyle(Palette.destructive) } }
                Section {
                    TextField("weekly-report", text: $name)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } header: {
                    Text("Name")
                } footer: {
                    Text(!cleanName.isEmpty && !nameOK ? String(localized: "The name takes lowercase letters and digits joined by hyphens.") : String(localized: "Lowercase letters and digits joined by hyphens, such as weekly-report; the bot knows it by this name."))
                }
                Section(String(localized: "When to use it")) {
                    TextField(String(localized: "When a weekly report is asked for"), text: $description, axis: .vertical)
                }
                Section(String(localized: "Steps")) {
                    TextEditor(text: $steps).frame(minHeight: 200)
                }
                Section(String(localized: "Bots")) {
                    ForEach(bots, id: \.id) { bot in
                        let taken = have[bot.id]?.contains { $0.name == cleanName } == true
                        Button {
                            if chosen.contains(bot.id) { chosen.remove(bot.id) } else { chosen.insert(bot.id) }
                        } label: {
                            HStack(spacing: 12) {
                                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(bot.name).foregroundStyle(Palette.foreground)
                                    if taken {
                                        Text("\(bot.name) already has a skill with this name; choose another name.")
                                            .font(.system(size: 13)).foregroundStyle(Palette.amber)
                                    }
                                }
                                Spacer()
                                if chosen.contains(bot.id) { Glyph.check.image().foregroundStyle(Palette.foreground) }
                            }
                        }
                    }
                }
            }
            .navigationTitle(String(localized: "New skill"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(String(localized: "Save")) { save() }.disabled(!ready || busy)
                }
            }
        }
    }

    func save() {
        if let bot = bots.first(where: { chosen.contains($0.id) && have[$0.id]?.contains { $0.name == cleanName } == true }) {
            problem = String(localized: "\(bot.name) already has a skill with this name; choose another name.")
            return
        }
        busy = true
        let words = description.trimmingCharacters(in: .whitespacesAndNewlines)
        let body = steps.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            do {
                for bot in bots where chosen.contains(bot.id) {
                    _ = try await api.putSkill(bot: bot.id, name: cleanName, description: words, body: body)
                    await changed(bot.id)
                }
                dismiss()
            } catch {
                problem = String(localized: "Could not add the skill: \(error.localizedDescription)")
                busy = false
            }
        }
    }
}
