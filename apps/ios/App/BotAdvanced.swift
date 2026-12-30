import OrbKit
import SwiftUI

/// Settings most bots leave alone, folded away until asked for, in the desktop's order: whether the bot asks before a
/// step and who looks at the step, the rules of asking, its instructions document and folder when it has one, its
/// browser profile, and a fresh computer. The permission mode and the rules of a bot that exists
/// change at once, as the folder and computer switches do; the rest waits for Save. The browser switch and the
/// computer's image are left out, as there.
struct AdvancedSection: View {
    let api: Api
    /// None while the bot is still to be made.
    let bot: Bot?
    let engine: String
    @Binding var open: Bool
    /// The mode a bot not made yet is given: empty for full access, `ask`, or `auto`.
    @Binding var approvalMode: String
    @Binding var reviewer: String
    @Binding var projectDir: String
    @Binding var instructionsUrl: String
    @Binding var browserProfile: String?
    @Binding var profiles: [BrowserProfileInfo]?
    /// Whether the server is one a Mac runs for itself, where a bot has a computer of its own only when given one;
    /// elsewhere every bot has one and there is nothing to switch.
    let onMac: Bool
    let updated: (Bot) -> Void
    let tell: (String) -> Void
    @State private var problem: String?
    @State private var resetting = false

    /// The bot's approval setting: empty for full access, `ask` (a card before a step), `auto` (its approval model
    /// decides first and a card asks only when in doubt), or `plan` (its plan waits on a card before it works).
    var mode: String { bot.map { $0.approval ?? "" } ?? approvalMode }
    /// Whether its rules of asking apply: a card may wait.
    var asking: Bool { mode == "ask" || mode == "auto" }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            PageSection {
                Button { withMotion { open.toggle() } } label: {
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Advanced settings").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                            Text("Permissions, folders and the computer").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                        }
                        Spacer(minLength: 8)
                        Glyph.chevronDown.image(18).foregroundStyle(Palette.mutedText)
                            .rotationEffect(.degrees(open ? 180 : 0))
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .frame(minHeight: 52)
                    .contentShape(Rectangle())
                }
                .buttonStyle(Pressed(shape: Rectangle()))
            }
            if open {
                if canAsk(engine) {
                    approval
                    if mode == "ask" || !reviewer.isEmpty { reviewerPicker }
                }
                if let bot { folderOnly(bot) }
                if let bot, bot.approval == "ask" || bot.approval == "auto" {
                    RuleList(api: api, bot: bot, kind: .allow, updated: updated)
                    RuleList(api: api, bot: bot, kind: .ask, updated: updated)
                    RuleList(api: api, bot: bot, kind: .block, updated: updated)
                }
                // A document and a folder are shown only for a bot given one before, so it can still be changed.
                if let bot, let doc = bot.instructionsDoc {
                    InstructionsDocSection(api: api, bot: bot, doc: doc, url: $instructionsUrl, updated: updated)
                }
                // One kept to its folders reaches a project of the person's only through this one.
                if bot?.projectDir != nil || bot?.folderOnly == true {
                    PageSection(title: String(localized: "Project folder (optional)"),
                                footer: String(localized: "In your own chats the bot works in this folder; empty, it works in its own. The folder is on the computer the server runs on.")) {
                        TextRow(title: String(localized: "/Users/…/project"), text: $projectDir, capitalization: .never)
                    }
                }
                if let bot, bot.projectDir != nil || bot.lockedDirs?.isEmpty == false || bot.folderOnly != true {
                    RuleList(api: api, bot: bot, kind: .locked, updated: updated)
                }
                if bot != nil, profiles != nil {
                    BrowserProfileSection(api: api, choice: $browserProfile, profiles: $profiles)
                }
                if let bot, onMac {
                    PageSection(footer: String(localized: "A separate Linux machine for this bot, apart from the Mac its server runs on. Bots work on that Mac without it; give one to a bot you want kept apart. Turned off, its files stay.")) {
                        ToggleRow(label: String(localized: "Its own computer"), isOn: Binding { bot.computer == true } set: { change(UpdateBot(computer: $0)) })
                    }
                }
                if bot != nil {
                    PageSection {
                        PageRow(label: String(localized: "Reset the computer"), symbol: .history, destructive: true) { resetting = true }
                    }
                }
                if let problem { ProblemLine(text: problem, comes: true) }
            }
        }
        .confirmationDialog(String(localized: "Reset the computer"), isPresented: $resetting, titleVisibility: .visible) {
            Button(String(localized: "Reset"), role: .destructive) { resetComputer() }
        } message: {
            Text("The bot's computer and all the files in it will be deleted. An empty computer is made the next time it is used. This cannot be undone.")
        }
    }

    /// The modes offered: a plan first only where the engine makes one, or for a bot that has it already.
    var modes: [(id: String, name: String)] {
        [("", String(localized: "Full access")), ("ask", String(localized: "Ask first")), ("auto", String(localized: "Decide by itself"))]
            + (canPlan(engine) || mode == "plan" ? [("plan", String(localized: "Plan first"))] : [])
    }

    var approval: some View {
        // A bot not made yet has nothing to change at once and no rules below yet: its mode goes with the rest when it
        // is made, and its rules are added after.
        let hint = switch mode {
        case "ask" where bot == nil: String(localized: "Shows an approval card before a step and waits for your answer. What it may do without asking can be set once the bot is made.")
        case "ask": String(localized: "Shows an approval card before a step and waits for your answer; the rules below say what it may do without asking. A change applies at once.")
        case "auto": String(localized: "Before a step that would show an approval card, a small model reads your own messages: a step that plainly does what you asked goes on without asking, and one it doubts shows the card with its reason. It also checks a note written after the bot read something from outside the chat. The step and your last messages go to Claude on this server's Claude sign-in; each look costs about as much as a short message.")
        case "plan": String(localized: "Each task starts with a plan shown on a card; nothing is changed until you approve it, then the bot carries it out without asking again. Claude only.")
        default: String(localized: "Works without asking. A step a rule says to always ask about still waits for you. In your own chats it reaches the whole computer unless you keep it to its folders.")
        }
        return PageSection(footer: hint) {
            MenuRow(label: String(localized: "Permission mode"), value: modes.first { $0.id == mode }?.name ?? String(localized: "Full access")) {
                ForEach(modes, id: \.id) { one in
                    MenuChoice(title: one.name, picked: mode == one.id) { setMode(one.id) }
                }
            }
        }
    }

    func setMode(_ picked: String) {
        guard picked != mode else { return }
        guard bot != nil else { approvalMode = picked; return }
        change(UpdateBot(approval: picked.isEmpty ? "full" : picked))
    }

    /// How far the bot reaches in its owner's own chats: the whole computer, or its folders as everywhere else.
    func folderOnly(_ bot: Bot) -> some View {
        PageSection(footer: String(localized: "On: it works only in its own folders, in every chat. Off: in your own chats, on a server you run, it reads and changes files anywhere on the computer; the server's own data stays closed. In other people's chats it always stays in its folders.")) {
            ToggleRow(label: String(localized: "Only its own folders"), isOn: Binding { bot.folderOnly == true } set: { change(UpdateBot(folderOnly: $0)) })
        }
    }

    /// A change that applies at once.
    func change(_ change: UpdateBot) {
        guard let bot else { return }
        problem = nil
        Task {
            do { updated(try await api.updateBot(bot.id, change)) } catch { problem = error.localizedDescription }
        }
    }

    var reviewerPicker: some View {
        PageSection(footer: mode == "ask"
            ? String(localized: "While a step's approval card waits, another model looks at it and adds a line to the card when something looks wrong. It never decides and never holds the bot up. The step and your last message go to Claude on this server's Claude sign-in; each look costs about as much as a short message and counts toward the bot's limits.")
            : String(localized: "It looks only while the bot asks first; with full access no card waits, so it does nothing until asking is turned on again.")) {
            MenuRow(label: String(localized: "Reviewer"), value: reviewer.isEmpty ? String(localized: "None") : String(localized: "Claude (small model)")) {
                MenuChoice(title: String(localized: "None"), picked: reviewer.isEmpty) { reviewer = "" }
                MenuChoice(title: String(localized: "Claude (small model)"), picked: reviewer == "claude") { reviewer = "claude" }
            }
        }
    }


    func resetComputer() {
        guard let bot else { return }
        Task {
            do {
                try await api.resetComputer(bot: bot.id)
                tell(String(localized: "The computer was reset."))
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// One of the bot's lists of rules: the steps it takes without asking, always asks about or is never let do while it
/// asks first, and the folders it only reads. A line added or removed is sent at once.
struct RuleList: View {
    enum Kind { case allow, ask, block, locked }

    let api: Api
    let bot: Bot
    let kind: Kind
    let updated: (Bot) -> Void

    var body: some View {
        WrittenList(title: title, about: about, none: kind == .locked ? String(localized: "None") : String(localized: "No rules"),
                    prompt: kind == .locked ? String(localized: "/full/path/to/folder") : String(localized: "Tool name or Bash(command)"),
                    list: rules, monospaced: true) { list in
            let change = switch kind {
            case .allow: UpdateBot(allowRules: list)
            case .ask: UpdateBot(askRules: list)
            case .block: UpdateBot(blockRules: list)
            case .locked: UpdateBot(lockedDirs: list)
            }
            updated(try await api.updateBot(bot.id, change))
        }
    }

    var rules: [String] {
        let list = switch kind {
        case .allow: bot.allowRules
        case .ask: bot.askRules
        case .block: bot.blockRules
        case .locked: bot.lockedDirs
        }
        return list ?? []
    }

    var title: String {
        switch kind {
        case .allow: String(localized: "Allow without asking")
        case .ask: String(localized: "Always ask")
        case .block: String(localized: "Never allow")
        case .locked: String(localized: "Folders it only reads")
        }
    }

    var about: String {
        switch kind {
        case .allow: String(localized: "Written as a tool name or Bash(command): Bash(git status) is only that command, Bash(git status *) is every command that starts with it. E.g. Edit, Bash(ls *). These rules do not match lines that hold more than one command.")
        case .ask: String(localized: "A card is shown for a step that matches these rules, even if a broader allow rule exists. If you write Bash, every command is asked about.")
        case .block: String(localized: "A step that matches these rules is refused without a card, before the other lists are read. A tool's rule can hold an amount limit: mcp__stripe__create_refund(amount > 500) refuses refunds over 500, and one whose amount cannot be read.")
        case .locked: String(localized: "The bot reads these folders but changes nothing in them, though they are inside its project folder. Claude and the other coding agents are stopped by the system; Codex is told and its changes there are refused when it asks.")
        }
    }
}

/// Instructions taken from a document at an address: the address, how its last reading went and a button to read it
/// now, and its changed text to take or turn down. The bot follows only what was taken. The desktop shows the change
/// line by line against the instructions; here the document's new text is shown whole.
struct InstructionsDocSection: View {
    let api: Api
    let bot: Bot
    let doc: InstructionsDoc
    @Binding var url: String
    let updated: (Bot) -> Void
    @State private var busy = false
    @State private var problem: String?

    var status: String {
        if let error = doc.error { return String(localized: "Could not be read: \(error)") }
        if let at = doc.checkedAt {
            let when = Date(timeIntervalSince1970: TimeInterval(at) / 1000).formatted(.relative(presentation: .named))
            return String(localized: "Read \(when).")
        }
        return String(localized: "Not read yet.")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            PageSection(title: String(localized: "Instructions document (optional)"),
                        footer: String(localized: "The bot's instructions come from the document at this https:// address. The server reads it once a day; when it changes you are asked before the bot follows it.")) {
                TextRow(title: "https://…", text: $url, keyboard: .URL, capitalization: .never)
                RowDivider()
                PageRow(label: String(localized: "Read now"), detail: status, symbol: .rotateCw) { act { try await api.checkInstructions(bot: bot.id) } }
            }
            if let pending = doc.pending {
                PageSection(title: String(localized: "The document changed"),
                            footer: String(localized: "Until you take the change the bot follows its instructions as they are.")) {
                    Text(pending).font(.system(size: 15)).foregroundStyle(Palette.foreground)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(16)
                    RowDivider()
                    PageRow(label: String(localized: "Take the change"), symbol: .check) { act { try await api.acceptInstructions(bot: bot.id, expected: pending) } }
                    RowDivider()
                    PageRow(label: String(localized: "Turn it down"), symbol: .x) { act { try await api.declineInstructions(bot: bot.id, expected: pending) } }
                }
            }
            if let problem { ProblemLine(text: problem, comes: true) }
        }
        .disabled(busy)
    }

    func act(_ work: @escaping () async throws -> Bot) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do { updated(try await work()) } catch { problem = error.localizedDescription }
        }
    }
}

/// The browser profile the bot signs in with: the shared one, one of its own, or one of the owner's named ones, which
/// can be renamed or deleted here. Saved with the page.
struct BrowserProfileSection: View {
    let api: Api
    /// None for the shared profile, `own`, or a named profile's id.
    @Binding var choice: String?
    @Binding var profiles: [BrowserProfileInfo]?
    @State private var naming: Naming?
    @State private var written = ""
    @State private var deleting: BrowserProfileInfo?
    @State private var problem: String?

    enum Naming: Equatable {
        case new
        case rename(BrowserProfileInfo)
    }

    var list: [BrowserProfileInfo] { profiles ?? [] }
    var named: BrowserProfileInfo? { list.first { $0.id == choice } }

    var value: String {
        if choice == nil { return String(localized: "Shared profile") }
        if choice == ownBrowserProfile { return String(localized: "This bot only") }
        return named?.name ?? String(localized: "Shared profile")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(title: String(localized: "Browser profile"),
                        footer: String(localized: "Bots on the same profile share their sign-ins: sign in to a site on one bot's computer and the others are signed in too. A bot on a profile of its own keeps its sign-ins to itself.")) {
                MenuRow(label: String(localized: "Browser profile"), value: value) {
                    MenuChoice(title: String(localized: "Shared profile"), picked: choice == nil) { choice = nil }
                    MenuChoice(title: String(localized: "This bot only"), picked: choice == ownBrowserProfile) { choice = ownBrowserProfile }
                    ForEach(list) { p in
                        MenuChoice(title: p.name, picked: choice == p.id) { choice = p.id }
                    }
                    Button(String(localized: "New profile…")) { written = ""; naming = .new }
                }
                if let named {
                    RowDivider()
                    PageRow(label: String(localized: "Rename"), symbol: .pencil) { written = named.name; naming = .rename(named) }
                    RowDivider()
                    PageRow(label: String(localized: "Delete"), symbol: .trash, destructive: true) { deleting = named }
                }
            }
            if let problem { ProblemLine(text: problem, comes: true) }
        }
        .alert(naming == .new ? String(localized: "New browser profile") : String(localized: "Rename profile"),
               isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField(String(localized: "Name"), text: $written)
            Button("Cancel", role: .cancel) {}
            Button("OK") { name(naming) }
        }
        .confirmationDialog(String(localized: "Delete this profile?"),
                            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            titleVisibility: .visible, presenting: deleting) { p in
            Button(String(localized: "Delete"), role: .destructive) { delete(p) }
        } message: { p in
            Text("Its sign-ins are forgotten, and the bots on \(p.name) go back to the shared profile.")
        }
    }

    func name(_ naming: Naming?) {
        let words = written.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let naming, !words.isEmpty else { return }
        problem = nil
        Task {
            do {
                switch naming {
                case .new:
                    let made = try await api.newBrowserProfile(words)
                    profiles = list + [made]
                    choice = made.id
                case .rename(let p):
                    let renamed = try await api.renameBrowserProfile(p.id, words)
                    profiles = list.map { $0.id == p.id ? renamed : $0 }
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func delete(_ p: BrowserProfileInfo) {
        problem = nil
        Task {
            do {
                try await api.deleteBrowserProfile(p.id)
                profiles = list.filter { $0.id != p.id }
                if choice == p.id { choice = nil }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
