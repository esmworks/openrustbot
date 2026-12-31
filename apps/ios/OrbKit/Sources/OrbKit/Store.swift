import Foundation
import Observation

/// The turn being written now.
public struct LiveTurn: Equatable, Sendable {
    public var turn: String
    public var bot: String
    public var parts: [Part]
    /// The file it is writing now, until the call that writes it ends or another begins.
    public var writing: ServerMsgWriting?
    /// The bot sums the conversation up now, and writes nothing until that is done or it goes on.
    public var summingUp = false

    /// The bot went on to words or a step: what it thought before them is over, and a later thought is its own.
    mutating func closeThought() {
        guard case .thought(let p)? = parts.last, p.endedAt == nil else { return }
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        parts[parts.count - 1] = .thought(PartThought(text: p.text, startedAt: p.startedAt, endedAt: now))
    }
}

/// Every chat as the server describes it, the open one shown. The rules match the desktop's store (`crates/client`): `hello`
/// drops the live turn (a snapshot follows); a saved message is kept once by id, replaces the pending copy
/// with its nonce and ends the turn that wrote it; `delta` and `tool` change only the turn they name; a `card`
/// is kept by id and shows in the live turn it belongs to.
@MainActor @Observable
public final class ChatStore {
    public private(set) var chat: String?
    /// The person whose copy this is, which tells their own shared chats from other people's.
    public var me: String?
    /// Every chat's saved messages, oldest first, as the feed brought them: a chat opened shows its own at once,
    /// without the feed brought again from the start.
    private var saved: [String: [ChatMessage]] = [:]
    /// Messages sent from here that the server has not confirmed yet, in any chat.
    private var unconfirmed: [ChatMessage] = []
    /// The last messages of each chat whose sending failed, until they are sent again or turn out to have arrived.
    var unsent: [String: [Unsent]] = [:]
    /// The last of those that turned out to have arrived.
    public internal(set) var arrivedLate: Unsent?
    /// The turn being written in each chat that has one. It changes with every word streamed in; whether a chat has
    /// one at all is kept apart in `running`, so a view that only asks that is not drawn again for each word.
    private var lives: [String: LiveTurn] = [:] {
        didSet {
            let now = Set(lives.keys)
            if now != running { running = now }
            let before = lives.compactMapValues { live -> LiveTurn? in
                live.parts.lastIndex { if case .message = $0 { true } else { false } }
                    .map { LiveTurn(turn: live.turn, bot: live.bot, parts: Array(live.parts[...$0])) }
            }
            if before != earlier { earlier = before }
        }
    }
    /// What each chat's running turn wrote before the last message that came while it ran, which is drawn among the
    /// saved messages; kept apart as `running` is, since it seldom changes.
    private(set) var earlier: [String: LiveTurn] = [:]
    /// The chats a turn is being written in.
    private var running: Set<String> = []
    /// The open chat's saved messages, oldest first.
    public var messages: [ChatMessage] { chat.flatMap { saved[$0] } ?? [] }
    /// The open chat's messages sent from here that the server has not confirmed yet.
    public var pending: [ChatMessage] { unconfirmed.filter { $0.chat == chat } }
    /// The turn being written in the open chat.
    public var live: LiveTurn? { chat.flatMap { lives[$0] } }
    /// Any chat's saved messages, oldest first: a line of two bots shows what they wrote in theirs.
    public func messages(of chat: String) -> [ChatMessage] { saved[chat] ?? [] }
    /// Whether a turn is being written in `chat`.
    public func isLive(_ chat: String) -> Bool { running.contains(chat) }
    /// Whether a turn is being written in the open chat; unlike `live`, it does not change with each word.
    public var liveOpen: Bool { chat.map { running.contains($0) } ?? false }
    /// The highest rev applied; sent as `since` on the next connection.
    public private(set) var lastRev: UInt64?
    /// The oldest app version the server talks to, from its last `hello`.
    public private(set) var minApp: String?
    /// What was kept turned out to be from another history; the feed subscribes again from the start.
    var startOver = false
    public private(set) var decodeErrors: [String] = []
    /// The server's bots, groups (in sidebar order) and chats; `GET /api/state` fills them, events keep them current.
    public private(set) var bots: [Bot] = []
    public private(set) var groups: [Group] = []
    public private(set) var chats: [Chat] = []
    public private(set) var routines: [Routine] = []
    /// The work each chat's bot left running in the background, by chat id, as the server last said.
    public private(set) var background: [String: [BackgroundWork]] = [:]
    /// How much of each plan is used, by the account it belongs to.
    public private(set) var plans: [String: PlanUsage] = [:]
    /// The bots' own computers as last heard, by bot; one the server said nothing of is not here.
    public internal(set) var computers: [String: ComputerState] = [:]
    /// Who writes in each chat now besides the person, by chat id, the one who began first ahead (`Typing.swift`).
    public internal(set) var typing: [String: [Writer]] = [:]
    /// The messages each chat's bot has yet to read, by chat id, as the server last said (`Waiting.swift`).
    var waiting: [String: ServerMsgWaiting] = [:]
    /// The person's tasks on the board; `GET /api/tasks` fills them, events keep them current.
    public private(set) var tasks: [BoardTask] = []
    /// A message a search found, for the chat to bring into view once it opens; the chat clears it.
    public var jumpTo: String?
    /// What was written and not sent in each chat left, by chat id: it comes back when the chat is opened again, and
    /// is kept on the phone with the rest (`StoreSnapshot`), so an app ended meanwhile loses none of it.
    private var drafts: [String: String] = [:]
    /// What was filled in on each waiting card and not sent, by card id (`CardAnswers.swift`).
    var cardAnswers: [String: CardAnswers] = [:]
    /// Where the person keeps each bot, by bot id: pinned among the large faces at the top or not, and its order.
    /// A bot not named here is unpinned and comes after the placed ones.
    public private(set) var places: [String: BotPlace] = [:]
    /// The cards of every chat, by id; a `card` part names one.
    public private(set) var cards: [String: Card] = [:]
    /// How many times the skills bots proposed changed since this store began; a screen that shows them reads
    /// `GET /api/skill-suggestions` again when it moves.
    public private(set) var skillSuggestionsChanges = 0
    /// How many times the server said the person's connections changed: a sign-in ends in the browser, where the app
    /// does not hear it. A screen that shows them reads `GET /api/connections` again when it moves.
    public private(set) var connectionsChanges = 0
    /// How many times the server said the person's profile changed, here or on another device.
    public private(set) var profileChanges = 0
    /// How many times the list of people may have changed: the server said so, or the feed connected, as what it said
    /// while the phone was away is not said again. A screen that shows them reads `GET /api/people` when it moves.
    public private(set) var peopleChanges = 0
    /// How many times what the person hears of may have changed, on this phone or elsewhere: the server said so, or the
    /// feed connected, as what it said while the phone was away is not said again. A screen that shows it reads
    /// `GET /api/push` when it moves.
    public private(set) var noticeChoicesChanges = 0
    public var connected = false
    public var problem: String?
    /// The newest message in each chat that a list can show a line of, so a bot's row says what was last written. The
    /// feed brings every chat's messages.
    public private(set) var latest: [String: ChatMessage] = [:]
    /// The chats a bot wrote in, other than the open one, since the app started.
    public internal(set) var unread: Set<String> = []
    /// How far the server said each chat is read, on whichever of the person's devices (`Reads.swift`).
    public internal(set) var reads: [String: Int64] = [:]
    /// What the feed brings again on connecting was there before the app started, and is not new.
    private let started: Int64
    /// When each chat was last on screen: the feed brings it again on every chat opened, and a message seen is not new.
    var seen: [String: Int64] = [:]
    /// What was written after this is new in a chat not seen yet: when the app started, or the last words it had kept
    /// from before, as what the feed brings after those came while the app was not running.
    private(set) var newFrom: Int64
    /// The times the open chat came on screen that may still have new messages to show (`NewMessages.swift`).
    var visits: [Visit] = []
    /// The open chat is on screen; a bot's words in it while it is not are new.
    private(set) var showing = false
    /// The feed has brought, once, everything saved up to when it connected: until then `latest` holds older lines.
    public private(set) var caughtUp = false
    /// The server's `rev` when the feed connected; the saved changes up to it come first.
    private var connectedAt: UInt64?

    public init(now: Date = Date()) {
        started = Int64(now.timeIntervalSince1970 * 1000)
        newFrom = started
    }

    public func select(chat: String) {
        let now = Self.now
        // The chat on screen may be opened again as its view changes; it is the same visit.
        if chat != self.chat || !showing { visits = [Visit(read: readUntil(chat), opened: now)] }
        if let left = self.chat, showing { seen[left] = now }
        seen[chat] = now
        unread.remove(chat)
        showing = true
        self.chat = chat
    }

    /// Chats with words that came while the app was not running, which the feed brings without saying they are new.
    public func markUnread(_ waiting: Set<String>) {
        unread.formUnion(waiting.filter { ($0 != chat || !showing) && !isRead($0) })
    }

    /// The open chat went off screen: what a bot writes in it from now on is new.
    public func hide(chat: String) {
        guard chat == self.chat, showing else { return }
        showing = false
        seen[chat] = Int64(Date().timeIntervalSince1970 * 1000)
    }

    private func advance(_ rev: UInt64) {
        lastRev = max(lastRev ?? 0, rev)
        if let at = connectedAt, rev >= at { caughtUp = true }
    }

    /// A change to the bots, groups, chats, routines, places or tasks was passed over while the feed brought again
    /// what was saved before it connected; the app reads them once more from the server when the feed has caught up.
    public private(set) var catalogStale = false

    /// Moves the rev on and says whether this change is one the feed is bringing again from before it connected. The
    /// bots and the rest were read from the server just before, newer than any of those: applied, a phone starting
    /// from nothing showed each bot's first face, then every later one, until the feed reached the present.
    private func replaying(_ rev: UInt64) -> Bool {
        advance(rev)
        guard connectedAt != nil, !caughtUp else { return false }
        catalogStale = true
        return true
    }

    /// A bot's chats, newest first as the server keeps them in order of making.
    /// A meeting's chat lives on the meetings page and a thread's as a line in the chat it came from, so neither is listed.
    /// A chat in which another bot writes to this one opens from the line that names it, not as the bot's own.
    /// What follows the person's work writes in the bot's main chat, so the chat made with it is left out while it is
    /// empty. With the main chat archived, or linked to a chat app, the server writes the reports there, and it is listed.
    public func chats(of bot: String) -> [Chat] {
        let work = routines.first { $0.bot == bot && $0.followsWork == true && latest[$0.chat] == nil }?.chat
        return chats.filter { $0.id != work }.filter { $0.bot == bot && $0.meeting == nil && $0.threadOf == nil && $0.group == nil && $0.fromBot == nil }.reversed()
    }

    /// What was written and not sent, by chat, to keep on this phone.
    var keptDrafts: [String: String] { drafts }

    /// A chat the phone was given in an answer, before the server's message about it arrives.
    public func putChat(_ chat: Chat) {
        upsert(&chats, chat) { $0.id }
    }

    /// A bot or a group the phone was given in an answer, before the server's message about it arrives.
    public func putBot(_ bot: Bot) {
        upsert(&bots, bot) { $0.id }
    }

    public func putGroup(_ group: Group) {
        upsert(&groups, group) { $0.id }
        groups.sort { $0.position < $1.position }
    }

    /// The chats are read as far as they go, without being opened.
    public func markRead(_ chats: [String]) {
        let now = Self.now
        for chat in chats {
            unread.remove(chat)
            seen[chat] = now
        }
    }

    /// The chat shows as new until it is opened again.
    public func showAsNew(_ chat: String) {
        unread.insert(chat)
    }

    /// Every chat's saved messages, to keep on this phone.
    var savedMessages: [String: [ChatMessage]] { saved }

    /// What was kept on this phone, shown until the feed brings what changed since. The feed then goes on from its
    /// rev; `latest` is read again from the messages, and the chats count as caught up so they show at once.
    public func restore(_ s: StoreSnapshot) {
        setCatalog(bots: s.bots, groups: s.groups, chats: s.chats, routines: s.routines, places: s.places)
        tasks = s.tasks
        cards = Dictionary(s.cards.map { ($0.id, $0) }, uniquingKeysWith: { _, last in last })
        saved = s.messages
        latest = [:]
        for (chat, list) in s.messages {
            if let last = list.last(where: \.listable) { latest[chat] = last }
        }
        newFrom = s.messages.values.compactMap(\.last?.createdAt).max() ?? started
        seen.merge(s.reads ?? [:]) { here, _ in here }
        lastRev = s.lastRev
        caughtUp = true
        for (chat, text) in s.drafts ?? [:] where drafts[chat] == nil {
            drafts[chat] = text
        }
        for (card, answers) in s.cardAnswers ?? [:] where cardAnswers[card] == nil && cards[card]?.state == .pending {
            cardAnswers[card] = answers
        }
    }

    public func setTasks(_ list: [BoardTask]) {
        tasks = list
    }

    /// The group chats the person is in, newest first. A group chat belongs to no single bot, so it is listed on its own.
    public var groupChats: [Chat] {
        chats.filter { $0.group != nil }.reversed()
    }

    /// The group the open chat is, if it is one.
    public var openGroup: GroupInfo? {
        chats.first { $0.id == chat }?.group
    }

    /// The threads a bot opened from `chat`, the ones working first, then the newest.
    public func threads(of chat: String) -> [Chat] {
        let all = chats.filter { $0.threadOf == chat }.reversed() as [Chat]
        return all.filter { $0.runningTurn != nil } + all.filter { $0.runningTurn == nil }
    }

    /// A routine the phone was given in an answer, before the server's message about it arrives.
    public func putRoutine(_ routine: Routine) {
        upsert(&routines, routine) { $0.id }
    }

    public func setCatalog(bots: [Bot], groups: [Group], chats: [Chat], routines: [Routine] = [], places: [BotPlace] = []) {
        self.bots = bots
        self.groups = groups.sorted { $0.position < $1.position }
        self.chats = chats
        self.routines = routines
        self.places = Dictionary(places.map { ($0.bot, $0) }, uniquingKeysWith: { _, last in last })
        catalogStale = false
    }

    public func isPinned(_ bot: String) -> Bool {
        places[bot]?.pinned == true
    }

    /// `bots` in the person's order: the placed ones by their position, then the rest as they came.
    public func inOrder(_ bots: [Bot]) -> [Bot] {
        bots.enumerated()
            .sorted { a, b in
                let (x, y) = (places[a.element.id]?.position ?? .max, places[b.element.id]?.position ?? .max)
                return x != y ? x < y : a.offset < b.offset
            }
            .map(\.element)
    }

    /// The open chat's waiting cards that none of the messages shown holds: its turn is older than the messages
    /// loaded, or folded away above them, or its part has not come. They are shown after the messages, as the bot
    /// waits on them all the same.
    public func unplacedCards(shown: [ChatMessage]) -> [Card] {
        var placed = Set<String>()
        for parts in shown.map(\.parts) + [live?.parts ?? []] {
            for case .card(let c) in parts { placed.insert(c.id) }
        }
        return cards.values
            .filter { $0.chat == chat && $0.state == .pending && !placed.contains($0.id) }
            .sorted { ($0.createdAt, $0.id) < ($1.createdAt, $1.id) }
    }

    /// The version the server asks for when `mine` is older than the oldest it talks to; then the app must be
    /// updated before it works with that server.
    public func needsNewerApp(_ mine: String) -> String? {
        guard let minApp, versionOlder(mine, minApp) else { return nil }
        return minApp
    }

    /// The card that waits for an answer in the chat; what is written there answers it.
    public var waitingCard: Card? {
        cards.values.first { $0.chat == chat && $0.state == .pending }
    }

    public func addPending(_ message: ChatMessage) {
        unconfirmed.append(message)
    }

    public func dropPending(nonce: String) {
        unconfirmed.removeAll { $0.clientNonce == nonce }
    }

    /// The turn of the last message, when it ended interrupted and nothing runs now: "Continue" applies to it.
    public var resumableTurn: String? {
        guard !liveOpen, let last = messages.last, last.status == .interrupted else { return nil }
        return last.turn ?? last.id
    }

    public func apply(json: Data) {
        do {
            apply(try JSONDecoder().decode(ServerMsg.self, from: json))
        } catch {
            decodeErrors.append("\(error)")
        }
    }

    /// Everything the feed brought since the last time, in one pass, so the screen is drawn once for all of it. After
    /// a `hello` of another history the rest is left: the feed asks for everything again.
    func apply(_ words: [Result<ServerMsg, any Error>]) {
        for word in words {
            switch word {
            case .success(let event): apply(event)
            case .failure(let error): decodeErrors.append("\(error)")
            }
            if startOver { return }
        }
    }

    public func apply(_ event: ServerMsg) {
        switch event {
        case .hello(let h):
            minApp = h.minApp.isEmpty ? nil : h.minApp
            peopleChanges += 1
            noticeChoicesChanges += 1
            lives = [:]
            background = [:]
            plans = [:]
            computers = [:]
            waiting = [:]
            typing = [:]
            if let kept = lastRev, h.rev < kept {
                // The server's history ends before what this phone kept, so what it kept came from another one (a
                // reset data folder, another server at the address). The messages go; the feed asks for all again.
                saved = [:]
                latest = [:]
                cards = [:]
                unread = []
                reads = [:]
                lastRev = nil
                caughtUp = false
                connectedAt = nil
                startOver = true
                return
            }
            connectedAt = h.rev
            if h.rev <= lastRev ?? 0 { caughtUp = true }
        case .message(let m):
            advance(m.rev)
            let msg = m.message
            if msg.listable, (latest[msg.chat]?.createdAt ?? .min) <= msg.createdAt { latest[msg.chat] = msg }
            if msg.chat != chat || !showing, case .bot = msg.author, msg.createdAt > max(started, seen[msg.chat] ?? 0) {
                unread.insert(msg.chat)
            }
            if let nonce = msg.clientNonce {
                unconfirmed.removeAll { $0.clientNonce == nonce }
                settleUnsent(nonce: nonce, in: msg.chat)
            }
            if let turn = msg.turn, lives[msg.chat]?.turn == turn { lives[msg.chat] = nil }
            var list = saved[msg.chat] ?? []
            if let i = list.firstIndex(where: { $0.id == msg.id }) {
                list[i] = msg
            } else {
                // What they wrote came: they no longer write it.
                if case .person(let p) = msg.author { stoppedTyping(p.id, in: msg.chat) }
                list.append(msg)
                if let last = list.dropLast().last, last.createdAt > msg.createdAt { list.sort { $0.createdAt < $1.createdAt } }
            }
            saved[msg.chat] = list
        case .turnStarted(let t):
            lives[t.chat] = LiveTurn(turn: t.turn, bot: t.bot, parts: [])
        case .delta(let d):
            guard var l = lives[d.chat], l.turn == d.turn else { return }
            l.summingUp = false
            l.closeThought()
            TurnPieces.add(d.text, to: &l.parts)
            lives[d.chat] = l
        case .tool(let t):
            guard var l = lives[t.chat], l.turn == t.turn else { return }
            if let w = l.writing, w.id != t.id || t.status != .running { l.writing = nil }
            l.closeThought()
            if let i = l.parts.firstIndex(where: { if case .tool(let p) = $0 { p.id == t.id } else { false } }) {
                // A title or an error once said stays; a later word on the call's status does not take it away.
                if case .tool(let p) = l.parts[i] {
                    l.parts[i] = .tool(PartTool(id: p.id, name: p.name, status: t.status, title: t.title ?? p.title, error: t.error ?? p.error))
                }
            } else {
                // A step begun before may end while the bot sums up; a new one says that is over.
                l.summingUp = false
                l.parts.append(.tool(PartTool(id: t.id, name: t.name, status: t.status, title: t.title, error: t.error)))
            }
            lives[t.chat] = l
        case .turnPlaced(let p):
            guard var l = lives[p.chat], l.turn == p.turn else { return }
            TurnPieces.place(p.message, in: &l.parts)
            lives[p.chat] = l
        case .turnSnapshot(let s):
            lives[s.chat] = LiveTurn(turn: s.turn, bot: s.bot, parts: s.parts)
        case .bot(let b):
            guard !replaying(b.rev) else { break }
            upsert(&bots, b.bot) { $0.id }
        case .group(let g):
            guard !replaying(g.rev) else { break }
            upsert(&groups, g.group) { $0.id }
            groups.sort { $0.position < $1.position }
        case .groupDeleted(let g):
            guard !replaying(g.rev) else { break }
            groups.removeAll { $0.id == g.id }
        case .chat(let c):
            guard !replaying(c.rev) else { break }
            upsert(&chats, c.chat) { $0.id }
        case .routine(let r):
            guard !replaying(r.rev) else { break }
            upsert(&routines, r.routine) { $0.id }
        case .routineDeleted(let r):
            guard !replaying(r.rev) else { break }
            routines.removeAll { $0.id == r.id }
        case .botUnshared(let b):
            // The person's chats with it stay, to read.
            guard !replaying(b.rev) else { break }
            bots.removeAll { $0.id == b.id }
        case .card(let c):
            advance(c.rev)
            let card = c.card
            cards[card.id] = card
            if card.state != .pending { cardAnswers[card.id] = nil }
            if var l = lives[card.chat], l.turn == card.turn, !l.parts.contains(.card(PartCard(id: card.id))) {
                l.parts.append(.card(PartCard(id: card.id)))
                lives[card.chat] = l
            }
        case .places(let p):
            guard !replaying(p.rev) else { break }
            for place in p.places { places[place.bot] = place }
        case .task(let t):
            guard !replaying(t.rev) else { break }
            upsert(&tasks, t.task) { $0.id }
        case .taskDeleted(let t):
            guard !replaying(t.rev) else { break }
            tasks.removeAll { $0.id == t.id }
        case .chatsDeleted(let d):
            advance(d.rev)
            chats.removeAll { d.chats.contains($0.id) }
            for gone in d.chats {
                latest[gone] = nil
                unread.remove(gone)
                saved[gone] = nil
                lives[gone] = nil
                background[gone] = nil
                waiting[gone] = nil
                typing[gone] = nil
                drafts[gone] = nil
                unsent[gone] = nil
                seen[gone] = nil
                reads[gone] = nil
            }
            unconfirmed.removeAll { d.chats.contains($0.chat) }
            cards = cards.filter { !d.chats.contains($0.value.chat) }
            cardAnswers = cardAnswers.filter { cards[$0.key] != nil }
        case .messagesDeleted(let d):
            advance(d.rev)
            if let shown = latest[d.chat], d.ids.contains(shown.id) { latest[d.chat] = nil }
            saved[d.chat]?.removeAll { d.ids.contains($0.id) }
        case .skillSuggestionsChanged(let s):
            advance(s.rev)
            skillSuggestionsChanges += 1
        // These are shown and answered on the computer; here only the place in the feed is kept.
        case .instructionSuggestionsChanged(let s):
            advance(s.rev)
        case .noteSuggestionsChanged(let s):
            advance(s.rev)
        case .githubReposChanged(let r):
            advance(r.rev)
        case .behaviourCasesChanged(let c):
            advance(c.rev)
        case .connectionsChanged(let c):
            advance(c.rev)
            connectionsChanges += 1
        case .profileChanged(let c):
            advance(c.rev)
            profileChanges += 1
        case .peopleChanged:
            peopleChanges += 1
        case .noticeChoicesChanged:
            noticeChoicesChanges += 1
        case .thought(let t):
            guard var l = lives[t.chat], l.turn == t.turn else { return }
            l.summingUp = false
            if case .thought(let p)? = l.parts.last, p.endedAt == nil {
                l.parts[l.parts.count - 1] = .thought(PartThought(text: p.text + t.text, startedAt: p.startedAt))
            } else {
                l.parts.append(.thought(PartThought(text: t.text, startedAt: t.at)))
            }
            lives[t.chat] = l
        case .computer(let c):
            heard(computer: c.state)
        case .plan(let p):
            plans[p.account] = p.plan
        case .background(let b):
            background[b.chat] = b.work.isEmpty ? nil : b.work
        case .waiting(let w):
            heardWaiting(w)
        case .writing(let w):
            if lives[w.chat]?.turn == w.turn { lives[w.chat]?.writing = w }
        case .summingUp(let u):
            if lives[u.chat]?.turn == u.turn { lives[u.chat]?.summingUp = u.on }
        case .typing(let t):
            heardTyping(t)
        case .chatsRead(let r):
            heardReads(r)
        case .goal:
            // Goals are set and shown on the computer; here their lines in the chat tell of them, and Stop ends one.
            break
        case .unknown:
            break
        }
    }
}

extension ChatMessage {
    /// Whether a list can show a line of it: it has words, a file, a question or why it failed.
    public var listable: Bool {
        if let error, !error.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return true }
        return parts.contains {
            switch $0 {
            case .text(let t): !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            case .file, .card: true
            default: false
            }
        }
    }
}

private func upsert<T>(_ list: inout [T], _ item: T, id: (T) -> String) {
    if let i = list.firstIndex(where: { id($0) == id(item) }) {
        list[i] = item
    } else {
        list.append(item)
    }
}

extension ChatStore {
    /// Keeps what was written in `chat` and not sent; nothing written keeps nothing. The field of a chat whose card
    /// asks for a secret holds that secret, which is never kept: drafts are written to the phone with the rest.
    public func keepDraft(_ text: String, in chat: String) {
        guard !asksSecret(in: chat) else { return }
        setDraft(text, in: chat)
    }

    func setDraft(_ text: String, in chat: String) {
        drafts[chat] = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }

    /// Whether a card waiting in `chat` asks for a secret, which the app takes in the message field.
    public func asksSecret(in chat: String) -> Bool {
        cards.values.contains { card in
            guard card.chat == chat, card.state == .pending, case .question(let q) = card.spec else { return false }
            return q.questions.count == 1 && q.questions[0].secret == true
        }
    }

    /// Adds `text` to what is kept for `chat`, after what it holds: words that could not be sent from a chat the
    /// person has left since.
    public func addToDraft(_ text: String, in chat: String) {
        let kept = (drafts[chat] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        // Words written as a message, kept even while a card asks for a secret: the chat holds them back until it is
        // answered.
        setDraft(kept.isEmpty ? text : kept + "\n\n" + text, in: chat)
    }

    func keptDraft(of chat: String) -> String? { drafts[chat] }

    /// What was kept for `chat`, taken out: once back in its field it is the field's.
    public func takeDraft(of chat: String) -> String {
        drafts.removeValue(forKey: chat) ?? ""
    }
}

/// Whether version `a` comes before `b`, both `major.minor.patch` (missing parts are 0, a `-pre` or `+build` tail is
/// left out). A version that cannot be read is never older, so a strange one does not lock the app out.
public func versionOlder(_ a: String, _ b: String) -> Bool {
    func parts(_ v: String) -> [Int]? {
        let core = v.trimmingCharacters(in: .whitespaces).drop { $0 == "v" }.split(whereSeparator: { $0 == "-" || $0 == "+" }).first ?? ""
        let numbers = core.split(separator: ".", omittingEmptySubsequences: false).map { Int($0) }
        return numbers.contains(nil) || numbers.isEmpty ? nil : numbers.compactMap { $0 }
    }
    guard var x = parts(a), var y = parts(b) else { return false }
    let n = max(x.count, y.count)
    x += Array(repeating: 0, count: n - x.count)
    y += Array(repeating: 0, count: n - y.count)
    return x.lexicographicallyPrecedes(y)
}
