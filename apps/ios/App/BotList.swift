import OrbKit
import SwiftUI

/// The first screen: the bots as a messenger lists people, each with what was last written, grouped as on the desktop;
/// the person and the server at the foot.
struct BotList: View {
    let store: ChatStore
    let api: Api
    let me: Person?
    let people: [PersonInfo]
    let server: String
    /// The server answered and the list is its own.
    let ready: Bool
    let suggestions: Int
    let problem: String?
    let openBot: (Bot) -> Void
    let openChat: (String) -> Void
    let showSettings: () -> Void
    /// Opens one of the pages beyond the chats: the day, the board, a search of the messages, a new bot.
    let show: (MainView.Route) -> Void
    @State private var searching = false
    @State var query = ""
    @FocusState private var searchFocused: Bool
    @Environment(Phone.self) private var phone
    /// The bots whose answers send no notices, as the server last said.
    @State private var muted: Set<String> = []
    /// The sections folded shut, by group id, kept on the phone across launches.
    @AppStorage("list.folded") private var foldedIds = ""
    /// The people whose list was left on the team's side, by id: the choice is each person's own on a shared phone.
    @AppStorage("list.team") var teamPeople = ""
    /// Only bots and group chats with something unread are listed.
    @State var onlyUnread = false
    @State var asking: Ask?
    @State var naming: NameAsk?
    @State var picking: Picking?
    /// What went wrong with something done from the list.
    @State var failed: String?

    var body: some View {
        VStack(spacing: 0) {
            header
            if searching { searchField }
            if ready {
                list
            } else {
                connecting
            }
            BottomBar(name: me?.name, server: server, connected: ready && store.connected, open: showSettings, show: show)
        }
        .background { Ground(plain: Palette.sidebar, frosts: true) }
        .task(id: ready) { if ready { await readMutes() } }
        .onChange(of: store.noticeChoicesChanges) { if ready { Task { await readMutes() } } }
        .onChange(of: muted) { Muted.shared.bots = muted }
        .asks($asking) { failed = $0 }
        .names($naming) { failed = $0 }
        .sheet(item: $picking) { p in
            if let space = store.groups.first(where: { $0.id == p.id }) { SpacePick(store: store, api: api, sides: sides, space: space) }
        }
    }

    var folded: Set<String> { Set(foldedIds.split(separator: ",").map(String.init)) }

    func fold(_ id: String) {
        var set = folded
        if set.contains(id) { set.remove(id) } else { set.insert(id) }
        foldedIds = set.sorted().joined(separator: ",")
    }

    /// A section's heading, which folds the section away and opens it again; a search opens every section.
    /// A folder's or a space's offers its menu on a long press.
    @ViewBuilder func section(_ id: String, _ title: String, group: OrbKit.Group? = nil, @ViewBuilder rows: () -> some View) -> some View {
        let shut = folded.contains(id) && query.isEmpty
        let heading = Button { withMotion(.easeInOut(duration: 0.2)) { fold(id) } } label: {
            HStack(spacing: 6) {
                (shut ? Glyph.chevronRight : .chevronDown).image(16)
                    .frame(width: 16)
                ListHeading(text: title).padding(.horizontal, -12)
            }
            .foregroundStyle(Palette.mutedText)
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .padding(.bottom, 2)
            .frame(minHeight: 30)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityValue(shut ? Text("Folded") : Text("Open"))
        if let group {
            heading.contextMenu { groupMenu(group) }
        } else {
            heading
        }
        if !shut { rows() }
    }

    func readMutes() async {
        guard let push = try? await api.pushDevices() else { return }
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        muted = Set((push.mutes ?? []).filter { ($0.until ?? .max) > now }.map(\.bot))
    }

    /// What a long press on a bot offers: pinning it, muting it, its settings.
    @ViewBuilder func menu(_ bot: Bot) -> some View {
        let pinnedNow = store.isPinned(bot.id)
        // The assistant always heads the list.
        if bot.assistant != true {
            Button(pinnedNow ? String(localized: "Unpin") : String(localized: "Pin"), glyph: pinnedNow ? .pinOff : .pin) {
                let top = store.places.values.filter { $0.pinned == true }.compactMap(\.position).max() ?? -1
                let place = BotPlace(bot: bot.id, pinned: !pinnedNow, position: pinnedNow ? store.places[bot.id]?.position : top + 1)
                Task { _ = try? await api.setPlaces([place]) }
            }
        }
        if muted.contains(bot.id) {
            Button(String(localized: "Unmute"), glyph: .bell) {
                Task {
                    if (try? await api.unmute(bot: bot.id)) != nil { muted.remove(bot.id) }
                }
            }
        } else {
            Menu(String(localized: "Mute"), glyph: .bellOff) {
                Button(String(localized: "For an hour")) { mute(bot, for: 3600) }
                Button(String(localized: "Until tomorrow morning")) { mute(bot, until: tomorrowMorning()) }
                Button(String(localized: "Always")) { mute(bot, until: nil) }
            }
        }
        ForEach(phone.elsewhere(bot.id, on: phone.current?.id ?? "")) { there in
            Button(String(localized: "Open on \(phone.name(of: there.server))"), glyph: .server) { phone.open(there, for: bot) }
        }
        moreMenu(bot)
        // Open to everyone the bot is shown to, as on the desktop: someone who may not change it reads it there.
        Button(String(localized: "Bot settings"), glyph: .settings2) { show(.editBot(bot.id)) }
        lastMenu(bot)
    }

    func mute(_ bot: Bot, for seconds: TimeInterval) { mute(bot, until: Date().addingTimeInterval(seconds)) }

    func mute(_ bot: Bot, until: Date?) {
        Task {
            let ms = until.map { Int64($0.timeIntervalSince1970 * 1000) }
            if (try? await api.mute(bot: bot.id, until: ms)) != nil { muted.insert(bot.id) }
        }
    }

    func tomorrowMorning() -> Date {
        let calendar = Calendar.current
        let tomorrow = calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: Date())) ?? Date()
        return calendar.date(bySettingHour: 8, minute: 0, second: 0, of: tomorrow) ?? tomorrow
    }

    /// The person came for a bot shared with them: what makes bots and connects apps is refused to them, so it is not shown.
    var isGuest: Bool { people.contains { $0.id == me?.id && $0.guest == true } }

    var header: some View {
        HStack(spacing: 4) {
            Text(verbatim: "OpenRustBot")
                .font(.system(size: 22, weight: .semibold))
                .foregroundStyle(Palette.foreground)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityAddTraits(.isHeader)
            IconButton(symbol: .search, label: "Search", filled: true) {
                searching.toggle()
                if searching { searchFocused = true } else { query = "" }
            }
            if !isGuest { discover }
            plus.disabled(!ready)
        }
        .padding(.leading, 16)
        .padding(.trailing, 8)
        .frame(height: 56)
    }

    @ViewBuilder var discover: some View {
        let label: LocalizedStringKey = suggestions == 0 ? "Discover" : "Discover, \(suggestions) skill suggestions waiting"
        IconButton(symbol: .compass, label: label, filled: true) {
            show(.discover(suggestions > 0 ? .skills : .connections))
        }
        .overlay(alignment: .topTrailing) {
            // The count of skills bots proposed, which wait for the person's answer.
            if suggestions > 0 {
                Text(verbatim: "\(suggestions)")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(.white)
                    .frame(minWidth: 18, minHeight: 18)
                    .padding(.horizontal, 3)
                    .background(Palette.unread, in: Capsule())
                    .allowsHitTesting(false)
            }
        }
        .disabled(!ready)
    }

    var searchField: some View {
        HStack(spacing: 8) {
            Glyph.search.image().foregroundStyle(Palette.mutedText)
            TextField("Search bots", text: $query)
                .font(.system(size: 17))
                .focused($searchFocused)
                .autocorrectionDisabled()
                .submitLabel(.search)
            if !query.isEmpty {
                Button("Clear", glyph: .x) { query = "" }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 14)
        .frame(height: 40)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 20))
        .overlay(RoundedRectangle(cornerRadius: 20).stroke(Palette.border, lineWidth: 1))
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }

    var connecting: some View {
        VStack(spacing: 12) {
            ProgressView()
            Text("Connecting").font(.system(size: 17, weight: .semibold)).foregroundStyle(Palette.foreground)
            Text(store.problem ?? server)
                .font(.system(size: 16))
                .foregroundStyle(Palette.mutedText)
                .multilineTextAlignment(.center)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    var list: some View {
        let sides = sides, side = shownSide
        let on = { (s: ListSide) in side == nil || side == s }
        let waiting = waitingBots
        let live = store.inOrder(store.bots.filter { listed($0) && on(sides.side(of: $0)) })
        // A bot that waits for an answer leaves its place for the top of the list, and a pinned one for the faces.
        let asks = live.filter { waiting.contains($0.id) }
        let pinned = live.filter { store.isPinned($0.id) && !waiting.contains($0.id) }
        let placed = Dictionary(grouping: live.filter { !store.isPinned($0.id) && !waiting.contains($0.id) }) { sides.section(of: $0) }
        let groups = store.groups.filter { $0.kind != nil && on(.team) && sides.lists($0) } + store.groups.filter { $0.kind == nil && on(.me) }
        let groupChats = store.groupChats.filter { on(sides.side(of: $0)) && matches($0.title) && (!onlyUnread || store.unread.contains($0.id)) }
        return ScrollView {
            LazyVStack(spacing: 0) {
                if let problem = failed ?? problem {
                    Text(problem).font(.system(size: 15)).foregroundStyle(Palette.destructive).padding(12)
                }
                sideSwitch
                let typed = query.trimmingCharacters(in: .whitespaces)
                if !typed.isEmpty { messageSearch(typed) }
                if onlyUnread { unreadBar }
                if !asks.isEmpty {
                    section("_waiting", String(localized: "Waiting for you")) { rows(asks) }
                }
                faces(pinned)
                if !groupChats.isEmpty {
                    section("_groupchats", String(localized: "Group chats")) {
                        ForEach(groupChats, id: \.id) { chat in
                            GroupChatRow(chat: chat, latest: store.caughtUp ? store.latest[chat.id] : nil, unread: store.unread.contains(chat.id), typing: typingWords(store.typing[chat.id]), me: me?.id) { openChat(chat.id) }
                                .contextMenu { groupChatMenu(chat) }
                        }
                    }
                }
                ForEach(groups, id: \.id) { group in
                    let bots = placed[group.id] ?? []
                    // An empty folder stays, so there is a place to move bots to; a search or the unread ones hide it.
                    if !bots.isEmpty || (query.isEmpty && !onlyUnread) {
                        section(group.id, group.name, group: group) {
                            rows(bots)
                            if bots.isEmpty { emptyGroup(group, sides) }
                        }
                    }
                }
                let loose = placed[ListSides.own] ?? [], shared = placed[ListSides.shared] ?? []
                if !loose.isEmpty {
                    if groups.isEmpty && shared.isEmpty {
                        rows(loose)
                    } else {
                        section("_other", String(localized: "Private")) { rows(loose) }
                    }
                }
                if !shared.isEmpty {
                    section("_shared", String(localized: "Shared with you")) { rows(shared) }
                }
                if !store.bots.contains(where: { $0.archived != true }) && store.groupChats.isEmpty {
                    empty(String(localized: "No bots yet."))
                } else if live.isEmpty && groupChats.isEmpty {
                    if !query.isEmpty {
                        empty(String(localized: "No bot matches the search."))
                    } else if onlyUnread {
                        empty(String(localized: "Nothing unread."))
                    }
                }
            }
            .padding(.horizontal, 8)
            .padding(.bottom, 8)
        }
        .scrollDismissesKeyboard(.immediately)
    }

    func messageSearch(_ typed: String) -> some View {
        Button { show(.search(typed)) } label: {
            Label(String(localized: "Search the messages for “\(typed)”"), glyph: .search, size: 19)
                .font(.system(size: 16))
                .foregroundStyle(Palette.foreground)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .padding(.horizontal, 12)
                .contentShape(Rectangle())
        }
        .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 12)))
    }

    /// Says that the list is narrowed, as a list with bots missing from it would otherwise look broken.
    var unreadBar: some View {
        Button { onlyUnread = false } label: {
            HStack(spacing: 8) {
                Glyph.circleDot.image(16)
                Text("Show only unread").frame(maxWidth: .infinity, alignment: .leading)
                Glyph.x.image(16)
            }
            .font(.system(size: 15, weight: .medium))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text("Show all bots"))
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
    }

    /// The bots the person pinned, as large faces above the sections, in their order; the sections leave them out.
    @ViewBuilder func faces(_ pinned: [Bot]) -> some View {
        if pinned.count == 1, let bot = pinned.first {
            // One main bot stands alone at the top, so it sits in the middle rather than in a grid's first cell.
            pinnedTile(bot)
                .frame(width: 128)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 4)
        } else if !pinned.isEmpty {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 4)], spacing: 4) {
                ForEach(pinned, id: \.id) { bot in pinnedTile(bot) }
            }
            .padding(.vertical, 4)
        }
    }

    func empty(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 16))
            .foregroundStyle(Palette.mutedText)
            .multilineTextAlignment(.center)
            .padding(20)
            .frame(maxWidth: .infinity)
            .overlay(RoundedRectangle(cornerRadius: 16).stroke(Palette.outline, style: StrokeStyle(lineWidth: 1, dash: [5, 4])))
            .padding(.horizontal, 4)
            .padding(.top, 12)
    }

    func pinnedTile(_ bot: Bot) -> some View {
        let chats = listedChats(store, bot: bot.id)
        return PinnedTile(
            bot: bot,
            running: chats.contains { $0.runningTurn != nil },
            unread: chats.contains { store.unread.contains($0.id) }
        ) { openBot(bot) }
        .contextMenu { menu(bot) }
    }

    /// A bot the list shows: not archived, and one the search and the unread switch leave.
    func listed(_ bot: Bot) -> Bool { bot.archived != true && matches(bot.name) && (!onlyUnread || isUnread(bot)) }

    func matches(_ name: String) -> Bool {
        let q = query.trimmingCharacters(in: .whitespaces)
        return q.isEmpty || holds(name, typed: q)
    }

    func rows(_ bots: [Bot]) -> some View {
        ForEach(bots, id: \.id) { bot in
            let chats = listedChats(store, bot: bot.id)
            BotRow(
                bot: bot,
                // Until the feed has caught up its lines are old ones; the bot's own line stands in.
                latest: store.caughtUp ? chats.first.flatMap { store.latest[$0.id] } : nil,
                running: chats.contains { $0.runningTurn != nil },
                unread: chats.contains { store.unread.contains($0.id) },
                muted: muted.contains(bot.id),
                typing: chats.lazy.compactMap { typingWords(store.typing[$0.id]) }.first,
                elsewhere: phone.elsewhere(bot.id, on: phone.current?.id ?? "").map { phone.name(of: $0.server) },
                me: me?.id
            ) { openBot(bot) }
            .contextMenu { menu(bot) }
        }
    }
}

/// A bot in the list: its face, its name and when it last wrote, and what was last written or what it does.
struct BotRow: View {
    let bot: Bot
    let latest: ChatMessage?
    let running: Bool
    let unread: Bool
    var muted = false
    /// Who writes in a chat of the bot's that is shared, in words.
    var typing: String?
    /// The other servers the bot is on, by name.
    var elsewhere: [String] = []
    let me: String?
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 48)
                    .overlay(alignment: .bottomTrailing) {
                        if running {
                            Circle().fill(Palette.success).frame(width: 13, height: 13)
                                .overlay(Circle().stroke(Palette.sidebar, lineWidth: 2))
                                .offset(x: 1, y: 1)
                        }
                    }
                RowText(
                    title: bot.name,
                    time: latest.map { shortTime($0.createdAt) },
                    line: latest.map { previewLine($0, me: me) } ?? bot.description,
                    unread: unread,
                    paused: bot.paused == true,
                    muted: muted,
                    typing: typing,
                    elsewhere: elsewhere
                )
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .frame(minHeight: 68)
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
    }
}

/// A pinned bot: its face at 80 points with its name under it, a dot for an unread answer at the top left and one for
/// a running turn at the bottom right.
struct PinnedTile: View {
    let bot: Bot
    let running: Bool
    let unread: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            VStack(spacing: 6) {
                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 80)
                    .overlay(alignment: .topLeading) {
                        if unread {
                            Circle().fill(Palette.unread).frame(width: 14, height: 14)
                                .overlay(Circle().stroke(Palette.sidebar, lineWidth: 2))
                                .offset(x: -2, y: -2)
                                .accessibilityLabel(Text("New messages"))
                        }
                    }
                    .overlay(alignment: .bottomTrailing) {
                        if running {
                            Circle().fill(Palette.success).frame(width: 15, height: 15)
                                .overlay(Circle().stroke(Palette.sidebar, lineWidth: 2))
                                .offset(x: 1, y: 1)
                        }
                    }
                    .overlay(alignment: .bottomLeading) {
                        if bot.paused == true {
                            Glyph.pause.image(22)
                                .foregroundStyle(Palette.mutedText)
                                .background(Palette.sidebar, in: Circle())
                                .offset(x: -2, y: 2)
                                .accessibilityLabel(Text("Paused"))
                        }
                    }
                Text(bot.name)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity)
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 8)
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
    }
}

/// A group chat in the list: who is in it stands for its face.
struct GroupChatRow: View {
    let chat: Chat
    let latest: ChatMessage?
    let unread: Bool
    /// Who writes in it now, in words.
    let typing: String?
    let me: String?
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                ClusterFace(bots: chat.group?.bots ?? [], size: 48)
                    .overlay(alignment: .bottomTrailing) {
                        if chat.runningTurn != nil {
                            Circle().fill(Palette.success).frame(width: 13, height: 13)
                                .overlay(Circle().stroke(Palette.sidebar, lineWidth: 2))
                        }
                    }
                RowText(
                    title: chat.title,
                    time: latest.map { shortTime($0.createdAt) },
                    line: latest.map { previewLine($0, me: me) } ?? chat.group?.bots.map(\.name).joined(separator: ", "),
                    unread: unread,
                    paused: false,
                    typing: typing
                )
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .frame(minHeight: 68)
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
    }
}

/// A row's two lines: the name with the time, and the last words with a dot while they are new.
struct RowText: View {
    let title: String
    let time: String?
    let line: String?
    let unread: Bool
    let paused: Bool
    var muted = false
    /// Who is typing, in place of the last words while someone is.
    var typing: String?
    var elsewhere: [String] = []

    /// New words that the person wants to hear about: the time and the line stand out.
    var loud: Bool { unread && !muted }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                Text(title)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                if !elsewhere.isEmpty {
                    Glyph.server.image(14).foregroundStyle(Palette.mutedText)
                        .accessibilityLabel(Text("Also on \(elsewhere.formatted(.list(type: .and)))"))
                }
                if paused {
                    Glyph.pause.image(17).foregroundStyle(Palette.mutedText)
                        .accessibilityLabel(Text("Paused"))
                }
                Spacer(minLength: 4)
                if muted {
                    Glyph.bellOff.image(17).foregroundStyle(Palette.mutedText)
                        .accessibilityLabel(Text("Muted"))
                }
                if let time {
                    Text(time).font(.system(size: 13, weight: loud ? .semibold : .regular)).foregroundStyle(loud ? Palette.foreground : Palette.mutedText)
                }
            }
            HStack(spacing: 8) {
                Text(typing ?? line ?? " ")
                    .font(.system(size: 16, weight: loud ? .medium : .regular))
                    .foregroundStyle(typing != nil ? Palette.success : loud ? Palette.foreground : Palette.mutedText)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if unread {
                    Circle().fill(muted ? Palette.mutedText : Palette.unread).frame(width: 10, height: 10)
                        .accessibilityLabel(Text("New messages"))
                }
            }
        }
    }
}

/// The person and the server the phone is connected to, then the pages beyond the chats: the day, the board, the
/// apps bots made, and the settings.
struct BottomBar: View {
    let name: String?
    let server: String
    let connected: Bool
    let open: () -> Void
    let show: (MainView.Route) -> Void

    var body: some View {
        HStack(spacing: 4) {
            Button(action: open) {
                HStack(spacing: 12) {
                    Text(initials)
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(Palette.foreground)
                        .frame(width: 36, height: 36)
                        .background(Palette.muted, in: Circle())
                    VStack(alignment: .leading, spacing: 1) {
                        Text(name ?? server)
                            .font(.system(size: 16, weight: .medium))
                            .foregroundStyle(Palette.foreground)
                            .lineLimit(1)
                        HStack(spacing: 6) {
                            Circle().fill(connected ? Palette.success : Palette.amber).frame(width: 6, height: 6)
                            Text(connected ? server : String(localized: "Connecting…"))
                                .font(.system(size: 13))
                                .foregroundStyle(Palette.mutedText)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                .contentShape(RoundedRectangle(cornerRadius: 16))
            }
            .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
            .accessibilityLabel(Text(name ?? server))
            IconButton(symbol: .sun, label: "Today") { show(.today) }
            IconButton(symbol: .listTodo, label: "Tasks") { show(.tasks) }
            IconButton(symbol: .users, label: "Meetings") { show(.meetings) }
            IconButton(symbol: .layoutGrid, label: "Apps") { show(.apps) }
            IconButton(symbol: .settings, label: "Settings", filled: true, action: open)
        }
        .padding(8)
        .overlay(alignment: .top) {
            Rectangle().fill(Palette.border).frame(height: 1 / UIScreen.main.scale)
        }
    }

    /// Up to two letters of the name, as a profile disc shows them.
    var initials: String {
        let words = (name ?? server).split(separator: " ").prefix(2)
        return words.compactMap { $0.first.map { String($0) } }.joined().uppercased()
    }
}

/// A bot's chats that its row stands for, the one with the latest word first; among chats with none, the newest
/// made, as the server lists them. Chats in the archive or put out of the list until a time are out of it, unless the
/// bot wrote there since: nothing new is out of sight.
@MainActor func listedChats(_ store: ChatStore, bot: String) -> [Chat] {
    let at = { (c: Chat) in store.latest[c.id]?.createdAt ?? 0 }
    let now = Int64(Date().timeIntervalSince1970 * 1000)
    return store.chats(of: bot).enumerated()
        .filter { !ChatPlace.away($0.element, now: now) || store.unread.contains($0.element.id) }
        .sorted { a, b in at(a.element) != at(b.element) ? at(a.element) > at(b.element) : a.offset < b.offset }
        .map(\.element)
}

/// A message on one line, for a list: its words, else what it carries.
func previewLine(_ m: ChatMessage, me: String?) -> String {
    var words = unmarked(plain(m.parts)).split(whereSeparator: \.isWhitespace).joined(separator: " ")
    if words.isEmpty {
        if m.parts.contains(where: { if case .card = $0 { true } else { false } }) {
            words = String(localized: "Asked a question")
        } else if let why = m.error?.trimmingCharacters(in: .whitespacesAndNewlines), !why.isEmpty {
            words = String(localized: "Error: \(why)")
        }
    }
    if case .person(let who) = m.author, who.id == me { return String(localized: "You: \(words)") }
    return words
}

/// Markdown's marks taken out, so a line of a reply reads as words: headings, quotes, emphasis, code and links. The
/// list asks for each row each time it is drawn, so what was worked out is kept for the same words.
func unmarked(_ text: String) -> String {
    let key = text as NSString
    if let kept = unmarkedLines.object(forKey: key) { return kept as String }
    let words = readUnmarked(text)
    unmarkedLines.setObject(words as NSString, forKey: key)
    return words
}

/// The rows' lines worked out lately. `NSCache` lets go of them when memory is short.
private nonisolated(unsafe) let unmarkedLines: NSCache<NSString, NSString> = {
    let cache = NSCache<NSString, NSString>()
    cache.countLimit = 500
    return cache
}()

private func readUnmarked(_ text: String) -> String {
    let lines = text.split(separator: "\n").map { line in
        var l = Substring(line.trimmingCharacters(in: .whitespaces))
        while l.hasPrefix("#") || l.hasPrefix(">") { l = l.dropFirst() }
        return l.trimmingCharacters(in: .whitespaces)
    }
    let joined = lines.filter { !$0.isEmpty }.joined(separator: " ")
    let inline = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    return (try? AttributedString(markdown: joined, options: inline)).map { String($0.characters) } ?? joined
}

/// The time on a row: the clock today, the weekday within the week, else the day and month.
func shortTime(_ ms: Int64, now: Date = Date()) -> String {
    let date = Date(timeIntervalSince1970: Double(ms) / 1000)
    let calendar = Calendar.current
    if calendar.isDate(date, inSameDayAs: now) {
        return date.formatted(date: .omitted, time: .shortened)
    }
    if now.timeIntervalSince(date) < 6 * 86_400, date <= now {
        return date.formatted(.dateTime.weekday(.abbreviated))
    }
    // A day of another year says which year.
    if !calendar.isDate(date, equalTo: now, toGranularity: .year) {
        return date.formatted(.dateTime.day(.twoDigits).month(.twoDigits).year(.twoDigits))
    }
    return date.formatted(.dateTime.day(.twoDigits).month(.twoDigits))
}
