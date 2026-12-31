import OrbKit
import SwiftUI

/// What the list's bots, folders and spaces offer on a long press, and what the plus button makes: the desktop's
/// menus, under the same names.
extension BotList {
    var sides: ListSides {
        ListSides(bots: store.bots, groups: store.groups, groupChats: store.groupChats, people: people, me: me?.id)
    }

    /// The side the list shows; none when it shows everything, as with only one side to show or while searching.
    var shownSide: ListSide? {
        guard query.isEmpty, !onlyUnread, let me, sides.twoSided else { return nil }
        return teamPeople.split(separator: ",").contains { $0 == me.id } ? .team : .me
    }

    /// Shows `side`, and keeps the choice for this person on this phone.
    func show(side: ListSide) {
        guard let me else { return }
        var kept = teamPeople.split(separator: ",").map(String.init).filter { $0 != me.id }
        if side == .team { kept.append(me.id) }
        teamPeople = kept.joined(separator: ",")
    }

    func isUnread(_ bot: Bot) -> Bool { listedChats(store, bot: bot.id).contains { store.unread.contains($0.id) } }

    /// The bots that asked something and wait for the person's answer, by id.
    var waitingBots: Set<String> {
        let asked = Set(store.cards.values.filter { $0.state == .pending && store.othersToAnswer($0) == nil }.map(\.chat))
        return Set(store.chats.filter { asked.contains($0.id) && $0.group == nil }.map(\.bot))
    }

    /// Whether something on `side` waits: unread, or a bot waiting for an answer.
    func news(on side: ListSide) -> Bool {
        let sides = sides, waiting = waitingBots
        return store.bots.contains { $0.archived != true && sides.side(of: $0) == side && (isUnread($0) || waiting.contains($0.id)) }
            || store.groupChats.contains { sides.side(of: $0) == side && store.unread.contains($0.id) }
    }

    /// The switch over the list between the person's own bots and the team's; a dot marks the other side when
    /// something waits there.
    @ViewBuilder var sideSwitch: some View {
        if let shown = shownSide {
            HStack(spacing: 2) {
                ForEach([ListSide.me, .team], id: \.self) { side in
                    Button { show(side: side) } label: {
                        HStack(spacing: 6) {
                            (side == .me ? Glyph.userRound : .users).image(16)
                            Text(side == .me ? "Me" : "Team").font(.system(size: 15, weight: .medium))
                            if side != shown, news(on: side) {
                                Circle().fill(Palette.unread).frame(width: 8, height: 8).accessibilityLabel(Text("New messages"))
                            }
                        }
                        .foregroundStyle(side == shown ? Palette.foreground : Palette.mutedText)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(side == shown ? Palette.muted : .clear, in: RoundedRectangle(cornerRadius: 10))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(side == shown ? .isSelected : [])
                }
            }
            .padding(2)
            .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal, 8)
            .padding(.bottom, 4)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Which bots the list shows"))
        }
    }

    // MARK: The plus button

    /// A bot, a group chat with several bots, a folder to keep bots in, or for the owner and the admins a team space.
    var plus: some View {
        Menu {
            if !isGuest {
                Button("New bot", glyph: .plus) { show(.editBot(nil)) }
                Button("New group chat", glyph: .users) { show(.groupForm(nil)) }
                    .disabled(!store.bots.contains { $0.archived != true })
                Button("New folder", glyph: .folder) { newFolder(for: nil) }
                if sides.manages {
                    Button("New team space", glyph: .users) { newSpace() }
                }
                Divider()
            }
            Toggle(isOn: $onlyUnread) { Label("Show only unread", glyph: .circleDot) }
            Button("Mark all as read", glyph: .mailOpen) { read(store.bots.filter { $0.archived != true }) }
                .disabled(!store.bots.contains { $0.archived != true && isUnread($0) })
        } label: {
            Glyph.plus.image(22)
                .foregroundStyle(Palette.foreground)
                .frame(width: 44, height: 44)
                .background(Palette.muted, in: Circle())
                .contentShape(Circle())
        }
        .accessibilityLabel(Text("New"))
    }

    func newFolder(for bot: Bot?) {
        naming = NameAsk(title: String(localized: "New folder")) { name in
            let made = try await api.newGroup(name)
            store.putGroup(made)
            if let bot { store.putBot(try await api.updateBot(bot.id, UpdateBot(group: made.id))) }
        }
    }

    func newSpace() {
        naming = NameAsk(title: String(localized: "New team space")) { name in
            store.putGroup(try await api.newGroup(name, kind: .closed))
            show(side: .team)
        }
    }

    // MARK: A bot

    func read(_ bots: [Bot]) {
        let chats = bots.flatMap { store.chats(of: $0.id) }.filter { store.unread.contains($0.id) }
        store.markRead(chats.map(\.id))
        // The person's other devices take them as read too, up to the last word each had.
        let at = chats.compactMap { c in store.latest[c.id].map { (c.id, $0.createdAt) } }
        Task { for (chat, time) in at { try? await api.readChat(chat, at: time) } }
    }

    /// The bot's main chat shows as unread until it is opened again.
    func unread(_ bot: Bot) {
        let chats = listedChats(store, bot: bot.id)
        if let chat = chats.first(where: { $0.routine == nil && $0.task == nil }) ?? chats.first { store.showAsNew(chat.id) }
    }

    func change(_ bot: Bot, _ change: UpdateBot) {
        attempt({ failed = $0 }) { store.putBot(try await api.updateBot(bot.id, change)) }
    }

    /// Moves the bot to a folder or space, or to the person's own; a move that opens it to people or closes it to
    /// them is asked about first.
    func move(_ bot: Bot, to section: String) {
        // An empty id takes the bot out of its folder.
        let work: @MainActor () async throws -> Void = {
            store.putBot(try await api.updateBot(bot.id, UpdateBot(group: section == ListSides.own ? "" : section)))
        }
        let words: String
        switch sides.crossing(bot, to: section) {
        case .into(let space, let others): words = String(localized: "In \(space.name), \(others) more people can talk with this bot. Move it?")
        case .out(let space, let others): words = String(localized: "Out of \(space.name), \(others) people can no longer talk with this bot. Move it?")
        case nil: return attempt({ failed = $0 }, work)
        }
        asking = Ask(title: String(localized: "Move the bot"), words: words, yes: String(localized: "Move"), destroys: false, work: work)
    }

    /// Where the bot may go: the person's own list and folders for their own bot, and the spaces they may put it in.
    @ViewBuilder func placesMenu(_ bot: Bot) -> some View {
        let sides = sides
        let here = sides.section(of: bot)
        let mine = sides.isMine(bot)
        let open = store.groups.filter { sides.mayMove(bot, to: $0.id) }
        if bot.assistant != true, mine || !open.isEmpty {
            Menu(String(localized: "Move to"), glyph: .folder) {
                if mine { MenuChoice(title: String(localized: "Private"), picked: here == ListSides.own) { move(bot, to: ListSides.own) } }
                ForEach(open, id: \.id) { g in
                    Button { move(bot, to: g.id) } label: { Label(g.name, glyph: here == g.id ? .check : g.kind == nil ? .folder : .users) }
                        .disabled(here == g.id)
                }
                if mine {
                    Divider()
                    Button("New folder…", glyph: .plus) { newFolder(for: bot) }
                }
            }
        }
    }

    /// The bots shown beside `bot` in its section, in order: what moving it up or down goes past.
    func neighbours(_ bot: Bot) -> [Bot] {
        let sides = sides, here = sides.section(of: bot)
        return store.inOrder(store.bots.filter { b in
            b.archived != true && store.isPinned(b.id) == store.isPinned(bot.id) && (store.isPinned(bot.id) || sides.section(of: b) == here)
        })
    }

    /// Swaps the bot with the one before or after it, and numbers the section as it then stands.
    func shift(_ bot: Bot, by: Int) {
        var order = neighbours(bot)
        guard let at = order.firstIndex(where: { $0.id == bot.id }), order.indices.contains(at + by) else { return }
        order.swapAt(at, at + by)
        let places = order.enumerated().map { BotPlace(bot: $0.element.id, pinned: store.isPinned($0.element.id), position: Int64($0.offset)) }
        attempt({ failed = $0 }) { _ = try await api.setPlaces(places) }
    }

    /// The rest of a bot's menu, as the desktop's: where it is kept, its chats, a pause and the archive.
    @ViewBuilder func moreMenu(_ bot: Bot) -> some View {
        let mine = sides.isMine(bot)
        placesMenu(bot)
        let order = neighbours(bot)
        if order.count > 1, bot.assistant != true {
            Button("Move up", glyph: .chevronUp) { shift(bot, by: -1) }.disabled(order.first?.id == bot.id)
            Button("Move down", glyph: .chevronDown) { shift(bot, by: 1) }.disabled(order.last?.id == bot.id)
        }
        Divider()
        Button("New chat", glyph: .squarePen) {
            attempt({ failed = $0 }) { openChat(try await api.newChat(bot: bot.id).id) }
        }
        if isUnread(bot) {
            Button("Mark as read", glyph: .mailOpen) { read([bot]) }
        } else {
            Button("Mark as unread", glyph: .circleDot) { unread(bot) }
        }
        if mine {
            Button("Rename bot", glyph: .pencil) {
                naming = NameAsk(title: String(localized: "Rename bot"), was: bot.name) { name in
                    store.putBot(try await api.updateBot(bot.id, UpdateBot(name: name)))
                }
            }
            if bot.paused == true {
                Button("Resume", glyph: .play) { change(bot, UpdateBot(paused: false)) }
            } else {
                Button("Pause", glyph: .pause) { change(bot, UpdateBot(paused: true)) }
            }
        }
    }

    /// What a bot's menu ends with, as it takes something away.
    @ViewBuilder func lastMenu(_ bot: Bot) -> some View {
        Divider()
        Button("Delete other chats…", glyph: .trash, role: .destructive) {
            asking = Ask(title: String(localized: "Delete other chats"),
                         words: String(localized: "Delete all of \(bot.name)'s chats except the main one, with their files? This cannot be undone."),
                         yes: String(localized: "Delete")) { _ = try await api.deleteOtherChats(bot: bot.id) }
        }
        if sides.isMine(bot), bot.assistant != true {
            Button("Archive", glyph: .archive, role: .destructive) { change(bot, UpdateBot(archived: true)) }
        }
    }

    // MARK: A folder or a space

    @ViewBuilder func groupMenu(_ group: OrbKit.Group) -> some View {
        let sides = sides
        let bots = store.bots.filter { $0.archived != true && $0.group == group.id }
        Button("Mark the group's chats as read", glyph: .mailOpen) { read(bots) }
            .disabled(!bots.contains { isUnread($0) })
        if group.kind != nil {
            if !sides.candidates(for: group.id).isEmpty {
                Button("Add bots", glyph: .plus) { picking = Picking(id: group.id) }
            }
            if sides.manages {
                Button("Rename", glyph: .pencil) { rename(group, String(localized: "Rename team space")) }
                Button("Space settings", glyph: .settings2) { show(.settingsSection(.groups)) }
            }
            if sides.isIn(group) {
                Divider()
                Button("Leave", glyph: .logOut) { asking = GroupAsks.leave(group, api: api) }
            }
            if sides.manages {
                Divider()
                Button("Delete", glyph: .trash, role: .destructive) { asking = GroupAsks.delete(group, api: api) }
            }
        } else {
            Button("Rename", glyph: .pencil) { rename(group, String(localized: "Rename group")) }
            if sides.manages {
                Button("Make it a team space", glyph: .users) { asking = convert(group) }
            }
            Button("Move up", glyph: .chevronUp) { shift(group, by: -1) }.disabled(sides.swap(group.id, by: -1).isEmpty)
            Button("Move down", glyph: .chevronDown) { shift(group, by: 1) }.disabled(sides.swap(group.id, by: 1).isEmpty)
            Divider()
            Button("Delete", glyph: .trash, role: .destructive) { asking = GroupAsks.delete(group, api: api) }
        }
    }

    /// What an empty folder or space shows in place of bots: a way to put one there.
    @ViewBuilder func emptyGroup(_ group: OrbKit.Group, _ sides: ListSides) -> some View {
        if group.kind != nil, !sides.candidates(for: group.id).isEmpty {
            Button { picking = Picking(id: group.id) } label: {
                Label("Add bots", glyph: .plus, size: 18)
                    .font(.system(size: 16))
                    .foregroundStyle(Palette.mutedText)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .padding(.horizontal, 12)
                    .contentShape(Rectangle())
            }
            .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 12)))
        } else {
            Text("Empty").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                .padding(.horizontal, 12)
        }
    }

    /// What a group chat's row offers: its members, and a way out of it.
    @ViewBuilder func groupChatMenu(_ chat: Chat) -> some View {
        if store.unread.contains(chat.id) {
            Button("Mark as read", glyph: .mailOpen) {
                store.markRead([chat.id])
                if let at = store.latest[chat.id]?.createdAt { Task { try? await api.readChat(chat.id, at: at) } }
            }
        } else {
            Button("Mark as unread", glyph: .circleDot) { store.showAsNew(chat.id) }
        }
        Button("Group settings", glyph: .settings2) { show(.groupForm(chat.id)) }
        Divider()
        if chat.group?.owner.id == me?.id {
            Button("Delete the chat", glyph: .trash, role: .destructive) { asking = GroupAsks.delete(chat: chat, api: api) }
        } else {
            Button("Leave the chat", glyph: .logOut, role: .destructive) { asking = GroupAsks.leave(chat: chat, api: api) }
        }
    }

    func rename(_ group: OrbKit.Group, _ title: String) {
        naming = NameAsk(title: title, was: group.name) { name in
            store.putGroup(try await api.editGroup(group.id, EditGroup(name: name)))
        }
    }

    func shift(_ group: OrbKit.Group, by: Int) {
        let changes = sides.swap(group.id, by: by)
        attempt({ failed = $0 }) {
            for c in changes { store.putGroup(try await api.editGroup(c.id, EditGroup(position: c.position))) }
        }
    }

    /// Makes a folder a secret space with the person in it, so only they and the server's other managers see its bots
    /// until people are added.
    func convert(_ folder: OrbKit.Group) -> Ask {
        // Archived bots go too, so they are counted.
        let count = store.bots.filter { $0.group == folder.id }.count
        let words = String(localized: "\(folder.name) becomes a secret team space with you in it, and its \(count) bots go with it, chats and all.")
            + " " + String(localized: "Until you add people in Settings › Spaces and folders, only you and the server's other owner and admins see it.")
        return Ask(title: String(localized: "Make it a team space"), words: words, yes: String(localized: "Make team space"), destroys: false) {
            store.putGroup(try await api.editGroup(folder.id, EditGroup(kind: .secret)))
            show(side: .team)
        }
    }
}

/// What is asked before a folder or a space goes or is left, from the list and from the settings alike.
@MainActor enum GroupAsks {
    static func delete(_ group: OrbKit.Group, api: Api) -> Ask {
        let space = group.kind != nil
        return Ask(title: space ? String(localized: "Delete team space") : String(localized: "Delete folder"),
                   words: space
                       ? String(localized: "Delete the team space “\(group.name)”? Its bots go back to their owners' Private, and its members can no longer talk with them.")
                       : String(localized: "Delete the folder “\(group.name)”? The bots in it go back to Private."),
                   yes: String(localized: "Delete")) { try await api.deleteGroup(group.id) }
    }

    /// The chat is gone for everyone in it.
    static func delete(chat: Chat, api: Api) -> Ask {
        Ask(title: String(localized: "Delete the group chat"),
            words: String(localized: "Delete the chat and all its messages for everyone? This cannot be undone."),
            yes: String(localized: "Delete")) { try await api.deleteChat(chat.id) }
    }

    /// The server takes a member's deleting as leaving.
    static func leave(chat: Chat, api: Api) -> Ask {
        Ask(title: String(localized: "Leave the chat"),
            words: String(localized: "If you leave this group chat you can no longer see it. The owner can add you again."),
            yes: String(localized: "Leave")) { try await api.deleteChat(chat.id) }
    }

    static func leave(_ space: OrbKit.Group, api: Api) -> Ask {
        Ask(title: String(localized: "Leave"),
            words: String(localized: "If you leave \(space.name), you can no longer talk with its bots; your conversations are kept. Leave?"),
            yes: String(localized: "Leave")) { try await api.leaveSpace(space.id) }
    }
}

/// The space the bots are picked for.
struct Picking: Identifiable {
    let id: String
}

/// Chooses which of the person's own bots go in a space, and says who will be able to talk with them.
struct SpacePick: View {
    let store: ChatStore
    let api: Api
    let sides: ListSides
    let space: OrbKit.Group
    @State private var chosen: Set<String> = []
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Add bots to \(space.name)")) {
                let others = (space.members ?? []).filter { $0 != sides.me }.count
                SettingsNote(text: String(localized: "Choose the bots to move here. Your chats with them stay yours; the people in the space start their own.") + " "
                    + (others > 0 ? String(localized: "\(others) more people in \(space.name) will be able to talk with them.")
                        : String(localized: "Nobody else is in the space yet, but the server's owner and admins see its bots; add people from its settings.")))
                let bots = sides.candidates(for: space.id)
                if bots.isEmpty {
                    SettingsNote(text: String(localized: "None of your bots can go here. Only the people in a space put their own bots in it; a bot already in another space moves from its page."))
                } else {
                    PageSection {
                        ForEach(Array(bots.enumerated()), id: \.element.id) { i, bot in
                            if i > 0 { RowDivider() }
                            PickRow(name: bot.name, detail: store.groups.first { $0.id == bot.group }?.name ?? String(localized: "Private"),
                                    isOn: Binding { chosen.contains(bot.id) } set: { if $0 { chosen.insert(bot.id) } else { chosen.remove(bot.id) } }) {
                                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32)
                            }
                        }
                    }
                }
                if let problem { ProblemLine(text: problem) }
                Button(chosen.isEmpty ? String(localized: "Move") : String(localized: "Move \(chosen.count) bots")) { move() }
                    .buttonStyle(PrimaryButton())
                    .disabled(chosen.isEmpty || busy)
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", glyph: .x) { dismiss() } } }
        }
    }

    /// Moves the chosen bots. The page already said who will be able to talk with them, so each is not asked again.
    func move() {
        busy = true
        Task {
            defer { busy = false }
            do {
                for bot in chosen {
                    store.putBot(try await api.updateBot(bot, UpdateBot(group: space.id)))
                    chosen.remove(bot)
                }
                dismiss()
            } catch { problem = error.localizedDescription }
        }
    }
}

/// A row to choose someone or something by: its picture, its name and a switch.
struct PickRow<Lead: View>: View {
    let name: String
    var detail: String?
    var locked = false
    @Binding var isOn: Bool
    @ViewBuilder let lead: Lead

    var body: some View {
        Toggle(isOn: $isOn) {
            HStack(spacing: 12) {
                lead
                VStack(alignment: .leading, spacing: 1) {
                    Text(name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                    if let detail { Text(detail).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(1) }
                }
            }
        }
        .tint(Palette.brand)
        .disabled(locked)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .frame(minHeight: 52)
    }
}
