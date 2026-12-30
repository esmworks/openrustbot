import OrbKit
import SwiftUI

/// One engine a bot can be put on.
struct EngineChoice {
    let id: String
    let name: String
}

/// The figure a new bot starts as, the desktop's first.
private let firstFigure = "mascot-mint"

/// Whether a bot on `engine` can ask before a step: Claude, the server's default (written as none), Codex,
/// Codezal and OpenCode can.
func canAsk(_ engine: String) -> Bool { ["", "claude", "codex", "codezal", "opencode", "script"].contains(engine) }

/// Whether the engine makes a plan to approve first: Claude alone.
func canPlan(_ engine: String) -> Bool { ["", "claude", "script"].contains(engine) }

/// A bot's settings, as the desktop's bot page has them and in its order: its face, name and place, description,
/// instructions, engine and model, account, who it is shared with and its advanced settings, then its spending limit,
/// chat apps, follow-ups and tables. The same page with nothing written makes a bot. What is typed waits for Save, so
/// a half-written instruction never reaches the bot, and only what changed is sent, so a field someone else changed
/// meanwhile is not written back over. The permission mode, the rules, sharing and archiving apply at once, as there.
struct BotEditor: View {
    let store: ChatStore
    let api: Api
    /// None makes a new bot.
    let bot: Bot?
    /// Who is editing; without it the person is taken to own the bot, and the server refuses what is not theirs.
    var me: Person?
    /// The people of the server, to share the bot with.
    var people: [PersonInfo] = []
    let done: (Bot) -> Void

    @Environment(\.dismiss) private var dismiss
    /// Where a photo given here is kept at once, so its face shows everywhere without being fetched back.
    @Environment(BotPictures.self) private var pictures: BotPictures?
    @State private var name: String
    @State private var about: String
    @State private var instructions: String
    @State private var avatar: String
    /// A photo picked as the face and not given to the bot yet, as its `data:` URL.
    @State private var photo: String?
    @State private var faceWay: FaceCard.Way
    @State private var color: String
    @State private var group: String
    /// A folder named for the bot, made when it is saved.
    @State private var newFolder = ""
    @State private var namingFolder = false
    @State private var folderName = ""
    @State private var engine: String
    @State private var model: String
    @State private var effort: String
    @State private var paused: Bool
    @State private var account: String
    @State private var backups: [String]
    @State private var advancedOpen = false
    /// A bot still to be made asks first once it is; one that exists changes at once.
    /// The mode a new bot is given: empty for full access, `ask` or `auto`.
    @State private var approvalMode = ""
    @State private var reviewer: String
    /// The voice the phone and the desktop read its replies in, by its name; empty for the device's own.
    @State private var voice: String
    /// How much of its plan is left, in percent, when the bot moves to a backup account.
    @State private var left: Int64
    /// Whether some bot here has no computer of its own: elsewhere every bot has one.
    @State private var onMac = false
    @State private var projectDir: String
    @State private var instructionsUrl: String
    @State private var browserProfile: String?
    @State private var accounts: [AiAccountInfo] = []
    @State private var profiles: [BrowserProfileInfo]?
    @State private var agents: [AgentInfo] = []
    /// The bot as the server last gave it back: once made, and after each change that applies at once, so the next
    /// Save compares with what the server keeps.
    @State private var made: Bot?
    @State private var busy = false
    @State private var problem: String?
    @State private var said: String?
    @State private var leaving = false

    init(store: ChatStore, api: Api, bot: Bot?, me: Person? = nil, people: [PersonInfo] = [], done: @escaping (Bot) -> Void) {
        self.store = store
        self.api = api
        self.bot = bot
        self.me = me
        self.people = people
        self.done = done
        _name = State(initialValue: bot?.name ?? "")
        _about = State(initialValue: bot?.description ?? "")
        _instructions = State(initialValue: bot?.instructions ?? "")
        // A new bot starts as the first figure, in its colour, as on the desktop.
        _avatar = State(initialValue: bot?.avatar ?? (bot == nil ? "object:\(firstFigure)" : ""))
        _faceWay = State(initialValue: FaceCard.way(of: bot?.avatar))
        _color = State(initialValue: bot?.color ?? (bot == nil ? mascot(firstFigure)?.color ?? botColors[0] : ""))
        _group = State(initialValue: bot?.group ?? "")
        // A new bot starts on the server's default engine, which is written as none.
        _engine = State(initialValue: bot.map { $0.engine ?? "claude" } ?? "")
        _model = State(initialValue: bot?.model ?? "")
        _effort = State(initialValue: bot?.effort ?? "")
        _paused = State(initialValue: bot?.paused ?? false)
        _account = State(initialValue: bot?.account ?? "")
        _backups = State(initialValue: bot?.backupAccounts ?? [])
        _reviewer = State(initialValue: bot?.reviewer ?? "")
        _voice = State(initialValue: bot?.voice ?? "")
        _left = State(initialValue: bot?.backupAtLeft ?? 0)
        _projectDir = State(initialValue: bot?.projectDir ?? "")
        _instructionsUrl = State(initialValue: bot?.instructionsDoc?.url ?? "")
        _browserProfile = State(initialValue: bot?.browserProfile)
    }

    /// The bot as the server has it now, once it exists.
    var current: Bot? { made ?? bot }

    /// The place and the advanced settings are the owner's alone.
    var mine: Bool {
        guard let owner = current?.owner, let me else { return true }
        return owner == me.id
    }

    /// The owner, or a person the bot is shared with at the edit level, may change it.
    var editable: Bool {
        mine || (current?.shares?.contains { ($0.person == nil || $0.person == me?.id) && $0.level == .edit } ?? false)
    }

    /// A folder or a team space the bot is in; only a person's own folders can be chosen here.
    var folders: [OrbKit.Group] { store.groups.filter { $0.kind == nil } }
    var inSpace: OrbKit.Group? { store.groups.first { $0.id == group && $0.kind != nil } }

    /// A bot whose instructions come from a document is changed there, not here.
    var linked: Bool { current?.instructionsDoc != nil }

    var title: String {
        if let current { return String(localized: "\(current.name) settings") }
        return trimmedName.isEmpty ? String(localized: "New bot") : trimmedName
    }

    var body: some View {
        Page(title: title) {
            if !editable {
                Text("You can talk to this bot but not change its settings. To change it, ask the bot's owner or whoever manages the server.")
                    .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
            }
            Group {
                FaceCard(bot: current?.id ?? "", name: trimmedName, avatar: $avatar, color: $color, way: $faceWay, api: api, photo: $photo)
                PageSection {
                    TextRow(title: String(localized: "Name"), text: $name)
                    if mine {
                        RowDivider()
                        place
                    }
                }
                PageSection(title: String(localized: "Short description")) {
                    TextBlock(title: String(localized: "What does it do?"), text: $about)
                }
                PageSection(title: String(localized: "Instructions"), footer: instructionsFooter) {
                    TextBlock(title: String(localized: "Write how the bot should behave and what to pay attention to."), text: $instructions, disabled: linked)
                }
                connection
                if mine, current != nil, !choosable.isEmpty {
                    AccountsSection(list: choosable, account: $account, backups: $backups, left: $left)
                }
                BotVoiceSection(voice: $voice)
            }
            .disabled(!editable)
            // The assistant is the person's alone, so there is nobody to share it with.
            if mine, let current, current.assistant != true {
                SharesSection(api: api, bot: current, me: me, people: people) { made = $0 }
            }
            if mine {
                AdvancedSection(
                    api: api, bot: current, engine: engine, open: $advancedOpen, approvalMode: $approvalMode,
                    reviewer: $reviewer, projectDir: $projectDir,
                    instructionsUrl: $instructionsUrl, browserProfile: $browserProfile, profiles: $profiles,
                    onMac: onMac, updated: { made = $0 }, tell: tell
                )
            }
            if let current {
                BotMailSection(api: api, bot: current.id)
                LimitsSection(api: api, bot: current.id)
                if mine { SecondRulesSection(api: api, bot: current.id) }
                if mine { ChatAppsSection(api: api, bot: current.id) }
                FollowUpsSection(api: api, bot: current.id)
                TablesSection(api: api, bot: current.id)
                if editable { pauseAndArchive(current) }
            }
        }
        // Save is at the top and archiving at the bottom of a long page, so what they say is held above the bottom
        // edge, where it is seen wherever the page is scrolled to.
        .safeAreaInset(edge: .bottom) {
            if let words = problem ?? said {
                HStack(alignment: .top, spacing: 12) {
                    Text(words)
                        .font(.system(size: 15))
                        .foregroundStyle(problem != nil ? Palette.destructive : Palette.foreground)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button {
                        problem = nil
                        said = nil
                    } label: {
                        Glyph.x.image(17).foregroundStyle(Palette.mutedText)
                    }
                    .accessibilityLabel(String(localized: "Close"))
                }
                .padding(16)
                .background(Palette.muted, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Palette.outline))
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
            }
        }
        .navigationBarBackButtonHidden(true)
        .interactiveDismissDisabled(changed)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { if changed { leaving = true } else { dismiss() } }
            }
            if editable {
                ToolbarItem(placement: .confirmationAction) {
                    Button(current == nil ? String(localized: "Create") : String(localized: "Save")) { save() }.disabled(!ready || busy)
                }
            }
        }
        .confirmationDialog(String(localized: "Changes not saved"), isPresented: $leaving, titleVisibility: .visible) {
            Button("Discard", role: .destructive) { dismiss() }
        } message: {
            Text("Discard the unsaved changes?")
        }
        .alert(String(localized: "New folder"), isPresented: $namingFolder) {
            TextField(String(localized: "Name"), text: $folderName)
            Button("Cancel", role: .cancel) {}
            Button("OK") { newFolder = folderName.trimmingCharacters(in: .whitespacesAndNewlines) }
        }
        .task {
            // Read once: a bot given the last computer missing would otherwise take its own switch away.
            if current != nil { onMac = store.bots.contains { $0.computer != true } }
            agents = (try? await api.agents()) ?? []
            guard mine else { return }
            // Someone the server does not let see the accounts or the profiles has none to pick from; no failure.
            accounts = (try? await api.aiAccounts()) ?? []
            if current != nil { profiles = try? await api.browserProfiles() }
        }
    }

    // MARK: Place

    /// Where the bot sits in the list: no folder, one of the person's folders, or a new one named here and made when
    /// the page is saved. A team space is left as it is: moving into or out of one opens the bot to people or closes
    /// it, which the desktop asks about.
    @ViewBuilder var place: some View {
        if let space = inSpace {
            PageRow(label: String(localized: "Place"), value: space.name)
        } else {
            let value = !newFolder.isEmpty ? newFolder : folders.first { $0.id == group }?.name ?? String(localized: "Private")
            MenuRow(label: String(localized: "Place"), value: value) {
                MenuChoice(title: String(localized: "Private"), picked: group.isEmpty && newFolder.isEmpty) { group = ""; newFolder = "" }
                ForEach(folders, id: \.id) { folder in
                    MenuChoice(title: folder.name, picked: group == folder.id && newFolder.isEmpty) { group = folder.id; newFolder = "" }
                }
                if !newFolder.isEmpty { MenuChoice(title: newFolder, picked: true) {} }
                Button(String(localized: "New folder…")) {
                    folderName = newFolder
                    namingFolder = true
                }
            }
        }
    }

    var instructionsFooter: String? {
        if linked { return String(localized: "They come from the instructions document under Advanced settings; remove it there to write them here.") }
        if current == nil { return String(localized: "After you create it, the bot introduces itself and asks what you want it for, then sets itself up from your answers.") }
        return nil
    }

    // MARK: Engines

    var connection: some View {
        PageSection(title: String(localized: "Connection"), footer: hint) {
            MenuRow(label: String(localized: "Connection"), value: engineName(engine)) {
                ForEach(engines, id: \.id) { choice in
                    MenuChoice(title: choice.name, picked: engine == choice.id) { pick(choice.id) }
                }
            }
            if let listed {
                RowDivider()
                ModelPicker(api: api, engine: listed, account: account, model: $model, effort: $effort)
            } else if engine == "codezal" {
                RowDivider()
                TextRow(title: String(localized: "Model"), text: $model, capitalization: .never)
                RowDivider()
                PageRow(label: String(localized: "With its provider: openrouter/moonshotai/kimi-k2"))
            }
        }
    }

    /// The engine whose models the picker lists: none for codezal, whose model is written with its provider, and
    /// none for a script.
    var listed: String? {
        switch engine {
        case "codezal", "script": nil
        case "": "claude"
        default: engine
        }
    }

    /// What the server offers: Claude and Codex always, the other coding agents when they are installed, the server's
    /// default for a new bot, and the engine the bot has already when it is none of these.
    var engines: [EngineChoice] {
        var list: [EngineChoice] = []
        if current == nil { list.append(EngineChoice(id: "", name: String(localized: "Default"))) }
        list.append(EngineChoice(id: "claude", name: "Claude"))
        list.append(EngineChoice(id: "codex", name: "Codex"))
        // Another agent runs commands as the server's user, so only the bot's owner puts a bot on one.
        if mine { list += agents.filter(\.installed).map { EngineChoice(id: $0.id, name: $0.name) } }
        if !engine.isEmpty, !list.contains(where: { $0.id == engine }) { list.append(EngineChoice(id: engine, name: engineName(engine))) }
        return list
    }

    func engineName(_ id: String) -> String {
        switch id {
        case "": String(localized: "Default")
        case "claude": "Claude"
        case "codex": "Codex"
        case "codezal": "Codezal"
        case "script": String(localized: "Script")
        default: agents.first { $0.id == id }?.name ?? id
        }
    }

    var hint: String {
        switch engine {
        case "": String(localized: "The connection this server uses by default: Claude, through the Claude login in Settings → Providers.")
        case "claude": String(localized: "Uses the Claude login in Settings → Providers.")
        case "codex": String(localized: "Uses the Codex login on the server, through Settings → Providers.")
        case "codezal": String(localized: "Runs on a provider's API key from Settings → Providers; write the model with its provider.")
        case "script": String(localized: "A scripted bot for trying the app; it writes back what it is sent.")
        default: String(localized: "A coding agent installed on the server, with its own login there.")
        }
    }

    /// The accounts the bot can run on with the engine picked; none while there is nothing to choose.
    var choosable: [AiAccountInfo] { OrbKit.accounts(accounts, for: engine.isEmpty ? "claude" : engine) }

    /// Another engine lists other models, so the model and effort written for the old one go; one that cannot ask
    /// takes the bot still to be made back to full access.
    func pick(_ id: String) {
        guard id != engine else { return }
        engine = id
        model = ""
        effort = ""
        // Its accounts are those of its own service; back on the bot's engine, the ones it has are kept.
        let same = current.map { ($0.engine ?? "claude") == id } ?? false
        account = same ? current?.account ?? "" : ""
        backups = same ? current?.backupAccounts ?? [] : []
        if !canAsk(id) || (approvalMode == "plan" && !canPlan(id)) { approvalMode = "" }
    }

    // MARK: Pause and archive

    /// Pausing is the phone's here, where the desktop pauses from its list; archiving goes at once, as there.
    func pauseAndArchive(_ bot: Bot) -> some View {
        PageSection(footer: paused ? String(localized: "Its current work stopped and its routines are skipped; what you write starts again when you resume it.") : nil) {
            ToggleRow(label: String(localized: "Paused"), isOn: $paused)
            if mine, bot.assistant != true {
                RowDivider()
                let archived = bot.archived == true
                PageRow(label: archived ? String(localized: "Restore") : String(localized: "Archive"),
                        symbol: archived ? .archive : .archive) { archive(!archived) }
            }
        }
    }

    func archive(_ on: Bool) {
        guard let id = current?.id else { return }
        Task {
            do {
                let saved = try await api.updateBot(id, UpdateBot(archived: on))
                made = saved
                if on {
                    // An archived bot leaves the list, so its page goes too.
                    done(saved)
                    dismiss()
                } else {
                    said = String(localized: "\(saved.name) was restored.")
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func tell(_ words: String) {
        problem = nil
        said = words
    }

    // MARK: Saving

    var trimmedName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// What is sent: only the fields that differ from the bot as it is.
    var change: UpdateBot {
        var c = UpdateBot()
        guard let was = current else { return c }
        let url = instructionsUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmedName != was.name { c.name = trimmedName }
        if about != (was.description ?? "") { c.description = about }
        // Instructions a document gives change only by taking its text.
        if !linked, url.isEmpty, instructions != (was.instructions ?? "") { c.instructions = instructions }
        if url != (was.instructionsDoc?.url ?? "") { c.instructionsUrl = url }
        // A photo picked is given apart and wins over any face picked before it.
        if photo == nil, avatar != (was.avatar ?? ""), !avatar.isEmpty { c.avatar = avatar }
        if color.lowercased() != (was.color ?? "").lowercased(), !color.isEmpty { c.color = color }
        let engineChanged = engine != (was.engine ?? "claude")
        if engineChanged { c.engine = engine.isEmpty ? "claude" : engine }
        // The server wants the model along with a new engine, even an empty one.
        if engineChanged || model != (was.model ?? "") { c.model = model }
        if effort != (was.effort ?? "") { c.effort = effort }
        if paused != (was.paused ?? false) { c.paused = paused }
        if voice != (was.voice ?? "") { c.voice = voice }
        if mine {
            if group != (was.group ?? "") { c.group = group }
            if reviewer != (was.reviewer ?? "") { c.reviewer = reviewer }
            let dir = projectDir.trimmingCharacters(in: .whitespacesAndNewlines)
            if dir != (was.projectDir ?? "") { c.projectDir = dir }
            if account != (was.account ?? "") { c.account = account }
            if backups != (was.backupAccounts ?? []) { c.backupAccounts = backups }
            // One whose backups are all taken off keeps no share; one that had none is left as it is.
            if !backups.isEmpty || was.backupAccounts?.isEmpty == false {
                let share = backups.isEmpty ? 0 : left
                if share != (was.backupAtLeft ?? 0) { c.backupAtLeft = share }
            }
            if browserProfile != was.browserProfile { c.browserProfile = browserProfile ?? "" }
        }
        return c
    }

    var changed: Bool {
        if !newFolder.isEmpty || photo != nil { return true }
        return current == nil ? !(trimmedName.isEmpty && about.isEmpty && instructions.isEmpty) : change != UpdateBot()
    }

    var ready: Bool { !trimmedName.isEmpty && (current == nil || change != UpdateBot() || !newFolder.isEmpty || photo != nil) }

    func save() {
        busy = true
        problem = nil
        said = nil
        Task {
            defer { busy = false }
            do {
                try await makeFolder()
                if let existing = current {
                    let edit = change
                    var saved = edit == UpdateBot() ? existing : try await api.updateBot(existing.id, edit)
                    made = saved
                    if photo != nil { saved = try await givePhoto(saved.id) }
                    finish(saved)
                } else {
                    try await create()
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// The folder named for the bot is made first; once made it is the one picked, so trying again after a failure
    /// does not make a second.
    func makeFolder() async throws {
        guard mine, !newFolder.isEmpty else { return }
        do {
            group = try await api.newGroup(newFolder).id
            newFolder = ""
        } catch {
            throw ServerError(message: String(localized: "Could not create the folder: \(error.localizedDescription)"))
        }
    }

    func create() async throws {
        let text = instructions.trimmingCharacters(in: .whitespacesAndNewlines)
        let new = CreateBot(
            name: trimmedName,
            group: group.isEmpty ? nil : group,
            avatar: avatar.isEmpty ? nil : avatar,
            color: color.isEmpty ? nil : color,
            description: about.isEmpty ? nil : about,
            instructions: text.isEmpty ? nil : instructions,
            model: model.isEmpty ? nil : model,
            engine: engine.isEmpty ? nil : engine,
            // Without instructions the bot sets itself up by asking what it is for.
            setUp: text.isEmpty ? true : nil
        )
        let created = try await api.createBot(new)
        made = created.bot
        // The server's default engine now has its name, so a later Save does not read it as a change.
        engine = created.bot.engine ?? "claude"
        var warning: String?
        if photo != nil {
            do {
                made = try await givePhoto(created.bot.id)
            } catch {
                warning = String(localized: "The bot was made, but its photo could not be given: \(error.localizedDescription)")
            }
        }
        for after in afterMaking {
            do {
                made = try await api.updateBot(created.bot.id, after)
            } catch {
                if warning == nil {
                    warning = after.approval != nil
                        ? String(localized: "The bot was made with full access: asking first could not be set. Set it on the bot's page before using it. \(error.localizedDescription)")
                        : String(localized: "The bot was made, but its advanced settings could not be saved: \(error.localizedDescription)")
                }
            }
        }
        if let warning {
            // The page stays, on the bot now made, so the person sees what did not take.
            problem = warning
        } else {
            finish(made ?? created.bot)
        }
    }

    /// What a new bot is given right after it is made, as the desktop sends it: the server makes a bot without these.
    /// Asking first goes alone and first, so a setting the server turns down cannot leave a bot meant to ask with full
    /// access.
    var afterMaking: [UpdateBot] {
        let asking = UpdateBot(approval: !approvalMode.isEmpty && canAsk(engine) ? approvalMode : nil)
        let rest = UpdateBot(
            effort: effort.isEmpty ? nil : effort,
            reviewer: reviewer.isEmpty ? nil : reviewer,
            voice: voice.isEmpty ? nil : voice
        )
        return [asking, rest].filter { $0 != UpdateBot() }
    }

    /// Gives the bot the photo picked; once given it no longer waits, so trying again does not send it twice.
    func givePhoto(_ bot: String) async throws -> Bot {
        guard let photo else { throw ServerError(message: String(localized: "The photo could not be read.")) }
        let saved = try await api.setBotPicture(bot, dataURL: photo)
        if let avatar = saved.avatar, let png = dataURLBytes(photo) { pictures?.keep(avatar, png) }
        self.photo = nil
        avatar = saved.avatar ?? avatar
        return saved
    }

    func finish(_ saved: Bot) {
        made = saved
        done(saved)
        dismiss()
    }
}
