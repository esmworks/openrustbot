import OrbKit
import SwiftUI

/// Keşfet › Hazır botlar: bots that come with their own skills and routines, the featured ones first and the rest by
/// what they are for. One the person already has opens its chat instead of being added again.
struct StartersPart: View {
    let api: Api
    let store: ChatStore
    let me: Person
    let openChat: (String) -> Void
    @State private var catalog: Catalog?
    @State private var problem: String?
    @State private var find = ""
    @State private var adding: String?
    @State private var looking: Starter?

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            PartIntro(text: String(localized: "Bots that come with their own skills and routines. Add one in a tap."))
            SearchBox(prompt: String(localized: "Search bots"), text: $find)
            if let problem { PartNote(text: problem, problem: true) }
            if let catalog {
                let starters = catalog.starters ?? []
                let typed = find.trimmingCharacters(in: .whitespaces)
                if !typed.isEmpty {
                    let found = starters.filter { holds($0.name, typed: typed) || holds($0.description, typed: typed) }
                    if found.isEmpty {
                        PartNote(text: String(localized: "Nothing matches “\(typed)”."))
                    } else {
                        rows(found)
                    }
                } else {
                    let featured = (catalog.featured ?? []).compactMap { id in starters.first { $0.id == id } }
                    if !featured.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            PartHeading(text: String(localized: "Featured"))
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(alignment: .top, spacing: 12) {
                                    ForEach(featured, id: \.id) { featuredCard($0) }
                                }
                            }
                            .scrollClipDisabled()
                        }
                    }
                    TeamsSection(api: api, store: store, catalog: catalog, bots: ownBots(store, me: me), openChat: openChat)
                    ForEach(catalog.starterGroups ?? [], id: \.key) { group in
                        let items = group.items.compactMap { id in starters.first { $0.id == id } }
                        if !items.isEmpty {
                            VStack(alignment: .leading, spacing: 6) {
                                PartHeading(text: group.name)
                                rows(items)
                            }
                        }
                    }
                }
            } else if problem == nil {
                PartNote(text: String(localized: "Loading…"))
            }
        }
        .task { await load() }
        .sheet(item: $looking) { starter in
            StarterSheet(starter: starter, catalog: catalog, have: had(starter), busy: adding == starter.id) {
                looking = nil
                if let bot = had(starter) { open(bot.id) } else { add(starter) }
            }
        }
    }

    func load() async {
        do {
            catalog = try await api.catalog()
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    /// The person's bot made from it, found by its name: the server keeps no mark of where a bot came from.
    func had(_ starter: Starter) -> Bot? {
        store.bots.first { $0.archived != true && ($0.owner ?? me.id) == me.id && $0.name.compare(starter.name, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame }
    }

    func featuredCard(_ s: Starter) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .top) {
                BotAvatar(id: s.id, name: s.name, avatar: s.avatar, color: s.color, size: 52)
                Spacer()
                action(s)
            }
            .padding(.bottom, 8)
            Text(s.name).font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
            Text(s.description).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(2, reservesSpace: true)
            Text(kit(s)).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(1).padding(.top, 6)
        }
        .padding(14)
        .frame(width: 250, alignment: .leading)
        .cardGround()
        .contentShape(RoundedRectangle(cornerRadius: 16))
        .onTapGesture { looking = s }
    }

    func rows(_ list: [Starter]) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(list.enumerated()), id: \.element.id) { i, s in
                if i > 0 { RowDivider().padding(.leading, 56) }
                HStack(spacing: 12) {
                    BotAvatar(id: s.id, name: s.name, avatar: s.avatar, color: s.color, size: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(s.name).font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                        Text(s.description).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(2)
                        Text(kit(s)).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    action(s)
                }
                .padding(.leading, 16)
                .padding(.trailing, 8)
                .padding(.vertical, 12)
                .contentShape(Rectangle())
                .onTapGesture { looking = s }
            }
        }
        .cardGround()
    }

    /// The plus that adds it, or the chat button for one the person has.
    @ViewBuilder func action(_ s: Starter) -> some View {
        if let bot = had(s) {
            IconButton(symbol: .messageCircle, label: "Open chat") { open(bot.id) }
        } else {
            AddDisc(label: String(localized: "Add"), busy: adding == s.id) { add(s) }
        }
    }

    /// What it brings, as "2 skills · 1 routine, off".
    func kit(_ s: Starter) -> String { starterKit(s) }

    func add(_ s: Starter) {
        adding = s.id
        Task {
            do {
                let made = try await api.addStarter(s.id)
                // The chat opens once the feed has brought the new bot, so its page has what it shows.
                for _ in 0..<30 where !store.bots.contains(where: { $0.id == made.bot.id }) {
                    try? await Task.sleep(for: .milliseconds(100))
                }
                problem = nil
                openChat(made.chat.id)
            } catch {
                problem = error.localizedDescription
            }
            adding = nil
        }
    }

    func open(_ bot: String) {
        if let chat = listedChats(store, bot: bot).first { openChat(chat.id) }
    }
}

func starterKit(_ s: Starter) -> String {
    var parts: [String] = []
    let skills = s.skills?.count ?? 0
    let routines = s.routines?.count ?? 0
    if skills > 0 { parts.append(String(localized: "\(skills) skills")) }
    if routines > 0 { parts.append(String(localized: "\(routines) routines, off")) }
    return parts.joined(separator: " · ")
}

/// A ready-made bot before it is added: what it does, the skills and routines it brings, the services it works
/// with and its instructions.
struct StarterSheet: View {
    let starter: Starter
    let catalog: Catalog?
    let have: Bot?
    let busy: Bool
    let act: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HStack(spacing: 14) {
                        BotAvatar(id: starter.id, name: starter.name, avatar: starter.avatar, color: starter.color, size: 64)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(starter.name).font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
                            Text(starterKit(starter)).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                        }
                    }
                    Text(starter.description).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    if starter.browser == true {
                        note(.compass, String(localized: "It comes with a browser of its own, for work done on websites."))
                    }
                    if let skills = starter.skills, !skills.isEmpty {
                        PageSection(title: String(localized: "Skills")) {
                            ForEach(Array(skills.enumerated()), id: \.offset) { i, name in
                                if i > 0 { RowDivider() }
                                let skill = catalog?.skills?.first { $0.name == name }
                                PageRow(label: skill?.title ?? name, detail: skill?.description, symbol: .sparkles)
                            }
                        }
                    }
                    if let routines = starter.routines, !routines.isEmpty {
                        PageSection(title: String(localized: "Routines")) {
                            ForEach(Array(routines.enumerated()), id: \.offset) { i, r in
                                if i > 0 { RowDivider() }
                                PageRow(label: r.name, detail: String(localized: "Starts switched off"), symbol: .clock)
                            }
                        }
                    }
                    if let apps = starter.apps, !apps.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Works with").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                            HStack(spacing: 8) {
                                ForEach(apps.prefix(8), id: \.self) { ServiceLogo(id: $0, name: $0, size: 32) }
                            }
                            .padding(.horizontal, 16)
                            Text("Offered in its chat; each one connects with your own account.")
                                .font(.system(size: 13)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                        }
                    }
                    PageSection(title: String(localized: "Instructions")) {
                        Text(starter.instructions)
                            .font(.system(size: 15))
                            .foregroundStyle(Palette.foreground)
                            .textSelection(.enabled)
                            .padding(16)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(16)
            }
            .background(Palette.background)
            .safeAreaInset(edge: .bottom) {
                Button(action: act) {
                    if busy { ProgressView() } else { Text(have == nil ? String(localized: "Add") : String(localized: "Open chat")) }
                }
                .buttonStyle(PrimaryButton())
                .disabled(busy)
                .padding(16)
                .background(Palette.background)
            }
            .navigationTitle(starter.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
        }
    }

    func note(_ symbol: Glyph, _ text: String) -> some View {
        Label(text, glyph: symbol, size: 18)
            .font(.system(size: 15))
            .foregroundStyle(Palette.mutedText)
    }
}

extension Starter: @retroactive Identifiable {}
