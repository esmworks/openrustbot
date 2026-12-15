import OrbKit
import SwiftUI
import UIKit

/// A page reached from the list or a chat: its sections down a scroll, on the page's ground.
struct Page<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            SectionStack { content }
                .padding(16)
                .padding(.bottom, 24)
        }
        .background(Palette.background)
        .pageBar(title)
    }
}

/// The page's sections down a column with a gap between them. A section that shows nothing yet, or never will for
/// this person, takes no gap: it stays in the column so it can read what it shows, but leaves no hole.
struct SectionStack: Layout {
    var spacing: CGFloat = 20

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        var height: CGFloat = 0
        var width: CGFloat = 0
        var first = true
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
            guard size.height > 0 else { continue }
            if !first { height += spacing }
            first = false
            height += size.height
            width = max(width, size.width)
        }
        return CGSize(width: proposal.width ?? width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        var first = true
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
            guard size.height > 0 else {
                view.place(at: CGPoint(x: bounds.minX, y: y), proposal: .zero)
                continue
            }
            if !first { y += spacing }
            first = false
            // Height stays open, as a scroll view leaves it: pinned to the measured height, a rounding short of it
            // made a stack of wrapping text inside drop a line from one of them.
            view.place(at: CGPoint(x: bounds.minX, y: y), anchor: .topLeading,
                       proposal: ProposedViewSize(width: bounds.width, height: nil))
            y += size.height
        }
    }
}

struct SettingsView: View {
    let server: SavedServer
    let me: Person?
    /// Opens a page of the settings: the vault, the server's own settings, the openrustbot.com account.
    let open: (MainView.Route) -> Void
    let signOut: () -> Void
    @Environment(Phone.self) private var phone
    @State private var asking = false
    @State private var adding = false

    var body: some View {
        Page(title: String(localized: "Settings")) {
            PageSection(title: String(localized: "Server")) {
                PageRow(label: String(localized: "Address"), value: server.place)
                if let me {
                    RowDivider()
                    PageRow(label: String(localized: "Person"), value: me.name)
                }
                RowDivider()
                PageRow(label: String(localized: "Server settings"), symbol: .slidersHorizontal) { open(.serverSettings) }
            }
            PageSection(title: String(localized: "Yours")) {
                PageRow(label: String(localized: "Vault"), symbol: .keyRound) { open(.vault) }
            }
            LockSection()
            PageSection(
                title: String(localized: "Servers"),
                footer: String(localized: "Each server keeps its own bots and chats; this phone shows one at a time.")
            ) {
                ForEach(phone.list.servers) { s in
                    PageRow(label: s.name, value: s.id == server.id ? String(localized: "Current") : nil, detail: s.place == s.name ? nil : s.place,
                            symbol: s.relayed == nil ? .server : .globe) {
                        phone.open(s.id)
                    }
                    RowDivider()
                }
                PageRow(label: String(localized: "Add a server"), symbol: .plus) { adding = true }
                RowDivider()
                PageRow(label: "openrustbot.com", symbol: .userRound) { open(.account) }
            }
            if Notices.shared.refused {
                PageSection(
                    title: String(localized: "Notifications"),
                    footer: String(localized: "Notifications are not allowed. Allow them to hear when bots answer or are waiting for you.")
                ) {
                    PageRow(label: String(localized: "Open the phone's settings")) {
                        if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                    }
                }
            }
            PageSection(footer: server.relayed == nil
                ? String(localized: "To connect again, show a new QR code on the desktop.")
                : String(localized: "The server stays on your openrustbot.com account; you can open it here again.")) {
                PageRow(label: String(localized: "Remove this server from the phone"), symbol: .logOut, destructive: true) {
                    asking = true
                }
            }
        }
        .confirmationDialog(String(localized: "Remove this server from the phone"), isPresented: $asking, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { signOut() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This device's session on the server ends, and what the phone kept of its chats is deleted.")
        }
        .sheet(isPresented: $adding) {
            PairView(problem: phone.problem, account: { adding = false; open(.account) }) { code in
                await phone.pair(code)
                if phone.problem == nil { adding = false }
            } manual: {
                phone.add(.direct($0))
                adding = false
            }
        }
    }
}

/// What the bot is, who it is shared with, and what it remembers about the person's work with it.
struct BotPanel: View {
    let bot: Bot
    let api: Api
    let me: Person
    let people: [PersonInfo]
    let routines: [Routine]
    /// Opens the bot's editor; none hides the action.
    var edit: (() -> Void)?
    /// Opens a routine's editor, or with none a new routine's; none keeps the rows as they were, to read.
    var openRoutine: ((String?) -> Void)?
    /// Opens the chat a note was learned in, at its message; none keeps the rows to read.
    var openSource: ((NoteSource) -> Void)?
    @State private var notes: [Note] = []
    @State private var problem: String?
    @State private var forgetProblem: String?

    /// Whoever may chat and edit: the owner, or a person the bot is shared with at the edit level (the server has the
    /// last word, and a team space's editors are told so when it refuses).
    var mayEdit: Bool {
        guard let owner = bot.owner, owner != me.id else { return true }
        return bot.shares?.contains { ($0.person == nil || $0.person == me.id) && $0.level == .edit } ?? false
    }

    /// Routines are the owner's alone.
    var ownsBot: Bool { bot.owner == nil || bot.owner == me.id }

    var body: some View {
        Page(title: bot.name) {
            VStack(spacing: 10) {
                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 80)
                Text(bot.name).font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
                if let about = bot.description, !about.isEmpty {
                    Text(about).font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 8)
            PageSection {
                PageRow(label: String(localized: "Engine"), value: bot.engine ?? "claude")
                RowDivider()
                PageRow(label: String(localized: "Model"), value: bot.model ?? String(localized: "Default"))
                if let owner = bot.owner, owner != me.id {
                    RowDivider()
                    PageRow(label: String(localized: "Owner"), value: name(owner))
                }
                if bot.manager == true {
                    RowDivider()
                    PageRow(label: String(localized: "Manager bot: reads the chats of its other bots"), symbol: .shieldCheck)
                }
            }
            if let instructions = bot.instructions, !instructions.isEmpty {
                PageSection(title: String(localized: "Instructions")) {
                    Text(instructions)
                        .font(.system(size: 16))
                        .foregroundStyle(Palette.foreground)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                }
            }
            if let shares = bot.shares, !shares.isEmpty {
                PageSection(title: String(localized: "Shared with")) {
                    ForEach(Array(shares.enumerated()), id: \.offset) { i, share in
                        if i > 0 { RowDivider() }
                        PageRow(label: share.person.map(name) ?? String(localized: "Everyone"),
                                value: share.level == .edit ? String(localized: "Can chat and edit") : String(localized: "Can chat"))
                    }
                }
            }
            if !routines.isEmpty || (ownsBot && openRoutine != nil) {
                PageSection(title: String(localized: "Routines")) {
                    ForEach(Array(routines.enumerated()), id: \.element.id) { i, r in
                        if i > 0 { RowDivider() }
                        PageRow(label: r.name, value: r.enabled ? String(localized: "On") : String(localized: "Off"),
                                action: routineAction(r.id))
                    }
                    if ownsBot, let openRoutine {
                        if !routines.isEmpty { RowDivider() }
                        PageRow(label: String(localized: "New routine"), symbol: .plus) { openRoutine(nil) }
                    }
                }
            }
            PageSection(
                title: String(localized: "Memory"),
                footer: String(localized: "Notes are yours alone; people the bot is shared with cannot see them.")
            ) {
                if notes.isEmpty {
                    PageRow(label: problem ?? String(localized: "No notes about your work with this bot."))
                }
                ForEach(Array(notes.enumerated()), id: \.element.id) { i, note in
                    if i > 0 { RowDivider() }
                    PageRow(label: note.text, detail: learned(note), symbol: note.essential ? .pin : .stickyNote,
                            action: note.source.flatMap { source in openSource.map { open in { open(source) } } })
                        .swipeToDelete(String(localized: "Forget")) { forget(note) }
                }
                if let forgetProblem {
                    RowDivider()
                    ProblemLine(text: forgetProblem).padding(.vertical, 10)
                }
            }
        }
        .toolbar {
            if mayEdit, let edit {
                ToolbarItem(placement: .primaryAction) { Button("Edit") { edit() } }
            }
        }
        .task {
            do {
                notes = try await api.notes(bot: bot.id).notes
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// When the bot learned the note, for one it learned in a chat that is still there.
    func learned(_ note: Note) -> String? {
        guard let source = note.source else { return nil }
        let day = Date(timeIntervalSince1970: TimeInterval(source.at) / 1000).formatted(date: .abbreviated, time: .omitted)
        return String(localized: "Learned on \(day)")
    }

    /// What a routine's row does when pressed: open its editor, for the bot's owner.
    func routineAction(_ id: String) -> (() -> Void)? {
        guard ownsBot, let openRoutine else { return nil }
        return { openRoutine(id) }
    }

    /// Drops a note the person no longer wants the bot to hold.
    func forget(_ note: Note) {
        Task {
            do {
                try await api.forgetNote(note.id)
                notes.removeAll { $0.id == note.id }
                forgetProblem = nil
            } catch {
                forgetProblem = error.localizedDescription
            }
        }
    }

    func name(_ person: String) -> String {
        people.first { $0.id == person }?.name ?? String(localized: "Someone")
    }
}
