import OrbKit
import SwiftUI

/// A bot taken to another of the person's servers, or the one there brought in line with this one. The phone is signed
/// in to both, so it reads the bot here and writes it there without leaving this page; the servers never speak to
/// each other. An existing bot changes only once the person has seen what would.
struct BotMoveSheet: View {
    let api: Api
    let bot: Bot
    let to: SavedServer
    /// The open server's own name and id, where the bot is read.
    let from: SavedServer

    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// Its own, so that reaching a second server through the relay does not end the open one's tunnel.
    @State private var tunnels = Tunnels()
    @State private var there: Api?
    @State private var carried: Carried?
    /// The bots there to pick from, when none has the link yet.
    @State private var choices: [Bot]?
    @State private var all = false
    /// The bot made there when what came after failed, so that a second try does not make another.
    @State private var made: String?
    @State private var look: Look?
    @State private var busy = false
    @State private var problem: String?

    struct Carried {
        var link: String
        var out: ExportedTemplate
    }

    struct Look {
        var bot: String
        var changes: BotChanges
    }

    private static let first = 6

    var body: some View {
        NavigationStack {
            Page(title: to.name) {
                if let problem { ProblemLine(text: problem) }
                if let look, let carried {
                    changes(look, carried)
                } else if let choices {
                    pick(choices)
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                } else {
                    Button("Try again") { Task { await read() } }.buttonStyle(GhostButton())
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(look?.changes.done == true ? String(localized: "Done") : String(localized: "Cancel")) { dismiss() }.disabled(busy)
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .task { await read() }
        .onDisappear { tunnels.close() }
    }

    // MARK: Which bot it is there

    @ViewBuilder func pick(_ bots: [Bot]) -> some View {
        PageSection(
            title: String(localized: "Which bot on \(to.name) is \(bot.name)?"),
            footer: String(localized: "A new bot is made with the same instructions, skills and routines. The routines come switched off.")
        ) {
            PageRow(label: String(localized: "Not there yet"), value: busy ? nil : String(localized: "Make it there"), symbol: .plus) { be(nil) }
                .disabled(busy)
        }
        if busy { ProgressView().frame(maxWidth: .infinity) }
        if !bots.isEmpty {
            PageSection(footer: String(localized: "A bot you pick changes only after you have seen what would change.")) {
                ForEach(Array((all ? bots : Array(bots.prefix(Self.first))).enumerated()), id: \.element.id) { i, b in
                    if i > 0 { RowDivider() }
                    choice(b)
                }
                if !all, bots.count > Self.first {
                    RowDivider()
                    PageRow(label: String(localized: "Show all (\(bots.count))")) { all = true }
                }
            }
        }
    }

    /// One that is a bot of another server already is said to be so, as it would be missed from the list.
    @ViewBuilder func choice(_ b: Bot) -> some View {
        let taken = phone.elsewhere(b.id, on: to.id).first.map { String(localized: "Already joined with the one on \(phone.name(of: $0.server))") }
        Button { be(b) } label: {
            HStack(spacing: 12) {
                BotAvatar(id: b.id, name: b.name, avatar: b.avatar, color: b.color, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: b.name).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    if let about = taken ?? b.description, !about.isEmpty {
                        Text(verbatim: about).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(1)
                    }
                }
                Spacer(minLength: 8)
                Glyph.chevronRight.image(18).foregroundStyle(Palette.mutedText)
            }
            .padding(.horizontal, 16).padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(Pressed(shape: Rectangle()))
        .disabled(busy || taken != nil)
        .opacity(taken == nil ? 1 : 0.5)
    }

    // MARK: What changes

    @ViewBuilder func changes(_ look: Look, _ carried: Carried) -> some View {
        let list = look.changes.changes
        let done = look.changes.done == true
        if done || list.isEmpty {
            PageSection(title: done ? String(localized: "Now the same as on \(from.name)") : String(localized: "Already the same as on \(from.name)")) {
                PageRow(label: list.isEmpty ? String(localized: "There is nothing to change.") : String(localized: "\(list.count) things changed"), symbol: .circleCheck)
                RowDivider()
                PageRow(label: String(localized: "Open there"), symbol: .externalLink) {
                    guard let same = phone.elsewhere(bot.id, on: from.id).first(where: { $0.server == to.id }) else { return }
                    dismiss()
                    phone.open(same, for: bot)
                }
            }
        } else {
            // What is to be decided comes before a list that may be long.
            PageHint(String(localized: "Nothing has changed yet. Accounts, connections, files and what the bot may do stay as they are there."))
            Button { apply(look, carried) } label: {
                if busy { ProgressView().tint(Palette.onPrimary) } else { Text("Make these changes") }
            }
            .buttonStyle(PrimaryButton())
            .disabled(busy)
        }
        if !list.isEmpty {
            PageSection(title: done ? nil : String(localized: "What changes to match \(from.name)")) {
                ForEach(Array(list.enumerated()), id: \.offset) { i, change in
                    if i > 0 { RowDivider() }
                    BotChangeRow(change: change, done: done)
                }
            }
        }
        notes(String(localized: "What stays different"), look.changes.notes ?? [])
        notes(String(localized: "What does not come along"), carried.out.left ?? [])
    }

    @ViewBuilder func notes(_ title: String, _ list: [String]) -> some View {
        if !list.isEmpty {
            PageSection(title: title) {
                ForEach(Array(list.enumerated()), id: \.offset) { i, words in
                    if i > 0 { RowDivider() }
                    PageRow(label: words)
                }
            }
        }
    }

    // MARK: The work

    func read() async {
        guard look == nil, choices == nil else { return }
        problem = nil
        do {
            let there = self.there ?? Api(route: MainView.route(for: to, through: tunnels))
            self.there = there
            let mine = try await there.state()
            guard try await phone.learnLinks(of: to.id, from: there, bots: mine.bots) else {
                problem = String(localized: "This server is too old to take a bot from another one. Update it first.")
                return
            }
            // Read after the other server answered: one that cannot be reached leaves no link without another end here.
            let link = try await api.link(bot: bot.id)
            phone.linked(bot.id, named: bot.name, to: link, on: from.id)
            let carried = Carried(link: link, out: try await api.definition(bot: bot.id))
            self.carried = carried
            if let same = phone.links.bot(with: link, on: to.id) {
                look = Look(bot: same, changes: try await there.match(bot: same, given(carried)))
            } else {
                // The likeliest first; a name alone never makes two bots one.
                let own = mine.bots.filter { $0.archived != true && $0.assistant != true && ($0.owner ?? mine.me.id) == mine.me.id }
                choices = own.filter { alike($0.name) } + own.filter { !alike($0.name) }
            }
        } catch is CancellationError {
        } catch {
            problem = error.localizedDescription
        }
    }

    func alike(_ name: String) -> Bool { name.compare(bot.name, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame }

    /// The bot is this one there, or a new one when none is given. An existing one changes only once the person has
    /// looked; a new one has nothing to lose.
    func be(_ picked: Bot?) {
        guard let there, let carried, !busy else { return }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let agent = carried.out.template.agents.first
                let name = picked?.name ?? agent?.name ?? bot.name
                var id = picked?.id ?? made
                if id == nil {
                    let new = try await there.createBot(CreateBot(name: name, avatar: agent?.avatar, color: agent?.color)).bot.id
                    made = new
                    id = new
                }
                guard let id else { return }
                // A link without another end, left from a move that was not finished, would keep the bot from this one.
                if let old = phone.links.link(of: id, on: to.id), old != carried.link {
                    try await phone.unlink(id, on: to.id, from: there)
                }
                _ = try await there.link(bot: id, to: carried.link)
                phone.linked(id, named: name, to: carried.link, on: to.id)
                var changes = try await there.match(bot: id, given(carried))
                if picked == nil, !changes.changes.isEmpty {
                    changes = try await there.match(bot: id, given(carried, seen: changes.seen))
                }
                look = Look(bot: id, changes: changes)
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func apply(_ look: Look, _ carried: Carried) {
        guard let there, !busy else { return }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let changes = try await there.match(bot: look.bot, given(carried, seen: look.changes.seen))
                // The name kept of it is what this phone calls it until that server is open again.
                if changes.done == true, let name = changes.changes.first(where: { $0.part == .name })?.after {
                    phone.linked(look.bot, named: name, to: carried.link, on: to.id)
                }
                self.look = Look(bot: look.bot, changes: changes)
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func given(_ carried: Carried, seen: String? = nil) -> MatchBot {
        MatchBot(link: carried.link, template: carried.out.template, timezone: TimeZone.current.identifier, seen: seen)
    }
}

/// A change in a line, which opens to what is there and what comes.
private struct BotChangeRow: View {
    let change: BotChange
    let done: Bool
    @State private var open = false

    /// Nothing can be read of a face or a browser; the approval of a bot that asks nothing is said all the same.
    private var told: Bool { change.before != nil || change.after != nil }
    private var fresh: Bool { change.before == nil && change.name != nil }

    var body: some View {
        let after = side(change.after, change.scheduleAfter)
        VStack(alignment: .leading, spacing: 0) {
            Button { withMotion { open.toggle() } } label: {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: [Self.words(change.part), change.name].compactMap { $0 }.joined(separator: ": "))
                            .font(.system(size: 17)).foregroundStyle(Palette.foreground)
                        if fresh || told {
                            Text(verbatim: fresh ? String(localized: "linked.new", defaultValue: "New") : after.split(separator: "\n").first.map(String.init) ?? String(localized: "Emptied"))
                                .font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(1)
                        }
                    }
                    .multilineTextAlignment(.leading)
                    Spacer(minLength: 8)
                    if told { (open ? Glyph.chevronDown : Glyph.chevronRight).image(18).foregroundStyle(Palette.mutedText) }
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .frame(minHeight: 52)
                .contentShape(Rectangle())
            }
            .buttonStyle(Pressed(shape: Rectangle()))
            .disabled(!told)
            if open {
                VStack(alignment: .leading, spacing: 12) {
                    if !fresh { block(done ? String(localized: "Before") : String(localized: "Now"), side(change.before, change.scheduleBefore)) }
                    block(done ? String(localized: "Now") : String(localized: "linked.after", defaultValue: "After"), after)
                }
                .padding(.horizontal, 16).padding(.bottom, 14)
            }
        }
    }

    func block(_ title: String, _ words: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: title).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            Text(verbatim: words.isEmpty ? String(localized: "linked.nothing", defaultValue: "Nothing") : words).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// One side of the change as the person reads it.
    func side(_ words: String?, _ schedule: Schedule?) -> String {
        let words = words ?? ""
        let read = switch (change.part, words) {
        case (.approval, "ask"): String(localized: "Asks before its steps")
        case (.approval, "auto"): String(localized: "Asks about risky steps")
        case (.approval, "plan"): String(localized: "Asks about its plan first")
        case (.approval, _): String(localized: "Works without asking")
        case (.rules, _): TeamSheet.rules(words.split(separator: "\n").map(String.init))
        default: words
        }
        return [schedule?.words, read.isEmpty ? nil : read].compactMap { $0 }.joined(separator: "\n")
    }

    static func words(_ part: BotPart) -> String {
        switch part {
        case .name: String(localized: "Name")
        case .description: String(localized: "Description")
        case .instructions: String(localized: "Instructions")
        case .face: String(localized: "Appearance")
        case .engine: String(localized: "Model")
        case .browser: String(localized: "Uses a browser")
        case .approval: String(localized: "What it asks first")
        case .reviewer: String(localized: "Who reviews its work")
        case .rules: String(localized: "Steps it is held back on")
        case .labels: String(localized: "Labels")
        case .skill: String(localized: "Skill")
        case .routine: String(localized: "Routine")
        case .unknown: String(localized: "Something else")
        }
    }
}
