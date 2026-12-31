import OrbKit
import SwiftUI

/// The face of a group chat: up to three of its bots in a cluster, or the people's sign when it has none.
struct ClusterFace: View {
    let bots: [GroupBot]
    let size: CGFloat

    /// Each face's share of the size, and where its top left corner sits.
    private var places: (share: CGFloat, at: [CGPoint]) {
        switch bots.count {
        case 1: (0.8, [CGPoint(x: 0.1, y: 0.1)])
        case 2: (0.68, [CGPoint(x: 0, y: 0), CGPoint(x: 0.32, y: 0.32)])
        default: (0.58, [CGPoint(x: 0, y: 0), CGPoint(x: 0.42, y: 0), CGPoint(x: 0.21, y: 0.42)])
        }
    }

    var body: some View {
        if bots.isEmpty {
            Glyph.users.image(size * 0.46)
                .foregroundStyle(Palette.foreground)
                .frame(width: size, height: size)
                .background(Palette.muted, in: Circle())
        } else {
            let places = places
            ZStack(alignment: .topLeading) {
                ForEach(Array(zip(bots, places.at).enumerated()), id: \.offset) { _, pair in
                    BotAvatar(id: pair.0.id, name: pair.0.name, avatar: pair.0.avatar, color: pair.0.color, size: size * places.share)
                        .offset(x: pair.1.x * size, y: pair.1.y * size)
                }
            }
            .frame(width: size, height: size, alignment: .topLeading)
            .accessibilityHidden(true)
        }
    }
}

/// Makes a group chat, or changes one the person made: its name, the bots that answer in it, the people who write in
/// it, and which of the person's connections the bots may use while others are there.
struct GroupForm: View {
    let store: ChatStore
    let api: Api
    let me: Person
    let people: [PersonInfo]
    /// The chat being changed, as it is now; none for a new one.
    let chat: Chat?
    /// A chat was made.
    let done: (Chat) -> Void

    @State private var title = ""
    @State private var bots: Set<String> = []
    @State private var members: Set<String> = []
    @State private var open: Set<String> = []
    @State private var connections: [OrbKit.Connection]?
    /// A chat that was made while opening its connections failed: saving again finishes it and makes no other.
    @State private var made: Chat?
    @State private var read = false
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    private var group: GroupInfo? { chat?.group }
    /// Only the person who made the chat changes who is in it.
    private var mine: Bool { group.map { $0.owner.id == me.id } ?? true }

    var body: some View {
        Page(title: chat == nil ? String(localized: "New group chat") : String(localized: "Group settings")) {
            PageSection(title: String(localized: "Name")) {
                TextRow(title: String(localized: "E.g. Product team"), text: $title).disabled(!mine)
            }
            PageSection(title: String(localized: "Bots"),
                        footer: String(localized: "The bots that answer. Each works with its own model and its own guidelines; pick one in a message with @Name. While you are the only person in the chat, they use their own tools, memory and accounts and work side by side; once someone else is in it, they use only the connections you open below.")) {
                rows(choices) { bot in
                    PickRow(name: bot.name, locked: !mine, isOn: member(bot.id, $bots)) {
                        BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32)
                    }
                }
            }
            peopleSection
            if mine, !members.isEmpty { connectionSection }
            if let problem { ProblemLine(text: problem, comes: true) }
            if mine {
                Button { save() } label: {
                    if busy { ProgressView().tint(Palette.onPrimary) } else { Text(chat == nil ? "Create" : "Save") }
                }
                .buttonStyle(PrimaryButton())
                .disabled(busy)
            } else {
                SettingsNote(text: String(localized: "Only the person who started the chat changes its members."))
            }
        }
        // The name is typed at the top and the button is at the foot, under the keyboard.
        .scrollDismissesKeyboard(.immediately)
        .onAppear(perform: fill)
        .task {
            guard mine else { return }
            do { connections = try await api.connections().connections } catch { problem = error.localizedDescription }
        }
    }

    @ViewBuilder private var peopleSection: some View {
        let others = people.filter { $0.id != me.id && $0.guest != true }.map { Person(id: $0.id, name: $0.name) }
        // Those in the chat already who are no longer on the server's list are still shown, to be taken out.
        let shown = mine ? others + (group?.people ?? []).filter { p in !others.contains { $0.id == p.id } } : [group?.owner].compactMap { $0 } + (group?.people ?? [])
        PageSection(title: String(localized: "People"),
                    footer: shown.isEmpty
                        ? String(localized: "There is no one else on the server; people can be added under Settings > People. You can also make a group with bots on your own.")
                        : String(localized: "They see the chat and write in it; they cannot add or remove bots.")) {
            rows(shown) { p in
                PickRow(name: p.name, detail: p.id == group?.owner.id ? String(localized: "owner") : nil, locked: !mine,
                        isOn: p.id == group?.owner.id ? .constant(true) : member(p.id, $members)) {
                    Glyph.userRound.image(18).foregroundStyle(Palette.mutedText).frame(width: 32, height: 32).background(Palette.muted, in: Circle())
                }
            }
        }
    }

    @ViewBuilder private var connectionSection: some View {
        if let connections {
            let usable = connections.filter { c in
                open.contains(c.id) || (c.status == .connected && (c.allBots || !bots.isDisjoint(with: c.bots ?? [])))
            }
            let unused = connections.filter { c in c.status == .connected && !usable.contains { $0.id == c.id } }
            PageSection(title: String(localized: "Connections"),
                        footer: connections.isEmpty
                            ? String(localized: "You have no connected accounts. Add one in Settings > Connections.")
                            : String(localized: "Accounts of yours the bots may use while others are in the chat. Everyone in the chat can ask a bot for what an open account holds; a step that would change something in it waits for your approval in the chat first.")) {
                rows(usable) { c in
                    PickRow(name: c.name, isOn: member(c.id, $open)) { ServiceLogo(id: c.catalog, name: c.name, size: 32) }
                }
            }
            if !unused.isEmpty {
                SettingsNote(text: String(localized: "None of the chosen bots may use: \(unused.map(\.name).joined(separator: ", ")). You can change that in Settings > Connections."))
            }
        } else {
            ProgressView().frame(maxWidth: .infinity)
        }
    }

    /// The bots to choose from: the person's own list, and those in the chat that they no longer see on it.
    private var choices: [GroupBot] {
        let there = group?.bots ?? []
        guard mine else { return there }
        let own = store.inOrder(store.bots.filter { $0.archived != true }).map { GroupBot(id: $0.id, name: $0.name, avatar: $0.avatar, color: $0.color) }
        return own + there.filter { b in !own.contains { $0.id == b.id } }
    }

    private func rows<T, Row: View>(_ list: [T], @ViewBuilder row: @escaping (T) -> Row) -> some View {
        ForEach(Array(list.enumerated()), id: \.offset) { i, item in
            if i > 0 { RowDivider() }
            row(item)
        }
    }

    private func member(_ id: String, _ set: Binding<Set<String>>) -> Binding<Bool> {
        Binding { set.wrappedValue.contains(id) } set: { if $0 { set.wrappedValue.insert(id) } else { set.wrappedValue.remove(id) } }
    }

    private func fill() {
        guard !read else { return }
        read = true
        title = chat?.title ?? ""
        bots = Set(group?.bots.map(\.id) ?? choices.prefix(1).map(\.id))
        members = Set(group?.people.map(\.id) ?? [])
        open = Set(group?.connections?.map(\.id) ?? [])
    }

    private func save() {
        let name = title.trimmingCharacters(in: .whitespacesAndNewlines)
        // Kept in the order they are listed in, as that is the order the chat names them in.
        let bots = choices.map(\.id).filter(self.bots.contains)
        if name.isEmpty { return problem = String(localized: "Give the chat a name.") }
        if bots.isEmpty { return problem = String(localized: "Pick at least one bot.") }
        let people = Array(members).sorted()
        // Alone in the chat, the bots use their own accounts, so none is opened to anyone.
        let open = people.isEmpty ? [] : (connections ?? []).map(\.id).filter(self.open.contains)
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                if let chat = made ?? chat {
                    let saved = try await change(chat, name: name, SetGroupMembers(bots: bots, people: people), open: open)
                    if made != nil { done(saved) } else { dismiss() }
                } else {
                    var new = try await api.createGroupChat(CreateGroupChat(title: name, bots: bots, people: people))
                    made = new
                    store.putChat(new)
                    if !open.isEmpty { new = try await api.setGroupConnections(chat: new.id, open) }
                    store.putChat(new)
                    done(new)
                }
            } catch { problem = error.localizedDescription }
        }
    }

    private func change(_ chat: Chat, name: String, _ set: SetGroupMembers, open: [String]) async throws -> Chat {
        var now = chat
        let was = (chat.group?.connections ?? []).map(\.id)
        let kept = was.filter(open.contains)
        // An account that is closed is closed before anyone new comes in, so they never reach it.
        if connections != nil, kept != was { now = try await api.setGroupConnections(chat: chat.id, kept) }
        now = try await api.setGroupMembers(chat: chat.id, set)
        if name != chat.title { now = try await api.editChat(chat.id, EditChat(title: name)) }
        if connections != nil, Set(open) != Set(kept) { now = try await api.setGroupConnections(chat: chat.id, open) }
        store.putChat(now)
        return now
    }
}

/// Who is in a group chat and what its bots may use, with what can be done to it.
struct GroupPanel: View {
    let chat: Chat
    let api: Api
    let me: Person
    let edit: () -> Void
    /// The chat is gone from the person's list.
    let left: () -> Void
    @State private var asking: Ask?
    @State private var problem: String?

    var body: some View {
        Page(title: chat.title) {
            if let group = chat.group {
                let mine = group.owner.id == me.id
                VStack(spacing: 10) {
                    ClusterFace(bots: group.bots, size: 80)
                    Text(count(group)).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                }
                .frame(maxWidth: .infinity)
                PageSection(title: String(localized: "People")) {
                    PageRow(label: group.owner.name, value: String(localized: "owner"), symbol: .userRound)
                    ForEach(group.people, id: \.id) { p in
                        RowDivider()
                        PageRow(label: p.name, symbol: .userRound)
                    }
                }
                PageSection(title: String(localized: "Bots"),
                            footer: String(localized: "Write @Name and that bot answers, @everyone and every bot does. Name no one and only the bots with something to say answer; bots can ask each other with @Name too.")) {
                    ForEach(Array(group.bots.enumerated()), id: \.element.id) { i, bot in
                        if i > 0 { RowDivider() }
                        HStack(spacing: 12) {
                            BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32)
                            Text(bot.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 16)
                        .frame(minHeight: 52)
                    }
                }
                if let connections = group.connections, !connections.isEmpty {
                    PageSection(title: String(localized: "Connections")) {
                        ForEach(Array(connections.enumerated()), id: \.element.id) { i, c in
                            if i > 0 { RowDivider() }
                            HStack(spacing: 12) {
                                ServiceLogo(id: c.catalog, name: c.name, size: 32)
                                Text(c.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 16)
                            .frame(minHeight: 52)
                        }
                    }
                }
                if let problem { ProblemLine(text: problem, comes: true) }
                PageSection {
                    if mine {
                        PageRow(label: String(localized: "Start over"), symbol: .history) {
                            asking = Ask(title: String(localized: "Start this chat over?"),
                                         words: String(localized: "The bots no longer read what was said before this point and begin like a new meeting. The messages stay here."),
                                         yes: String(localized: "Start over")) { try await api.startOver(chat: chat.id) }
                        }
                        RowDivider()
                        PageRow(label: String(localized: "Group settings"), symbol: .settings2, action: edit)
                        RowDivider()
                        PageRow(label: String(localized: "Delete the chat"), symbol: .trash, destructive: true) { ask(GroupAsks.delete(chat: chat, api: api)) }
                    } else {
                        PageRow(label: String(localized: "Leave the chat"), symbol: .logOut, destructive: true) { ask(GroupAsks.leave(chat: chat, api: api)) }
                    }
                }
            }
        }
        .asks($asking) { problem = $0 }
    }

    /// Asks, and goes back to the list once the chat is gone.
    private func ask(_ ask: Ask) {
        asking = Ask(title: ask.title, words: ask.words, yes: ask.yes) {
            try await ask.work()
            left()
        }
    }

    private func count(_ group: GroupInfo) -> String {
        String(localized: "\(group.people.count + 1) people") + ", " + String(localized: "\(group.bots.count) bots")
    }
}
