import OrbKit
import Network
import SwiftUI
import UIKit

/// One server's bots, chats and pages, over one connection to it. What the phone kept of the server shows at once, and
/// can be read while the server cannot be reached; the feed then brings what changed since.
struct MainView: View {
    let server: SavedServer
    @Environment(Phone.self) private var phone
    @Environment(\.scenePhase) private var scenePhase
    /// When the app left the screen, until it is back.
    @State private var leftAt: ContinuousClock.Instant?
    /// What the last write kept, so a write that would keep the same is skipped.
    @State private var kept: KeptMark?
    /// The wait before asking the server again while it does not answer; coming back to the screen or to a network
    /// ends it.
    @State private var retry: Task<Void, Never>?
    @State private var store: ChatStore
    @State private var connection: Feed?
    @State private var api: Api
    /// The pictures this server's bots have as faces, fetched once each for every face on its pages.
    @State private var pictures: BotPictures
    /// Tells the server what is read on this phone.
    @State private var reports: ReadReports
    @State private var me: Person?
    @State private var people: [PersonInfo]
    /// The server answered once since this view began, so what is on screen is its own and not only what was kept.
    @State private var reached = false
    @State private var path: [Route] = []
    /// The figures are still running in; each server opened, at the app's start or by a switch, has its own run.
    @State private var running = true
    /// A server that says nothing for this long is not waited on: the list shows as it is.
    @State private var waitedEnough = false
    @State private var suggestions: [SkillSuggestion] = []
    @State private var problem: String?
    /// The idea a new routine's page is filled from; its schedule does not fit in the path.
    @State private var idea: RoutineIdea?

    enum Route: Hashable {
        case chat(String)
        /// What a bot is, who it is shared with and what it remembers.
        case panel(String)
        case settings
        case today
        case tasks
        /// A search of the messages, starting from what was typed.
        case search(String)
        case vault
        /// What bots read of one WhatsApp account.
        case whatsApp(String)
        /// One part of the settings.
        case settingsSection(SettingsSection)
        case account
        /// A bot's editor; none makes a new bot.
        case editBot(String?)
        /// A group chat's name, members and connections; none makes a new one.
        case groupForm(String?)
        /// Who is in a group chat, and what can be done with it.
        case groupPanel(String)
        /// A routine's editor; with no routine, a new one of the bot.
        case routine(bot: String, id: String?)
        /// A new routine of the bot, filled from words the person keeps sending it.
        case routineIdea(bot: String, text: String)
        /// The meetings and their minutes.
        case meetings
        case meeting(String)
        /// Keşfet, on one of its tabs.
        case discover(DiscoverView.Part)
        /// The files, pictures and pages of a bot.
        case library(String)
        /// The pages bots made, saved among the person's apps.
        case apps
    }

    init(server: SavedServer) {
        self.server = server
        let store = ChatStore()
        let kept = StoreCache.load(server: server.id)
        if let kept { store.restore(kept) }
        store.me = kept?.me?.id
        _store = State(initialValue: store)
        _me = State(initialValue: kept?.me)
        _people = State(initialValue: kept?.people ?? [])
        let api = Api(route: Self.route(for: server))
        _api = State(initialValue: api)
        _pictures = State(initialValue: BotPictures(api: api))
        _reports = State(initialValue: ReadReports { chat, at in try await api.readChat(chat, at: at) })
    }

    /// Where the server is: its address, or the relay tunnel, asked again before each request.
    @MainActor static func route(for server: SavedServer, through tunnels: Tunnels = .shared) -> ServerRoute {
        if let endpoint = server.credentials?.endpoint { return ServerRoute(endpoint) }
        let id = server.relayed ?? ""
        let device = UIDevice.current.name
        // Nothing listens there; it stands in until the tunnel names the port.
        let first = Endpoint(base: URL(string: "http://127.0.0.1:9")!, key: "")
        return ServerRoute(first: first, refresh: { try await tunnels.endpoint(server: id, device: device) },
                           lost: { tunnels.dropped($0) })
    }

    /// The opening screen covers the list until the figures are in place and there is a list to show, or a problem to
    /// tell. A chat asked for from outside, by a notice or a link, is shown at once.
    var arriving: Bool {
        path.isEmpty && (running || (!ready && store.problem == nil && !waitedEnough))
    }

    /// The list can be shown: the server answered, or the phone kept what it showed before.
    var ready: Bool { reached || (store.caughtUp && me != nil) }

    /// Whether the person looks after the server, as its owner or an admin.
    var manages: Bool {
        let role = people.first { $0.id == me?.id }?.role
        return role == .owner || role == .admin
    }

    var body: some View {
        NavigationStack(path: $path) {
            BotList(
                store: store,
                api: api,
                me: me,
                people: people,
                server: server.name,
                ready: ready,
                suggestions: suggestions.count,
                problem: problem,
                openBot: open(bot:),
                openChat: { path.append(.chat($0)) },
                showSettings: { path.append(.settings) },
                show: { path.append($0) }
            )
            .toolbar(.hidden, for: .navigationBar)
            // The chats' destination exists from here on, so a chat tapped before it can open now.
            .onAppear { openTapped() }
            .onChange(of: phone.serverLink, initial: true) { openLinked() }
            .onChange(of: me?.id) { openLinked() }
            .navigationDestination(for: Route.self) { route in
                destination(route)
            }
        }
        // Over the whole stack rather than in a chat's destination: a destination is not drawn again when the path
        // changes, and the strip stays in place while one chat is swapped for another under it.
        .botRail(store: store, current: shownBot, enabled: switchesBot) { switchBot($0) }
        .environment(pictures)
        .background { ReadTeller(store: store, reports: reports) }
        .tint(Palette.foreground)
        .overlay {
            if arriving { Arriving { running = false }.transition(.opacity) }
        }
        .animation(.easeOut(duration: 0.25), value: arriving)
        // Back from a chat opened before they arrived, the list is not covered again.
        .onChange(of: path.isEmpty) { if !path.isEmpty { running = false; waitedEnough = true } }
        .task { await connect() }
        // The system's question about notices waits until the figures are in, rather than cover them. The view's own
        // task: one started by hand went on waiting for them after the phone had opened another server.
        .task(id: reached && !running) {
            guard reached, !running else { return }
            await Notices.shared.ask()
            await register()
        }
        .task {
            try? await Task.sleep(for: .seconds(15))
            waitedEnough = true
        }
        // A network back (Wi-Fi after the lift, a tunnel up) makes the waits grown while there was none needless.
        .task {
            for await _ in networkBack() {
                retry?.cancel()
                freshen()
            }
        }
        .onChange(of: Notices.shared.token) { Task { await register() } }
        .onChange(of: Notices.shared.opened) { openTapped() }
        .onChange(of: store.skillSuggestionsChanges) { Task { await refreshSuggestions() } }
        // The person's own name stands under the list, whichever device it was changed on.
        .onChange(of: store.profileChanges) { Task { await refreshCatalog() } }
        .onChange(of: store.peopleChanges) {
            Task {
                guard let now = try? await api.people() else { return }
                let guest = { (list: [PersonInfo]) in list.first { $0.id == me?.id }?.guest == true }
                let turned = guest(people) != guest(now)
                people = now
                // Made a member, or no longer one: the bots and spaces open to them are others now.
                if turned { await refreshCatalog() }
            }
        }
        // What the phone keeps of the server is written when the app leaves the screen, the moment it may be ended.
        .onChange(of: scenePhase) { before, _ in
            // Before anything else asks the server: a request sent over the way that died meanwhile would wait it out.
            if scenePhase == .background { leftAt = .now; store.away() } else if before == .background { store.back(); back() }
            // Only on leaving for the background: `.inactive` comes first, and also for Control Center or a notice
            // pulled down, which end nothing.
            if scenePhase == .background { keep() } else if scenePhase == .active, reached { Task { await Shares.send(server: server, api: api) } }
            if scenePhase == .active {
                Glances.takeUp(server: server, store: store)
                Notices.shared.clearVisible()
                // Back on the screen, the server is asked again now rather than at the end of a wait grown while away.
                retry?.cancel()
                freshen()
            }
        }
        // Also once the feed has caught up and whenever a bot changes: an app ended without leaving the screen first
        // (stopped from Xcode, or by a crash) otherwise opened next time on the bots as they were long before, their
        // old faces in place until the feed swapped them.
        .onChange(of: store.caughtUp) {
            guard store.caughtUp else { return }
            keep()
            // The feed passed over the bots and the rest while it brought the past again; what changed between the
            // server's list and the feed connecting is read now.
            if store.catalogStale { Task { await refreshCatalog() } }
        }
        .onChange(of: store.bots) { if store.caughtUp { keep() } }
        .onAppear { Glances.takeUp(server: server, store: store) }
        .onChange(of: store.unread) { if store.caughtUp { glance() } }
        .onChange(of: Muted.shared.bots) { if store.caughtUp { glance() } }
        // The socket's task outlives the view; a phone that opened another server must not keep this one's connection.
        .onDisappear {
            keep()
            connection?.stop()
        }
    }

    @ViewBuilder func destination(_ route: Route) -> some View {
        switch route {
        case .chat(let id):
            if let me {
                ChatView(
                    store: store, api: api, me: me, people: people,
                    openChat: { path.append(.chat($0)) },
                    switchChat: { put(chat: $0) },
                    newChat: newChat(bot:),
                    openPanel: { path.append(.panel($0)) },
                    openRoutine: openRoutine,
                    open: { path.append($0) },
                    switchBot: { (bot: Bot) in switchBot(bot) },
                    switchesBot: { switchesBot }
                )
                // A chat put in this one's place keeps this view, so it takes the chat the path now ends with.
                .id(store.chat ?? id)
                .onAppear {
                    let shown = shownChat ?? id
                    open(chat: shown)
                    Notices.shared.visibleChat = shown
                }
                .onDisappear {
                    // A chat opened over this one, or back to one under it, keeps the chat shown;
                    // its own appearing has opened it, whichever of the two the stack runs first.
                    guard shownChat == nil else { return }
                    if let chat = store.chat { store.hide(chat: chat) }
                    Notices.shared.visibleChat = nil
                }
            }
        case .panel(let id):
            if let me, let bot = store.bots.first(where: { $0.id == id }) {
                BotPanel(bot: bot, store: store, api: api, me: me, people: people, routines: store.routines.filter { $0.bot == id },
                         openChat: { path.append(.chat($0)) },
                         edit: { path.append(.editBot(id)) },
                         openRoutine: { path.append(.routine(bot: id, id: $0)) },
                         openLibrary: { path.append(.library(id)) },
                         openSource: { source in
                             path.append(.chat(source.chat))
                             store.jumpTo = source.message
                         })
            }
        case .settings:
            SettingsView(open: { path.append($0) }, manages: manages)
        case .settingsSection(let section):
            SettingsSectionPage(section: section, server: server, store: store, api: api, me: me, people: people,
                                open: { path.append($0) }) {
                connection?.stop()
                phone.signOut(server, from: api)
            }
        case .today:
            TodayView(store: store, api: api, openChat: { path.append(.chat($0)) }, openRoutine: openRoutine,
                      openSettings: { path.append(.settingsSection($0)) },
                      makeRoutine: { idea = $0; path.append(.routineIdea(bot: $0.bot, text: $0.text)) })
        case .meetings:
            MeetingsView(store: store, api: api, me: me, open: { path.append(.meeting($0)) })
        case .meeting(let id):
            MeetingPage(store: store, api: api, id: id, openChat: { path.append(.chat($0)) }, deleted: { if case .meeting? = path.last { path.removeLast() } })
        case .tasks:
            TasksView(store: store, api: api, openChat: { path.append(.chat($0)) })
        case .search(let typed):
            SearchView(store: store, api: api, open: { hit in
                path.append(.chat(hit.chat))
                store.jumpTo = hit.message
            }, initial: typed)
        case .vault:
            VaultView(api: api)
        case .whatsApp(let link):
            WhatsAppReading(api: api, link: link)
        case .account:
            OpenRustBotAccountView(helper: ServerByBotSection.helper(among: store.bots, me: me?.id)) { bot, task in askInChat(bot, task) }
        case .editBot(let id):
            BotEditor(store: store, api: api, bot: id.flatMap { b in store.bots.first { $0.id == b } }, me: me, people: people) { _ in }
        case .groupForm(let id):
            if let me {
                GroupForm(store: store, api: api, me: me, people: people, chat: id.flatMap { c in store.chats.first { $0.id == c } }) { made in
                    // The new chat takes the form's place, so back leads to the list.
                    if case .groupForm? = path.last { path.removeLast() }
                    path.append(.chat(made.id))
                }
            }
        case .groupPanel(let id):
            if let me, let chat = store.chats.first(where: { $0.id == id }) {
                GroupPanel(chat: chat, api: api, me: me, edit: { path.append(.groupForm(id)) }, left: { path.removeAll() })
            }
        case .discover(let part):
            if let me {
                DiscoverView(store: store, api: api, me: me, manages: manages, suggestions: suggestions, reload: { await refreshSuggestions() },
                             openChat: { path.append(.chat($0)) }, part: part)
            }
        case .library(let id):
            if let bot = store.bots.first(where: { $0.id == id }) { LibraryView(api: api, bot: bot) }
        case .apps:
            AppsView(store: store, api: api)
        case .routineIdea(let bot, let text):
            RoutineEditor(store: store, api: api, bot: bot, routine: nil, start: (text, idea?.text == text ? idea?.schedule : nil),
                          openChat: { path.append(.chat($0)) }, openRoutine: { swapRoutine($0) })
        case .routine(let bot, let id):
            RoutineEditor(store: store, api: api, bot: bot, routine: id.flatMap { r in store.routines.first { $0.id == r } },
                          openChat: { path.append(.chat($0)) }, openRoutine: { swapRoutine($0) })
            // A copy put in this page's place would otherwise keep the page, and with it what the first routine's
            // page had read and typed.
            .id(id)
        }
    }

    func openRoutine(_ id: String) {
        guard let routine = store.routines.first(where: { $0.id == id }) else { return }
        // What follows the person's work has no page of its own: it shows on the assistant's.
        if routine.isWork { return path.append(.panel(routine.bot)) }
        path.append(.routine(bot: routine.bot, id: id))
    }

    /// A routine opened from another one's page, its copy, takes that page's place in one change of the path:
    /// closing the page and opening the next as two changes left an empty page on screen.
    func swapRoutine(_ id: String) {
        guard let routine = store.routines.first(where: { $0.id == id }) else { return }
        var next = path
        if case .routine = next.last { next.removeLast() }
        next.append(.routine(bot: routine.bot, id: id))
        path = next
    }

    func connect() async {
        if server.credentials != nil, server.credentials?.endpoint == nil {
            store.problem = String(localized: "The address could not be read.")
            return
        }
        // A phone that kept the list opens the feed at once: the feed goes on from the kept rev and needs nothing the
        // state brings, so the list is live a round trip sooner. With nothing kept, the feed waits for the state,
        // which the changes it brings again from before are measured against.
        if store.caughtUp, connection == nil { restart() }
        // Grows while the server does not answer, so a phone left open on a server that is away asks less and less
        // often; spread, so the phones of one server do not all ask in the same instant.
        var wait = 2.0
        while !Task.isCancelled {
            do {
                let before = store.lastRev
                let state = try await api.state()
                store.setCatalog(bots: state.bots, groups: state.groups ?? [], chats: state.chats, routines: state.routines ?? [], places: state.places ?? [])
                me = state.me
                store.me = state.me.id
                people = state.people ?? []
                reached = true
                pictures.retry()
                store.problem = nil
                if connection == nil {
                    restart()
                } else if store.lastRev != before {
                    // The feed brought a change while the state was on its way, which the state may be older than.
                    await refreshCatalog()
                }
                Task { await refreshSuggestions() }
                Task {
                    if let id = await phone.readLinks(of: server.id, from: api, bots: state.bots), let bot = store.bots.first(where: { $0.id == id }) {
                        open(bot: bot)
                    }
                }
                if let tasks = try? await api.tasks() { store.setTasks(tasks) }
                // What was shared to the server while the app was away goes once the server answers.
                await Shares.send(server: server, api: api)
                await CrashWatch.send(to: api)
                return
            } catch {
                if (error as? ServerError)?.unauthorized == true {
                    // A server through openrustbot.com is the account's; signing in again reaches it, so it stays listed.
                    if server.relayed != nil {
                        store.problem = error.localizedDescription
                        return
                    }
                    phone.refused(server)
                    return
                }
                store.problem = error.localizedDescription
                let seconds = spread(wait)
                let nap = Task { _ = try? await Task.sleep(for: .seconds(seconds)) }
                retry = nap
                await nap.value
                retry = nil
                wait = nap.isCancelled ? 2 : min(wait * 2, 30)
            }
        }
    }

    /// Gives the server this phone's notices token, and keeps the entry it made, to take back when the phone leaves.
    func register() async {
        guard reached, let device = await Notices.shared.register(with: api) else { return }
        phone.remember(pushDevice: device, for: server.id)
        // A server the phone left keeps no entry: only the open one's notices are shown, opened with the phone's key.
        for other in phone.list.servers where other.id != server.id {
            guard let id = other.pushDevice, let endpoint = other.credentials?.endpoint else { continue }
            Task {
                try? await Api(endpoint: endpoint).forgetPushDevice(id)
            }
        }
    }

    /// The bots, groups, chats and tasks read again from the server; on a failure the next connection reads them.
    func refreshCatalog() async {
        guard let state = try? await api.state() else { return }
        pictures.retry()
        store.setCatalog(bots: state.bots, groups: state.groups ?? [], chats: state.chats, routines: state.routines ?? [], places: state.places ?? [])
        me = state.me
        store.me = state.me.id
        people = state.people ?? []
        if let tasks = try? await api.tasks() { store.setTasks(tasks) }
        // The list read again can differ while the rev stays: written whatever the mark says.
        keep(always: true)
    }

    /// Writes what the phone keeps of this server, unless it is what the last write kept; `always` writes anyway.
    func keep(always: Bool = false) {
        // A server the phone just left closes this view, which would otherwise write back what leaving it removed.
        guard phone.list.servers.contains(where: { $0.id == server.id }) else { return }
        let snapshot = store.snapshot(me: me, people: people)
        let mark = snapshot.map { KeptMark(rev: $0.lastRev, drafts: $0.drafts, cardAnswers: $0.cardAnswers, me: me, people: people, tasks: $0.tasks, routines: $0.routines) }
        if !always, let mark, mark == kept { return }
        kept = mark
        if let snapshot {
            // The write may still run as the app leaves the screen; the system is asked to wait for it, and told it is
            // over when its time runs out, as a task still held then gets the app ended.
            let held = HeldTask()
            held.id = UIApplication.shared.beginBackgroundTask { held.end() }
            StoreCache.saveInBackground(snapshot, server: server.id) {
                Task { @MainActor in held.end() }
            }
        }
        QuickActions.update(store)
        Shares.publish(server: server, store: store, latestChat: latestChat(of:))
        glance()
    }

    /// Shows the bots and what waits to be read on the widgets and the app's icon.
    func glance() {
        guard phone.list.servers.contains(where: { $0.id == server.id }), phone.current?.id == server.id else { return }
        Glances.publish(server: server, store: store, me: me?.id, latestChat: latestChat(of:))
    }

    /// The skills bots proposed, read again; a server that does not know them has nothing to show.
    func refreshSuggestions() async {
        if let list = try? await api.skillSuggestions() { suggestions = list }
    }

    /// Opens the connections for a server a link asks to connect; the page there takes the link up.
    func openLinked() {
        guard me != nil, phone.serverLink != nil, path.last != .discover(.connections) else { return }
        path = [.discover(.connections)]
    }

    /// A tapped notice's chat, once the bot list is up; until then it waits.
    func openTapped() {
        guard me != nil, let chat = Notices.shared.opened else { return }
        // A chat of another server is not this one's to open.
        guard store.chats.contains(where: { $0.id == chat }) || !reached else { return }
        Notices.shared.opened = nil
        // The chat at the bottom of the stack stays the same view, so the tapped chat is opened here.
        path = [.chat(chat)]
        open(chat: chat)
        Notices.shared.visibleChat = chat
    }

    /// A bot opens on its chat with the latest word, as a messenger does; a bot with none gets one.
    func open(bot: Bot) {
        if let chat = latestChat(of: bot.id) {
            path.append(.chat(chat))
        } else {
            newChat(bot: bot.id)
        }
    }

    /// Opens the bot's chat with `task` written in its field; nothing goes until the person sends it.
    func askInChat(_ bot: Bot, _ task: String) {
        guard let chat = latestChat(of: bot.id) ?? store.chats(of: bot.id).first?.id else { return open(bot: bot) }
        store.addToDraft(task, in: chat)
        path.append(.chat(chat))
    }

    /// The chat whose words the bot's row shows.
    func latestChat(of bot: String) -> String? {
        listedChats(store, bot: bot).first?.id ?? store.chats(of: bot).first?.id
    }

    /// The open chat is the bottom of the stack and with one bot, so another bot's chat can take its place. A thread
    /// or a chat between two bots has a chat under it that back returns to, and is left as it is.
    var switchesBot: Bool {
        guard path.count == 1, let id = shownChat, let chat = store.chats.first(where: { $0.id == id }) else { return false }
        return chat.fromBot == nil
    }

    /// The bot of the chat the path ends with; a group chat has no one bot.
    var shownBot: String? {
        shownChat.flatMap { id in store.chats.first { $0.id == id && $0.group == nil }?.bot }
    }

    /// Another bot's chat in the open one's place, so back still leads to the list.
    func switchBot(_ bot: Bot) {
        if let chat = latestChat(of: bot.id) { put(chat: chat) } else { newChat(bot: bot.id) }
    }

    func newChat(bot: String) {
        Task {
            do {
                let chat = try await api.newChat(bot: bot)
                problem = nil
                if case .chat? = path.last { put(chat: chat.id) } else { path.append(.chat(chat.id)) }
            } catch {
                problem = String(localized: "Could not start a chat: \(error.localizedDescription)")
            }
        }
    }

    /// The chat the path ends with, when it ends with one.
    var shownChat: String? {
        if case .chat(let id)? = path.last { id } else { nil }
    }

    /// Another chat in the open one's place, so back still leads to the list. The stack keeps the view
    /// already at that place rather than building one for the new value, so the chat is opened here.
    func put(chat: String) {
        if path.isEmpty { path.append(.chat(chat)); return }
        path[path.count - 1] = .chat(chat)
        open(chat: chat)
        Notices.shared.visibleChat = chat
    }

    /// The store keeps every chat's messages from the one feed, so opening a chat shows them at once.
    func open(chat: String) {
        store.select(chat: chat)
    }

    /// The connection may have died while the app was away or the network changed: a tunnel lost and waiting to try
    /// again is made anew now, and the feed checks its socket is alive rather than waiting a minute to notice.
    func freshen() {
        if server.relayed != nil { Tunnels.shared.freshen() }
        connection?.check()
    }

    /// Off the screen for more than a moment the system stopped the app, and its connections died without a word. They
    /// are made again at once, while the app is still sliding in, rather than found dead one by one.
    func back() {
        let away = leftAt.map { ContinuousClock.now - $0 } ?? .zero
        leftAt = nil
        guard away >= Feed.away else { return }
        if server.relayed != nil { Tunnels.shared.close() }
        retry?.cancel()
        connection?.check(away: away)
    }

    func restart() {
        connection?.stop()
        let c = Feed(route: api.route, store: store) { [phone, server] in
            if server.relayed == nil { phone.refused(server) }
        }
        connection = c
        c.start()
    }
}

/// What a kept snapshot holds that can change: the server's rev covers everything the feed brought; the drafts,
/// what was filled in on cards, the person, the people, the tasks read from the server and a routine put here before its event change without it.
struct KeptMark: Equatable {
    let rev: UInt64
    let drafts: [String: String]?
    let cardAnswers: [String: CardAnswers]?
    let me: Person?
    let people: [PersonInfo]
    let tasks: [BoardTask]
    let routines: [Routine]
}

/// A background task asked of the system, ended once: when the work is done or when its time runs out.
@MainActor
final class HeldTask {
    var id: UIBackgroundTaskIdentifier = .invalid

    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

/// Each time the phone has a network again after it had none, or moves to another one (Wi-Fi to cellular, a VPN up).
func networkBack() -> AsyncStream<Void> {
    AsyncStream { out in
        let monitor = NWPathMonitor()
        let had = LastPath()
        monitor.pathUpdateHandler = { path in
            let now = (satisfied: path.status == .satisfied, interfaces: path.availableInterfaces.map(\.type))
            // The first report is how things are, not a change.
            if let before = had.value, now.satisfied, !before.satisfied || before.interfaces != now.interfaces { out.yield() }
            had.value = now
        }
        out.onTermination = { _ in monitor.cancel() }
        monitor.start(queue: DispatchQueue(label: "network-watch", qos: .utility))
    }
}

/// The path last reported. Only the monitor's own serial queue reads and writes it.
private final class LastPath: @unchecked Sendable {
    var value: (satisfied: Bool, interfaces: [NWInterface.InterfaceType])?
}
