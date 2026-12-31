import Foundation

/// Where the server is and the key to reach it. The key goes in `Authorization: Bearer`, never in a URL.
public struct Endpoint: Sendable, Equatable {
    public var base: URL
    public var key: String

    public init(base: URL, key: String) {
        self.base = base
        self.key = key
    }
}

public struct ServerError: Error, LocalizedError, Sendable {
    public var message: String
    /// The HTTP status, or 0 when the request never got an answer.
    public var status: Int = 0
    /// Which kind of refusal it was, when the server said.
    public var code: ErrorCode?
    public var errorDescription: String? { message }

    public init(message: String, status: Int = 0, code: ErrorCode? = nil) {
        self.message = message
        self.status = status
        self.code = code
    }

    /// The server no longer knows this device's key: its session was ended or the person removed.
    public var unauthorized: Bool { status == 401 }
}

/// Where a server is now. A server with an address keeps the same one; a server reached through the openrustbot.com relay
/// is at a port of this phone's loopback that changes, with its session, each time the tunnel is made again, so every
/// request asks first.
public final class ServerRoute: @unchecked Sendable {
    private let lock = NSLock()
    private var last: Endpoint
    private let refresh: (@Sendable () async throws -> Endpoint)?
    private let lost: (@Sendable (Endpoint) -> Void)?

    public init(_ endpoint: Endpoint) {
        last = endpoint
        refresh = nil
        lost = nil
    }

    /// `refresh` answers where the server is now, making the way to it again when it is gone. `lost` lets go of the
    /// way when a connection over it went dead, so the next `refresh` makes a new one.
    public init(first: Endpoint, refresh: @escaping @Sendable () async throws -> Endpoint, lost: (@Sendable (Endpoint) -> Void)? = nil) {
        last = first
        self.refresh = refresh
        self.lost = lost
    }

    /// A connection to `endpoint` went dead. A tunnel can die while the phone sleeps and still look up for half a
    /// minute; every request over it would hang that long, so it is made again instead.
    public func dropped(_ endpoint: Endpoint) {
        lost?(endpoint)
    }

    /// The endpoint last known, for what cannot wait, such as a link drawn in a message.
    public var current: Endpoint {
        lock.withLock { last }
    }

    public func resolve() async throws -> Endpoint {
        guard let refresh else { return current }
        let now = try await refresh()
        lock.withLock { last = now }
        return now
    }
}

/// HTTP commands.
public struct Api: Sendable {
    public let route: ServerRoute
    /// Where the server was last reached.
    public var endpoint: Endpoint { route.current }

    public init(endpoint: Endpoint) {
        route = ServerRoute(endpoint)
    }

    public init(route: ServerRoute) {
        self.route = route
    }

    public func state() async throws -> ServerState {
        try await call("GET", "/api/state", body: Optional<SendMessage>.none)
    }

    /// The people on the server.
    public func people() async throws -> [PersonInfo] {
        try await call("GET", "/api/people", body: Optional<SendMessage>.none)
    }

    /// Sends a person's message; `files` are ids from `upload`, and with files the text may be empty. `replyTo` is the
    /// message it answers, which the chat shows above it.
    public func send(chat: String, nonce: String, text: String, files: [String] = [], replyTo: String? = nil) async throws -> Sent {
        try await call("POST", "/api/chats/\(chat)/messages", body: SendMessage(clientNonce: nonce, text: text, files: files.isEmpty ? nil : files, replyTo: replyTo))
    }

    /// Puts one emoji on a bot's message, or with none takes it off.
    public func react(message: String, emoji: String?) async throws {
        _ = try await raw("PUT", "/api/messages/\(message)/reaction", body: try JSONEncoder().encode(Reaction(emoji: emoji)))
    }

    /// Pins a message over its chat, or with none unpins the one there.
    public func pin(chat: String, message: String?) async throws {
        _ = try await raw("PUT", "/api/chats/\(chat)/pin", body: try JSONEncoder().encode(Pin(message: message)))
    }

    /// Deletes a message; the bot does not read one deleted before it answered.
    public func deleteMessage(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/messages/\(id)", body: nil)
    }

    /// The bytes of a file sent in a chat the person is in.
    public func download(file id: String) async throws -> Data {
        try await raw("GET", "/api/files/\(id)", body: nil)
    }

    /// A file a bot names by the path it wrote in `chat`, such as an item's picture on a card.
    public func chatFile(chat: String, path: String) async throws -> Data {
        try await raw("GET", "/api/chats/\(chat)/file", body: nil, query: [URLQueryItem(name: "path", value: path)])
    }

    /// Sends a file for a later message.
    public func upload(name: String, mime: String, data: Data) async throws -> FileInfo {
        let reply = try await raw("POST", "/api/files", body: data, contentType: mime, query: [URLQueryItem(name: "name", value: name)])
        return try JSONDecoder().decode(FileInfo.self, from: reply)
    }

    public func stop(chat: String) async throws {
        _ = try await raw("POST", "/api/chats/\(chat)/stop", body: nil)
    }

    /// Ends work the chat's bot left running in the background; the server then says what is left.
    public func stopBackground(chat: String, work: String) async throws {
        _ = try await raw("POST", "/api/chats/\(chat)/background/\(work)/stop", body: nil)
    }

    public func continueTurn(chat: String) async throws {
        _ = try await raw("POST", "/api/chats/\(chat)/continue", body: nil)
    }

    /// Answers a card: for each question or field, the chosen option ids or the one text written.
    public func answerCard(_ card: String, values: [CardValue]) async throws -> Card {
        try await call("POST", "/api/cards/\(card)/answer", body: AnswerCard(values: values))
    }

    /// Closes a card without answering it.
    public func skipCard(_ card: String) async throws -> Card {
        try await call("POST", "/api/cards/\(card)/skip", body: Optional<EditChat>.none)
    }

    public func newChat(bot: String) async throws -> Chat {
        try await call("POST", "/api/bots/\(bot)/chats", body: EditChat())
    }

    /// A bot's notes, or with no bot the person's own.
    public func notes(bot: String?) async throws -> Notes {
        try await call("GET", bot.map { "/api/bots/\($0)/notes" } ?? "/api/notes", body: Optional<EditChat>.none)
    }

    public func newNote(bot: String?, _ note: NewNote) async throws -> Note {
        try await call("POST", bot.map { "/api/bots/\($0)/notes" } ?? "/api/notes", body: note)
    }

    public func editNote(_ id: String, _ change: EditNote) async throws -> Note {
        try await call("PATCH", "/api/notes/\(id)", body: change)
    }

    public func forgetNote(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/notes/\(id)", body: nil)
    }

    public func updateBot(_ bot: String, _ change: UpdateBot) async throws -> Bot {
        try await call("PATCH", "/api/bots/\(bot)", body: change)
    }

    /// Replaces everyone the bot is shared with.
    public func setShares(bot: String, _ shares: BotShares) async throws -> Bot {
        try await call("PUT", "/api/bots/\(bot)/shares", body: shares)
    }

    /// Shares the bot with whoever has the address, inviting them when they are not on the server.
    public func inviteGuest(bot: String, email: String) async throws -> Bot {
        try await call("POST", "/api/bots/\(bot)/guests", body: InviteGuest(email: email))
    }

    public func newRoutine(bot: String, _ routine: NewRoutine) async throws -> Routine {
        try await call("POST", "/api/bots/\(bot)/routines", body: routine)
    }

    public func editRoutine(_ id: String, _ change: EditRoutine) async throws -> Routine {
        try await call("PATCH", "/api/routines/\(id)", body: change)
    }

    public func deleteRoutine(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/routines/\(id)", body: nil)
    }

    /// Runs a routine now; its answer arrives in the routine's chat.
    public func runRoutine(_ id: String) async throws {
        _ = try await raw("POST", "/api/routines/\(id)/run", body: nil)
    }

    /// The ready-made bots and the catalog's skills, in the app's language.
    public func catalog() async throws -> Catalog {
        try await call("GET", "/api/catalog", body: Optional<EditChat>.none)
    }

    /// The names and descriptions of the skills in a bot's folder.
    public func skills(bot: String) async throws -> [Skill] {
        try await call("GET", "/api/bots/\(bot)/skills", body: Optional<EditChat>.none)
    }

    /// Writes a skill into the bot's folder; `name` is lowercase letters and digits joined by hyphens.
    public func putSkill(bot: String, name: String, description: String, body: String) async throws -> SkillText {
        try await call("PUT", "/api/bots/\(bot)/skills/\(name)", body: PutSkill(description: description, body: body))
    }

    /// The skills bots proposed to the person, which wait for their answer.
    public func skillSuggestions() async throws -> [SkillSuggestion] {
        try await call("GET", "/api/skill-suggestions", body: Optional<EditChat>.none)
    }

    /// Accepts a proposed skill, with the changes the person made to it.
    public func acceptSkillSuggestion(_ id: String, _ edit: AcceptSkillSuggestion = AcceptSkillSuggestion()) async throws -> SkillText {
        try await call("POST", "/api/skill-suggestions/\(id)/accept", body: edit)
    }

    public func dismissSkillSuggestion(_ id: String) async throws {
        _ = try await raw("POST", "/api/skill-suggestions/\(id)/dismiss", body: nil)
    }

    public func providers() async throws -> [Provider] {
        try await call("GET", "/api/providers", body: Optional<EditChat>.none)
    }

    public func setProvider(_ id: String, _ value: SetProvider) async throws -> Provider {
        try await call("PUT", "/api/providers/\(id)", body: value)
    }

    public func deleteProvider(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/providers/\(id)", body: nil)
    }

    public func sessions() async throws -> [ServerSession] {
        let list: ServerSessions = try await call("GET", "/api/sessions", body: Optional<EditChat>.none)
        return list.sessions
    }

    /// Ends this device's own session on the server.
    public func signOut(session: String) async throws {
        _ = try await raw("DELETE", "/api/sessions/\(session)", body: nil)
    }

    /// Trades the code from a QR code for a session of this device's own; needs no key.
    public static func pair(_ code: PairCode, device: String) async throws -> Credentials {
        guard let base = URL(string: code.url) else { throw ServerError(message: "The code's address cannot be read.") }
        let api = Api(endpoint: Endpoint(base: base, key: ""))
        let token: DeviceToken = try await api.call("POST", "/api/sessions/pair", body: PairDevice(code: code.code, device: device))
        return Credentials(url: code.url, token: token.token, session: token.session)
    }

    func call<B: Encodable, T: Decodable>(_ method: String, _ path: String, body: B?) async throws -> T {
        let data = try await raw(method, path, body: try body.map { try JSONEncoder().encode($0) })
        return try JSONDecoder().decode(T.self, from: data)
    }

    /// The language the app shows, as the primary subtag the server's texts are named by (`zh-Hans` is `zh`, `pt-BR`
    /// is `pt`). The server's refusals are shown to the person as they come, so they must be in the language of the
    /// screens around them, not in whatever the phone is set to when the app has no translation for it.
    public static let language = languageCode(Bundle.main.preferredLocalizations.first ?? "en")

    static func languageCode(_ localization: String) -> String {
        let primary = localization.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map { $0.lowercased() }
        return primary ?? "en"
    }

    func raw(_ method: String, _ path: String, body: Data?, contentType: String = "application/json", query: [URLQueryItem] = []) async throws -> Data {
        try await answer(method, path, body: body, contentType: contentType, query: query).0
    }

    /// The server's answer with its headers.
    func answer(_ method: String, _ path: String, body: Data?, contentType: String = "application/json", query: [URLQueryItem] = []) async throws -> (Data, URLResponse) {
        let endpoint = try await route.resolve()
        var url = endpoint.base.appending(path: path)
        if !query.isEmpty, var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            // Everything but the unreserved characters is escaped, so `+`, `&` and `=` in a file name stay its own.
            let unreserved = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~")
            parts.percentEncodedQuery = query
                .map { "\($0.name)=\($0.value?.addingPercentEncoding(withAllowedCharacters: unreserved) ?? "")" }
                .joined(separator: "&")
            url = parts.url ?? url
        }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.setValue(Api.language, forHTTPHeaderField: "Accept-Language")
        if !endpoint.key.isEmpty {
            req.setValue("Bearer \(endpoint.key)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.httpBody = body
            req.setValue(contentType, forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await URLSession.shared.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            let said = try? JSONDecoder().decode(ApiError.self, from: data)
            throw ServerError(message: said?.message ?? "The server answered \(status).", status: status, code: said?.code)
        }
        return (data, response)
    }
}

/// How long the feed waits on the server before it gives a connection up.
struct FeedLimits: Sendable {
    /// How often the feed asks the server for a pong. URLSession answers the server's own pings without telling
    /// `receive()`, so a quiet chat would look the same as a dead connection unless the app asks itself.
    var ping: Duration = .seconds(25)
    /// No message and no pong for this long, and the connection is taken for dead. A connection can die without
    /// closing when the network changes under it (another Wi-Fi network, a VPN switched on or off, the phone asleep);
    /// nothing else ever tells the app, which would show no new message and "working" under a reply that has long
    /// arrived.
    var silence: Duration = .seconds(60)
    /// How long opening may take until the server's first word. Opening can hang the same way.
    var opening: Duration = .seconds(30)
    /// How long `check()` waits for its pong. A live connection answers well within it, even across the relay.
    var probe: Duration = .seconds(4)
    /// Away from the screen for this long, and the connection is taken for dead without asking. The system stops an
    /// app seconds after it leaves the screen, and a tunnel through the relay ends once an end is silent for 10 s.
    var away: Duration = .seconds(10)
}

/// The WebSocket the feed reads, so that a test can stand in for the network.
protocol FeedSocket: AnyObject, Sendable {
    func resume()
    func send(_ text: String) async throws
    func receive() async throws -> URLSessionWebSocketTask.Message
    /// `pong` runs with nil when the server answered.
    func ping(_ pong: @escaping @Sendable ((any Error)?) -> Void)
    func cancel()
    /// The HTTP status the server answered the upgrade with, if it answered.
    var status: Int? { get }
}

final class URLFeedSocket: FeedSocket, @unchecked Sendable {
    let task: URLSessionWebSocketTask

    init(_ request: URLRequest) {
        task = URLSession.shared.webSocketTask(with: request)
        // A message carries all its steps and thoughts, and a long turn's passes the system's 1 MiB. One refused here
        // is sent again at every try, as the feed goes on from the last change it read, so the phone never connects.
        task.maximumMessageSize = 64 << 20
    }

    func resume() { task.resume() }
    func send(_ text: String) async throws { try await task.send(.string(text)) }
    func receive() async throws -> URLSessionWebSocketTask.Message { try await task.receive() }
    func ping(_ pong: @escaping @Sendable ((any Error)?) -> Void) { task.sendPing(pongReceiveHandler: pong) }
    func cancel() { task.cancel(with: .goingAway, reason: nil) }
    var status: Int? { (task.response as? HTTPURLResponse)?.statusCode }
}

/// When one connection last heard from the server, and whether the feed gave it up for its silence.
@MainActor
final class Heard {
    var last: ContinuousClock.Instant?
    var gaveUp = false
}

/// Keeps one WebSocket open, subscribing with `since` = the store's last rev, and reconnects when it drops or goes
/// silent.
@MainActor
public final class Feed {
    let route: ServerRoute
    let store: ChatStore
    let unauthorized: @MainActor () -> Void
    let limits: FeedLimits
    let open: @MainActor (URLRequest) -> any FeedSocket
    /// Whether the server refuses the key, asked over HTTP after a socket failed.
    let refused: @MainActor (Endpoint) async -> Bool
    var task: Task<Void, Never>?
    /// The wait before the next try, while there is one; `wake()` ends it.
    var nap: Task<Void, Never>?
    /// Set by `wake()`: the next wait starts again from the shortest.
    var woken = false
    /// The socket open now, and what it was heard to say, for `check()`.
    var socket: (any FeedSocket)?
    var heard: Heard?
    /// The pong `check()` waits for.
    var probe: Task<Void, Never>?
    /// The question whether the key still works, while it is asked.
    var asking: Task<Bool, Never>?

    /// Away from the screen for this long, a connection is made again rather than asked whether it lives.
    public static let away = FeedLimits().away

    /// `unauthorized` runs once, and the connection stops, when the server no longer takes the key.
    public convenience init(endpoint: Endpoint, store: ChatStore, unauthorized: @escaping @MainActor () -> Void = {}) {
        self.init(route: ServerRoute(endpoint), store: store, unauthorized: unauthorized)
    }

    public convenience init(route: ServerRoute, store: ChatStore, unauthorized: @escaping @MainActor () -> Void = {}) {
        self.init(route: route, store: store, unauthorized: unauthorized, limits: FeedLimits(),
                  open: { URLFeedSocket($0) }, refused: Feed.keyRefused)
    }

    init(
        route: ServerRoute,
        store: ChatStore,
        unauthorized: @escaping @MainActor () -> Void = {},
        limits: FeedLimits,
        open: @escaping @MainActor (URLRequest) -> any FeedSocket,
        refused: @escaping @MainActor (Endpoint) async -> Bool
    ) {
        self.route = route
        self.store = store
        self.unauthorized = unauthorized
        self.limits = limits
        self.open = open
        self.refused = refused
    }

    public func start() {
        guard task == nil else { return }
        task = Task { await run() }
    }

    public func stop() {
        task?.cancel()
        task = nil
        nap?.cancel()
        probe?.cancel()
        asking?.cancel()
    }

    /// Back on the screen, or on a network again: the socket may have died while the app was away, and would be taken
    /// for dead only after `limits.silence`. The server is asked for a pong now, and the socket closed when none comes
    /// within `limits.probe`; a feed waiting to try again tries now. After `away` from the screen for `limits.away` or
    /// longer the socket is not asked but made anew: waiting for a pong that will not come kept the person looking at
    /// old messages.
    public func check(away: Duration = .zero) {
        wake()
        guard let ws = socket, let heard else { return }
        if away >= limits.away {
            probe?.cancel()
            heard.gaveUp = true
            ws.cancel()
            return
        }
        guard heard.last != nil else { return }
        let asked = ContinuousClock.now
        let wait = limits.probe
        probe?.cancel()
        probe = Task { @MainActor in
            ws.ping { error in
                Task { @MainActor in
                    if error == nil { heard.last = .now }
                }
            }
            try? await Task.sleep(for: wait)
            if Task.isCancelled { return }
            if let last = heard.last, last >= asked { return }
            heard.gaveUp = true
            ws.cancel()
        }
    }

    /// Tries again now instead of at the end of the wait, which grows while the server does not answer: the app came
    /// back to the screen, or the phone has a network again. Then the reason the last try failed is likely gone.
    public func wake() {
        woken = true
        nap?.cancel()
        // Asked over a way that died with the socket, it would hold the next try up.
        asking?.cancel()
    }

    /// Whether the server refuses the key; nil when it did not answer within `limits.probe`, or `wake()` came first.
    /// A socket that dies with its tunnel fails at once, but a request over that tunnel hangs for up to a minute.
    func keyRefused(at endpoint: Endpoint) async -> Bool? {
        let ask = Task { await refused(endpoint) }
        asking = ask
        let wait = limits.probe
        let limit = Task {
            try? await Task.sleep(for: wait)
            if !Task.isCancelled { ask.cancel() }
        }
        let answer = await ask.value
        limit.cancel()
        asking = nil
        return ask.isCancelled ? nil : answer
    }

    /// Waits `seconds`, spread, unless `wake()` ends the wait first or came since the last try.
    func pause(_ seconds: Double) async {
        if woken { return }
        let nap = Task { _ = try? await Task.sleep(for: .seconds(spread(seconds))) }
        self.nap = nap
        await nap.value
        self.nap = nil
    }

    /// The next wait after one of `wait`: twice as long, up to 10 s, or the shortest after `wake()`.
    func longer(_ wait: Double) -> Double {
        if woken {
            woken = false
            return 0.5
        }
        return min(wait * 2, 10)
    }

    func run() async {
        var wait = 0.5
        while !Task.isCancelled {
            // A relayed server may be at another port, with another session, after the drop.
            guard let endpoint = try? await route.resolve() else {
                store.connected = false
                await pause(wait)
                wait = longer(wait)
                continue
            }
            var components = URLComponents(url: endpoint.base.appending(path: "/api/ws"), resolvingAgainstBaseURL: false)!
            components.scheme = endpoint.base.scheme == "https" ? "wss" : "ws"
            var req = URLRequest(url: components.url!)
            req.setValue("Bearer \(endpoint.key)", forHTTPHeaderField: "Authorization")
            let ws = open(req)
            let heard = Heard()
            socket = ws
            self.heard = heard
            // Watched from before the subscribe goes out: that send waits on an opening that may never finish.
            let watchdog = watch(ws, heard)
            defer {
                watchdog.cancel()
                probe?.cancel()
                socket = nil
                self.heard = nil
            }
            ws.resume()
            let inbox = FeedInbox()
            do {
                // `receive()` does not end when the task is cancelled; closing the socket ends it.
                try await withTaskCancellationHandler {
                    let sub = ClientMsg.subscribe(ClientMsgSubscribe(since: store.lastRev))
                    try await ws.send(String(decoding: try JSONEncoder().encode(sub), as: UTF8.self))
                    Task.detached(priority: .userInitiated) { await inbox.read(ws) }
                    for await _ in inbox.bell {
                        if Task.isCancelled { return }
                        let words = inbox.take()
                        guard !words.isEmpty else { continue }
                        heard.last = .now
                        store.connected = true
                        store.problem = nil
                        wait = 0.5
                        woken = false
                        store.apply(words)
                        if store.startOver {
                            // What was kept is gone; this socket subscribed from its rev, so a new one asks for all.
                            store.startOver = false
                            ws.cancel()
                            wait = 0
                            return
                        }
                    }
                    if let end = inbox.end { throw end }
                } onCancel: {
                    ws.cancel()
                }
            } catch {
                if Task.isCancelled { return }
                store.connected = false
                ws.cancel()
                // Nothing to check while the next try waits.
                socket = nil
                self.heard = nil
                if heard.gaveUp {
                    // Silence is not a refused key, and asking over a dead route would only hold the reconnect up.
                    store.problem = URLError(.timedOut).localizedDescription
                    route.dropped(endpoint)
                } else {
                    store.problem = error.localizedDescription
                    // A refused upgrade looks like any dropped socket; ask over HTTP whether the key still works.
                    let refusedKey = if ws.status == 401 { true } else { await keyRefused(at: endpoint) }
                    if Task.isCancelled { return }
                    if refusedKey == true {
                        task = nil
                        unauthorized()
                        return
                    }
                    // No answer there either: the way is dead, not only the socket.
                    if refusedKey == nil { route.dropped(endpoint) }
                }
            }
            await pause(wait)
            wait = longer(wait)
        }
    }

    /// Asks the server for a pong every `limits.ping` once it has spoken, and closes the socket when it has said
    /// nothing, message or pong, for `limits.silence` (or `limits.opening` before its first word). Closing ends the
    /// waiting `receive()`, so `run()` reconnects from the last rev and catches up on what it missed.
    func watch(_ ws: any FeedSocket, _ heard: Heard) -> Task<Void, Never> {
        let limits = self.limits
        return Task { @MainActor in
            let clock = ContinuousClock()
            let opened = clock.now
            var nextPing = opened + limits.ping
            while !Task.isCancelled {
                // The continuous clock goes on while the phone sleeps, so a socket that slept through is caught on waking.
                let deadline = heard.last.map { $0 + limits.silence } ?? opened + limits.opening
                if clock.now >= deadline {
                    heard.gaveUp = true
                    ws.cancel()
                    return
                }
                if clock.now >= nextPing {
                    nextPing = clock.now + limits.ping
                    if heard.last != nil {
                        ws.ping { error in
                            guard error == nil else { return }
                            Task { @MainActor in heard.last = .now }
                        }
                    }
                }
                try? await Task.sleep(until: min(deadline, nextPing), clock: clock)
            }
        }
    }

    static func keyRefused(_ endpoint: Endpoint) async -> Bool {
        do {
            _ = try await Api(endpoint: endpoint).raw("GET", "/api/sessions", body: nil)
            return false
        } catch let error as ServerError {
            return error.unauthorized
        } catch {
            return false
        }
    }
}

private struct Reaction: Encodable {
    let emoji: String?
}

private struct Pin: Encodable {
    let message: String?
}

/// `seconds` made a fifth longer or shorter at random: the phones and computers that lost a server together (it
/// restarted, its network dropped) then come back one after another instead of all in the same instant.
public func spread(_ seconds: Double) -> Double {
    seconds * Double.random(in: 0.8...1.2)
}
