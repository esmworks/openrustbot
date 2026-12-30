import OrbKit
import SwiftUI

/// Keşfet › Beceriler: the skills the person's bots have, each with how many of their bots have it, then the
/// catalog's by group. The skills bots proposed wait at the top for an answer.
struct SkillsPart: View {
    enum Filter: Hashable, CaseIterable {
        case all, yours, catalog
    }

    let api: Api
    let store: ChatStore
    let me: Person
    var manages = false
    let suggestions: [SkillSuggestion]
    let reload: () async -> Void
    /// The plus at the top asked for a new skill.
    @Binding var writing: Bool
    @State private var catalog: Catalog?
    /// Each bot's skills, by bot, as last read.
    @State private var have: [String: [Skill]] = [:]
    /// The skills new bots are given; none until read, or from a server that gives none.
    @State private var forNew: [NewBotSkill]?
    @State private var problem: String?
    @State private var note: String?
    @State private var find = ""
    @State private var filter = Filter.all
    @State private var looking: SkillKey?
    @State private var editing: SkillSuggestion?
    @State private var busy: String?

    var bots: [Bot] { ownBots(store, me: me) }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            PartIntro(text: String(localized: "Instructions that teach a bot one job. Add them from the catalog or write your own."))
            SearchBox(prompt: String(localized: "Search skills"), text: $find)
            filters
            if let problem { PartNote(text: problem, problem: true) }
            if let note { PartNote(text: note) }
            if !suggestions.isEmpty && filter != .catalog { proposals }
            if filter != .catalog { yours }
            if filter != .yours { catalogGroups }
        }
        .task { await load() }
        .sheet(item: $looking) { key in
            SkillSheet(api: api, bots: bots, manages: manages, name: key.id, entry: catalog?.skills?.first { $0.name == key.id }, have: have, forNew: $forNew) { bot in
                await readSkills(of: bot)
            }
        }
        .sheet(isPresented: $writing) {
            NewSkillSheet(api: api, bots: bots, have: have) { bot in await readSkills(of: bot) }
        }
        .sheet(item: $editing) { s in
            SuggestionEditor(suggestion: s, botName: botName(s.bot)) { edit in
                _ = try await api.acceptSkillSuggestion(s.id, edit)
                await reload()
                await readSkills(of: s.bot)
                note = String(localized: "Skill \(edit.name ?? s.name) was added to bot \(botName(s.bot))")
            }
        }
    }

    var typed: String { find.trimmingCharacters(in: .whitespaces) }

    func matches(_ texts: String...) -> Bool { typed.isEmpty || texts.contains { holds($0, typed: typed) } }

    func botName(_ id: String) -> String { store.bots.first { $0.id == id }?.name ?? String(localized: "Bot") }

    var filters: some View {
        HStack(spacing: 0) {
            ForEach(Filter.allCases, id: \.self) { f in
                let chosen = f == filter
                Button { filter = f } label: {
                    Text(filterName(f))
                        .font(.system(size: 15, weight: chosen ? .semibold : .regular))
                        .foregroundStyle(chosen ? Palette.foreground : Palette.mutedText)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(chosen ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 10))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
        .padding(4)
        .frame(height: 44)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Palette.border, lineWidth: 1 / UIScreen.main.scale))
    }

    func filterName(_ f: Filter) -> String {
        switch f {
        case .all: String(localized: "All")
        case .yours: String(localized: "Yours")
        case .catalog: String(localized: "Catalog")
        }
    }

    // MARK: Proposals

    var proposals: some View {
        VStack(alignment: .leading, spacing: 10) {
            PartHeading(text: String(localized: "Skills your bots proposed"), count: suggestions.count)
            ForEach(suggestions, id: \.id) { s in
                VStack(alignment: .leading, spacing: 8) {
                    Text("\(botName(s.bot)) suggests").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    Text(s.name).font(.system(size: 16, weight: .medium)).foregroundStyle(Palette.foreground)
                    Text(s.description).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                    HStack(spacing: 8) {
                        Button(String(localized: "Dismiss"), role: .destructive) { run(s.id) { try await api.dismissSkillSuggestion(s.id); await reload() } }
                        Spacer()
                        Button(String(localized: "Edit")) { editing = s }
                        Button(String(localized: "Accept")) {
                            run(s.id) {
                                _ = try await api.acceptSkillSuggestion(s.id)
                                await reload()
                                await readSkills(of: s.bot)
                                note = String(localized: "Skill \(s.name) was added to bot \(botName(s.bot))")
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .foregroundStyle(Palette.onPrimary)
                    }
                    .buttonStyle(.bordered)
                    .disabled(busy == s.id)
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .cardGround()
            }
        }
    }

    // MARK: The person's skills

    /// Every skill a bot of the person has, once, by name, with how many of their bots have it.
    var ownSkills: [(skill: Skill, on: Int)] {
        var seen: [String: (Skill, Int)] = [:]
        for bot in bots {
            for skill in have[bot.id] ?? [] where skill.off != true {
                seen[skill.name] = (seen[skill.name]?.0 ?? skill, (seen[skill.name]?.1 ?? 0) + 1)
            }
        }
        return seen.values.map { (skill: $0.0, on: $0.1) }.sorted { $0.skill.name < $1.skill.name }
    }

    /// Skills new bots are given that no bot has any more, listed so they can be stopped.
    var leftForNew: [String] {
        guard let forNew, bots.allSatisfy({ have[$0.id] != nil }) else { return [] }
        let known = Set(ownSkills.map(\.skill.name))
        return forNew.map(\.name).filter { !known.contains($0) && matches($0) }.sorted()
    }

    @ViewBuilder var yours: some View {
        ForEach(leftForNew, id: \.self) { name in
            SkillCard(title: skillTitle(name), description: String(localized: "New bots get it too"), look: .own) { EmptyView() } open: { looking = SkillKey(id: name) }
        }
        let list = ownSkills.filter { matches($0.skill.name, $0.skill.description) }
        if !list.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                PartHeading(text: String(localized: "Your skills"), count: list.count)
                ForEach(list, id: \.skill.name) { item in
                    let entry = catalog?.skills?.first { $0.name == item.skill.name }
                    SkillCard(title: entry?.title ?? skillTitle(item.skill.name), description: item.skill.description, look: entry.map { look(of: $0.name) } ?? .own) {
                        let on = String(localized: "On for \(item.on) of \(bots.count) bots")
                        StateLine(text: forNew?.contains { $0.name == item.skill.name } == true ? "\(on) · \(String(localized: "New bots get it too"))" : on)
                    } open: { looking = SkillKey(id: item.skill.name) }
                }
            }
        } else if filter == .yours, catalog != nil {
            PartNote(text: typed.isEmpty ? String(localized: "None of your bots has a skill yet.") : String(localized: "No skill of yours matches."))
        }
    }

    // MARK: The catalog

    @ViewBuilder var catalogGroups: some View {
        if let catalog {
            ForEach(Array((catalog.skillGroups ?? []).enumerated()), id: \.element.key) { i, group in
                let skills = group.items.compactMap { name in catalog.skills?.first { $0.name == name } }.filter { matches($0.title, $0.description) }
                if !skills.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        PartHeading(text: group.name, count: skills.count)
                        ForEach(skills, id: \.name) { skill in
                            let added = bots.contains { b in have[b.id]?.contains { $0.name == skill.name && $0.off != true } == true }
                            SkillCard(title: skill.title, description: skill.description, look: SkillLook.group(i), lines: 2) {
                                EmptyView()
                            } trailing: {
                                if added {
                                    Label(String(localized: "Added"), glyph: .check, size: 17)
                                        .font(.system(size: 14, weight: .medium))
                                        .foregroundStyle(Palette.success)
                                        .labelStyle(.titleAndIcon)
                                } else {
                                    Label(String(localized: "Add"), glyph: .plus, size: 17)
                                        .font(.system(size: 14, weight: .medium))
                                        .foregroundStyle(Palette.foreground)
                                        .padding(.horizontal, 12)
                                        .frame(height: 30)
                                        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 15))
                                }
                            } open: { looking = SkillKey(id: skill.name) }
                        }
                    }
                }
            }
        } else if problem == nil {
            PartNote(text: String(localized: "Loading…"))
        }
    }

    /// The look of a catalog skill: its group's, by the group's place in the catalog.
    func look(of name: String) -> SkillLook {
        let i = catalog?.skillGroups?.firstIndex { $0.items.contains(name) }
        return i.map { SkillLook.group($0) } ?? .own
    }

    func load() async {
        do {
            catalog = try await api.catalog()
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
        forNew = try? await api.newBotSkills()
        await withTaskGroup(of: (String, [Skill]?).self) { group in
            for bot in bots {
                group.addTask { (bot.id, try? await api.skills(bot: bot.id)) }
            }
            for await (bot, list) in group {
                if let list { have[bot] = list }
            }
        }
    }

    func readSkills(of bot: String) async {
        if let list = try? await api.skills(bot: bot) { have[bot] = list }
    }

    func run(_ key: String, _ work: @escaping () async throws -> Void) {
        busy = key
        Task {
            do {
                try await work()
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
            busy = nil
        }
    }
}

/// The person's own bots, which they may give skills and connections to.
@MainActor func ownBots(_ store: ChatStore, me: Person) -> [Bot] {
    store.inOrder(store.bots.filter { $0.archived != true && ($0.owner ?? me.id) == me.id })
}

/// A skill's folder name as words: `weekly-report` is "Weekly report".
func skillTitle(_ name: String) -> String {
    let words = name.replacingOccurrences(of: "-", with: " ")
    return words.prefix(1).uppercased() + words.dropFirst()
}

struct SkillKey: Identifiable, Hashable {
    let id: String
}

/// How a skill's mark looks: the person's own in the brand's blue, a catalog one in its group's colour.
enum SkillLook {
    case own
    case group(Int)

    var color: Color {
        switch self {
        case .own: Palette.brand
        case .group(let i): Palette.chart(["blue", "violet", "aqua", "orange", "magenta", "green", "yellow", "red"][i % 8])
        }
    }

    /// Every skill wears the same mark, as on the desktop.
    var symbol: Glyph { .sparkles }
}

/// A skill as a card: its mark, its name and when it is used, and a line or a badge of its own.
struct SkillCard<Under: View, Trailing: View>: View {
    let title: String
    let description: String
    let look: SkillLook
    var lines = 1
    @ViewBuilder let under: Under
    @ViewBuilder let trailing: Trailing
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                look.symbol.image(24)
                    .foregroundStyle(look.color)
                    .frame(width: 40, height: 40)
                    .background(look.color.opacity(0.15), in: RoundedRectangle(cornerRadius: 12))
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).font(.system(size: 16, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                    Text(description).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(lines)
                    under
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                trailing
            }
            .padding(12)
            .cardGround()
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(.plain)
    }
}

extension SkillCard where Trailing == EmptyView {
    init(title: String, description: String, look: SkillLook, lines: Int = 1, @ViewBuilder under: () -> Under, open: @escaping () -> Void) {
        self.init(title: title, description: description, look: look, lines: lines, under: under, trailing: { EmptyView() }, open: open)
    }
}
