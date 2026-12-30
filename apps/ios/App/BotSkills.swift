import OrbKit
import SwiftUI

/// The skills one bot has, on its page: each opens to its steps, another is written, and all are cleared at once.
struct BotSkillsSection: View {
    let api: Api
    let bot: Bot
    @State private var skills: [Skill]?
    @State private var forNew: [NewBotSkill]?
    @State private var looking: SkillKey?
    @State private var writing = false
    @State private var ask: Ask?
    @State private var problem: String?

    /// Those every bot is given are not this one's to delete.
    var own: [Skill] { (skills ?? []).filter { $0.layer == nil } }

    var body: some View {
        PageSection(title: String(localized: "Skills"), footer: skills?.isEmpty == true ? String(localized: "No skills yet. Skills teach the bot how to do a kind of work.") : nil) {
            ForEach(skills ?? [], id: \.name) { skill in
                PageRow(label: skillTitle(skill.name), value: skill.off == true ? String(localized: "Off") : nil, detail: skill.description) { looking = SkillKey(id: skill.name) }
                RowDivider()
            }
            PageRow(label: String(localized: "Add a skill"), symbol: .plus) { writing = true }
            // A bot taught many skills it no longer needs is cleared in one step rather than one by one.
            if own.count > 1 {
                RowDivider()
                PageRow(label: String(localized: "Delete all"), symbol: .trash, destructive: true) {
                    let names = own.map(\.name)
                    ask = Ask(title: String(localized: "Delete all"), words: String(localized: "Delete all \(names.count) skills of the bot from its folder?"), yes: String(localized: "Delete"), destroys: true) {
                        try await clear(names)
                    }
                }
            }
            if let problem {
                RowDivider()
                ProblemLine(text: problem).padding(.vertical, 10)
            }
        }
        .asks($ask) { problem = $0 }
        .task {
            await read()
            forNew = try? await api.newBotSkills()
        }
        .sheet(item: $looking) { key in
            SkillSheet(api: api, bots: [bot], name: key.id, entry: nil, have: [bot.id: skills ?? []], forNew: $forNew) { _ in await read() }
        }
        .sheet(isPresented: $writing) {
            NewSkillSheet(api: api, bots: [bot], have: [bot.id: skills ?? []]) { _ in await read() }
        }
    }

    func read() async {
        do { skills = try await api.skills(bot: bot.id) } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    /// One that cannot be deleted does not keep the others.
    func clear(_ names: [String]) async throws {
        var failed: (any Error)?
        for name in names {
            do { try await api.deleteSkill(bot: bot.id, name: name) } catch { failed = failed ?? error }
        }
        await read()
        if let failed { throw failed }
    }
}
