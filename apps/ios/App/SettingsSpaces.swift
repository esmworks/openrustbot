import OrbKit
import SwiftUI

/// The team spaces that open bots to people, the folders that tidy the person's own list, and the bots put away.
struct SpaceSettings: View {
    let store: ChatStore
    let api: Api
    let me: Person?
    let people: [PersonInfo]
    @State private var asking: Ask?
    @State private var naming: NameAsk?
    @State private var problem: String?
    @State private var said: String?

    private var sides: ListSides {
        ListSides(bots: store.bots, groups: store.groups, groupChats: store.groupChats, people: people, me: me?.id)
    }

    private func name(_ id: String) -> String { people.first { $0.id == id }?.name ?? String(localized: "Someone") }

    var body: some View {
        let sides = sides
        let spaces = store.groups.filter { $0.kind != nil }
        Group {
            if let said { SettingsNote(text: said) }
            if let problem { ProblemLine(text: problem, comes: true) }
            SettingsNote(text: String(localized: "The bots in a team space are open to the people in it: they can talk with them. Folders only tidy your Private and share nothing with anyone."))
            if spaces.isEmpty {
                PageSection(title: String(localized: "Team spaces")) {
                    PageRow(label: sides.manages ? String(localized: "No team space yet. Add one to open bots to the people of this server.") : String(localized: "No team space you can see."))
                }
            }
            ForEach(spaces, id: \.id) { space($0, sides) }
            if sides.manages {
                PageSection(footer: String(localized: "A team space opens its bots to the people in it. You choose who sees it and who is in it.")) {
                    PageRow(label: String(localized: "Add team space"), symbol: .plus) {
                        naming = NameAsk(title: String(localized: "New team space")) { store.putGroup(try await api.newGroup($0, kind: .closed)) }
                    }
                }
            }
            folders
            archived(sides)
        }
        .asks($asking, failed: failed)
        .names($naming, failed: failed)
    }

    private func failed(_ why: String?) {
        problem = why
        if why != nil { said = nil }
    }

    // MARK: A space

    @ViewBuilder private func space(_ space: OrbKit.Group, _ sides: ListSides) -> some View {
        let members = space.members ?? [], inside = sides.isIn(space), asked = space.requests ?? []
        PageSection(title: space.name, footer: sides.manages ? kindHint(space.kind) : nil) {
            if sides.manages {
                PageRow(label: String(localized: "Name"), value: space.name) {
                    naming = NameAsk(title: String(localized: "Rename team space"), was: space.name) {
                        store.putGroup(try await api.editGroup(space.id, EditGroup(name: $0)))
                    }
                }
                RowDivider()
                MenuRow(label: String(localized: "Who sees it"), value: kindName(space.kind)) {
                    ForEach([SpaceKind.open, .closed, .secret], id: \.self.words) { kind in
                        MenuChoice(title: kindName(kind), picked: space.kind == kind) { edit(space, EditGroup(kind: kind)) }
                    }
                }
                RowDivider()
                MenuRow(label: String(localized: "Members may"), value: space.membersEdit == true ? String(localized: "Talk and change") : String(localized: "Talk")) {
                    MenuChoice(title: String(localized: "Talk"), picked: space.membersEdit != true) { edit(space, EditGroup(membersEdit: false)) }
                    MenuChoice(title: String(localized: "Talk and change"), picked: space.membersEdit == true) { edit(space, EditGroup(membersEdit: true)) }
                }
                RowDivider()
                ForEach(asked, id: \.self) { person in
                    request(space, person)
                    RowDivider()
                }
                if members.isEmpty { PageRow(label: String(localized: "Nobody yet.")) }
                ForEach(Array(members.enumerated()), id: \.element) { i, person in
                    if i > 0 { RowDivider() }
                    member(space, person)
                }
                let others = people.filter { p in p.guest != true && !members.contains(p.id) && !asked.contains(p.id) }
                if !others.isEmpty {
                    RowDivider()
                    MenuRow(label: String(localized: "Add someone"), value: "") {
                        ForEach(others, id: \.id) { p in Button(p.name) { setMembers(space, members + [p.id]) } }
                    }
                }
                RowDivider()
            } else {
                PageRow(label: kindName(space.kind), value: String(localized: "\(members.count) people"))
                RowDivider()
            }
            if inside {
                PageRow(label: String(localized: "Leave"), symbol: .logOut, destructive: true) { asking = GroupAsks.leave(space, api: api) }
            } else if let me, asked.contains(me.id), !sides.manages {
                PageRow(label: String(localized: "Request sent"), detail: String(localized: "Take back request")) {
                    attempt(failed) { try await api.leaveSpace(space.id) }
                }
            } else {
                PageRow(label: space.kind == .open || sides.manages ? String(localized: "Join") : String(localized: "Ask to join"), symbol: .plus) { join(space) }
            }
            if sides.manages {
                RowDivider()
                PageRow(label: String(localized: "Delete team space"), symbol: .trash, destructive: true) { asking = GroupAsks.delete(space, api: api) }
            }
        }
    }

    private func member(_ space: OrbKit.Group, _ person: String) -> some View {
        HStack(spacing: 12) {
            Glyph.userRound.image(18).foregroundStyle(Palette.mutedText)
            Text(name(person)).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
            Spacer(minLength: 0)
            Button { setMembers(space, (space.members ?? []).filter { $0 != person }) } label: {
                Glyph.x.image(18).foregroundStyle(Palette.mutedText).frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("Take \(name(person)) out of the space"))
        }
        .padding(.leading, 16)
        .padding(.trailing, 4)
        .frame(minHeight: 48)
    }

    private func request(_ space: OrbKit.Group, _ person: String) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(name(person)) asks to join").font(.system(size: 17)).foregroundStyle(Palette.foreground)
            HStack(spacing: 8) {
                Button("Decline") { answer(space, person, false) }.buttonStyle(SoftButton())
                Button("Let in") { answer(space, person, true) }.buttonStyle(SoftButton())
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func edit(_ space: OrbKit.Group, _ change: EditGroup) {
        attempt(failed) { store.putGroup(try await api.editGroup(space.id, change)) }
    }

    private func setMembers(_ space: OrbKit.Group, _ people: [String]) {
        attempt(failed) { store.putGroup(try await api.setSpaceMembers(space.id, people)) }
    }

    private func answer(_ space: OrbKit.Group, _ person: String, _ allow: Bool) {
        attempt(failed) { try await api.answerSpaceRequest(space.id, person: person, allow: allow) }
    }

    private func join(_ space: OrbKit.Group) {
        attempt(failed) {
            switch try await api.joinSpace(space.id) {
            case .joined: said = String(localized: "You joined the space; its bots show under Team.")
            default: said = String(localized: "Your request went to those who look after the server. Once they let you in, the space's bots show under Team.")
            }
        }
    }

    private func kindName(_ kind: SpaceKind?) -> String {
        switch kind {
        // Keys of their own: "Open" and "Secret" are other words elsewhere in the app, which many languages tell apart.
        case .open: String(localized: "space.open", defaultValue: "Open")
        case .closed: String(localized: "Closed")
        case .secret: String(localized: "space.secret", defaultValue: "Secret")
        default: "—"
        }
    }

    private func kindHint(_ kind: SpaceKind?) -> String? {
        switch kind {
        case .open: String(localized: "Everyone sees the space and can join it.")
        case .closed: String(localized: "Everyone sees the space; joining takes a request.")
        case .secret: String(localized: "Only the people in it see the space.")
        default: nil
        }
    }

    // MARK: Folders and the archive

    private var folders: some View {
        let list = store.groups.filter { $0.kind == nil }
        return PageSection(title: String(localized: "Folders")) {
            ForEach(list, id: \.id) { g in
                Menu {
                    Button("Rename", glyph: .pencil) {
                        naming = NameAsk(title: String(localized: "Rename group"), was: g.name) { store.putGroup(try await api.editGroup(g.id, EditGroup(name: $0))) }
                    }
                    Button("Delete", glyph: .trash, role: .destructive) { asking = GroupAsks.delete(g, api: api) }
                } label: {
                    PageRow(label: g.name, value: String(localized: "\(store.bots.filter { $0.group == g.id && $0.archived != true }.count) bots"), symbol: .folder)
                }
                RowDivider()
            }
            PageRow(label: String(localized: "New folder"), symbol: .plus) {
                naming = NameAsk(title: String(localized: "New folder")) { store.putGroup(try await api.newGroup($0)) }
            }
        }
    }

    private func archived(_ sides: ListSides) -> some View {
        let bots = store.bots.filter { $0.archived == true && sides.isMine($0) }
        return PageSection(title: String(localized: "Archived bots")) {
            if bots.isEmpty { PageRow(label: String(localized: "No archived bots. A bot archived from the sidebar waits here.")) }
            ForEach(Array(bots.enumerated()), id: \.element.id) { i, bot in
                if i > 0 { RowDivider() }
                HStack(spacing: 12) {
                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 32)
                    Text(bot.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                    Spacer(minLength: 0)
                    Menu {
                        Button("Restore", glyph: .history) {
                            attempt(failed) { store.putBot(try await api.updateBot(bot.id, UpdateBot(archived: false))) }
                        }
                        Button("Delete for good", glyph: .trash, role: .destructive) { asking = delete(bot) }
                    } label: { Glyph.ellipsis.image(20).foregroundStyle(Palette.mutedText).frame(width: 44, height: 44) }
                        .accessibilityLabel(Text(bot.name))
                }
                .padding(.leading, 16)
                .padding(.trailing, 4)
                .frame(minHeight: 52)
            }
        }
    }

    private func delete(_ bot: Bot) -> Ask {
        Ask(title: String(localized: "Delete bot for good"),
            words: String(localized: "Delete “\(bot.name)” for good? Its chats, routines, notes and files go with it, and so do the chats people you shared it with had with it. This cannot be undone."),
            yes: String(localized: "Delete for good")) { try await api.deleteBot(bot.id) }
    }
}

private extension SpaceKind {
    /// What tells the kinds apart in a list.
    var words: String {
        switch self {
        case .open: "open"
        case .closed: "closed"
        case .secret: "secret"
        case .unknown(let s): s
        }
    }
}
