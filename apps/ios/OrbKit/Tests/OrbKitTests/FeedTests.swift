import Foundation
import Testing
@testable import OrbKit

/// A socket that hands out what it was given, then waits until it is closed, as a connection that died without
/// closing does.
final class FakeSocket: FeedSocket, @unchecked Sendable {
    private let lock = NSLock()
    private var inbox: [String]
    private var waiting: CheckedContinuation<URLSessionWebSocketTask.Message, any Error>?
    private let answersPings: Bool
    private let fails: Bool
    private(set) var sent: [String] = []
    private(set) var pings = 0
    private(set) var cancelled = false

    /// `fails`: the socket drops at once, as a refused upgrade does.
    init(inbox: [String] = [], answersPings: Bool = false, fails: Bool = false) {
        self.inbox = inbox
        self.answersPings = answersPings
        self.fails = fails
    }

    /// Everything given was handed out, and the next is waited for.
    var isDrained: Bool { lock.withLock { inbox.isEmpty && waiting != nil } }
    var isCancelled: Bool { lock.withLock { cancelled } }
    var pingCount: Int { lock.withLock { pings } }
    var firstSent: String? { lock.withLock { sent.first } }

    func resume() {}

    func send(_ text: String) async throws {
        lock.withLock { sent.append(text) }
    }

    func receive() async throws -> URLSessionWebSocketTask.Message {
        try await withCheckedThrowingContinuation { c in
            lock.withLock {
                if fails {
                    c.resume(throwing: URLError(.badServerResponse))
                } else if cancelled {
                    c.resume(throwing: URLError(.cancelled))
                } else if !inbox.isEmpty {
                    c.resume(returning: .string(inbox.removeFirst()))
                } else {
                    waiting = c
                }
            }
        }
    }

    func ping(_ pong: @escaping @Sendable ((any Error)?) -> Void) {
        let answer = lock.withLock {
            pings += 1
            return answersPings && !cancelled
        }
        if answer { pong(nil) }
    }

    func cancel() {
        let w = lock.withLock {
            cancelled = true
            defer { waiting = nil }
            return waiting
        }
        w?.resume(throwing: URLError(.cancelled))
    }

    var status: Int? { nil }
}

@MainActor
final class Sockets {
    var made: [FakeSocket] = []
    var next: [FakeSocket]

    init(_ next: [FakeSocket]) {
        self.next = next
    }

    func open() -> FakeSocket {
        let s = next.isEmpty ? FakeSocket() : next.removeFirst()
        made.append(s)
        return s
    }
}

@MainActor
struct FeedTests {
    static let hello = #"{"type":"hello","rev":1,"minApp":"0.1.0","serverVersion":"0.1.0"}"#
    static let message = #"{"type":"message","rev":1,"message":{"id":"m1","chat":"c1","author":{"kind":"person","id":"p1","name":"Ada"},"parts":[{"kind":"text","text":"Merhaba"}],"createdAt":1000,"turn":null,"clientNonce":"n1","status":"done"}}"#
    static let limits = FeedLimits(ping: .milliseconds(20), silence: .milliseconds(150), opening: .milliseconds(150))

    func feed(
        _ store: ChatStore,
        _ sockets: Sockets,
        limits: FeedLimits = Self.limits,
        refused: Bool = false,
        unauthorized: @escaping @MainActor () -> Void = {}
    ) -> Feed {
        Feed(
            route: ServerRoute(Endpoint(base: URL(string: "http://feed.invalid")!, key: "k")),
            store: store,
            unauthorized: unauthorized,
            limits: limits,
            open: { _ in sockets.open() },
            refused: { _ in refused }
        )
    }

    func eventually(within: Duration = .seconds(3), _ done: () -> Bool) async -> Bool {
        let end = ContinuousClock.now + within
        while ContinuousClock.now < end {
            if done() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return done()
    }

    @Test func aConnectionThatFallsSilentIsOpenedAgainFromTheLastRev() async throws {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(inbox: [Self.hello, Self.message])])
        let feed = feed(store, sockets)
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { sockets.made.count >= 2 && sockets.made[1].firstSent != nil })
        let first = sockets.made[0]
        #expect(first.isCancelled, "the silent socket is closed")
        #expect(first.pingCount > 0, "the server was asked for a pong before the feed gave up")
        #expect(store.lastRev == 1)
        let sub = try #require(sockets.made[1].firstSent)
        #expect(sub.contains(#""since":1"#), "the new socket asks for what was missed: \(sub)")
    }

    @Test func aConnectionThatNeverOpensIsGivenUp() async {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket()])
        let feed = feed(store, sockets)
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { sockets.made.count >= 2 })
        #expect(sockets.made[0].isCancelled)
        #expect(sockets.made[0].pingCount == 0, "nothing is asked of a socket the server never spoke on")
        #expect(store.problem == URLError(.timedOut).localizedDescription)
    }

    @Test func aQuietConnectionThatAnswersPingsIsKept() async throws {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(inbox: [Self.hello], answersPings: true)])
        // Several silences long, with room for pongs coming late on a busy machine.
        let limits = FeedLimits(ping: .milliseconds(20), silence: .milliseconds(400), opening: .milliseconds(400))
        let feed = feed(store, sockets, limits: limits)
        feed.start()
        defer { feed.stop() }
        try await Task.sleep(for: .milliseconds(1500))
        #expect(sockets.made.count == 1, "a chat with nothing new is not a dead connection")
        #expect(!sockets.made[0].isCancelled)
        #expect(sockets.made[0].pingCount >= 20)
        #expect(store.connected)
    }

    @Test func aRefusedKeyStopsTheFeed() async {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(fails: true)])
        var told = 0
        let feed = feed(store, sockets, refused: true) { told += 1 }
        feed.start()
        #expect(await eventually { told > 0 })
        try? await Task.sleep(for: .milliseconds(700))
        #expect(told == 1)
        #expect(sockets.made.count == 1, "a refused key is not tried again")
    }

    @Test func wakingTriesAgainWithoutWaitingOut() async {
        let store = ChatStore()
        let sockets = Sockets((0..<6).map { _ in FakeSocket(fails: true) })
        let feed = feed(store, sockets)
        feed.start()
        defer { feed.stop() }
        // Two failed tries make the next wait about 2 s.
        #expect(await eventually { sockets.made.count >= 3 })
        try? await Task.sleep(for: .milliseconds(50))
        let made = sockets.made.count
        feed.wake()
        #expect(await eventually(within: .milliseconds(400)) { sockets.made.count > made }, "woken, it does not wait the 2 s out")
    }

    /// Long enough that only `check()` can find the socket dead within a test.
    static let patient = FeedLimits(ping: .seconds(30), silence: .seconds(30), opening: .seconds(30), probe: .milliseconds(150))

    @Test func aSocketThatDiedWhileAwayIsDroppedOnTheCheckAndItsWayLetGo() async {
        let store = ChatStore()
        // Spoke once, then went quiet and answers no ping: the connection died under it.
        let sockets = Sockets([FakeSocket(inbox: [Self.hello]), FakeSocket(inbox: [Self.hello], answersPings: true)])
        let endpoint = Endpoint(base: URL(string: "http://127.0.0.1:5")!, key: "k")
        let dropped = Dropped()
        let feed = Feed(
            route: ServerRoute(first: endpoint, refresh: { endpoint }, lost: { e in Task { @MainActor in dropped.bases.append(e.base) } }),
            store: store,
            limits: Self.patient,
            open: { _ in sockets.open() },
            refused: { _ in false }
        )
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { store.connected })
        feed.check()
        #expect(await eventually { sockets.made.count >= 2 && sockets.made[1].firstSent != nil }, "a new socket comes without waiting out the silence")
        #expect(sockets.made[0].isCancelled)
        #expect(sockets.made[0].pingCount == 1)
        #expect(await eventually { dropped.bases == [endpoint.base] }, "the tunnel it went through is let go")
    }

    @Test func aLiveSocketIsKeptOnTheCheck() async throws {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(inbox: [Self.hello], answersPings: true)])
        let feed = feed(store, sockets, limits: Self.patient)
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { store.connected })
        feed.check()
        try await Task.sleep(for: .milliseconds(500))
        #expect(sockets.made.count == 1)
        #expect(!sockets.made[0].isCancelled)
        #expect(sockets.made[0].pingCount == 1)
        #expect(store.connected)
    }

    @Test func backAfterAWhileTheSocketIsMadeAnewWithoutAskingIt() async {
        let store = ChatStore()
        // It would answer a ping, so only the time away can be why it is closed.
        let sockets = Sockets([FakeSocket(inbox: [Self.hello], answersPings: true), FakeSocket(inbox: [Self.hello], answersPings: true)])
        let feed = feed(store, sockets, limits: Self.patient)
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { store.connected })
        feed.check(away: .seconds(60))
        #expect(await eventually(within: .milliseconds(400)) { sockets.made.count == 2 }, "no pong and no wait comes before the new socket")
        #expect(sockets.made[0].isCancelled)
        #expect(sockets.made[0].pingCount == 0)
    }

    @Test func aQuestionOverADeadWayDoesNotHoldTheNextTryUp() async {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(fails: true), FakeSocket(inbox: [Self.hello], answersPings: true)])
        let endpoint = Endpoint(base: URL(string: "http://127.0.0.1:5")!, key: "k")
        let dropped = Dropped()
        let feed = Feed(
            route: ServerRoute(first: endpoint, refresh: { endpoint }, lost: { e in Task { @MainActor in dropped.bases.append(e.base) } }),
            store: store,
            limits: Self.patient,
            open: { _ in sockets.open() },
            // The request hangs as one over a dead tunnel does, until it is given up.
            refused: { _ in
                try? await Task.sleep(for: .seconds(30))
                return false
            }
        )
        feed.start()
        defer { feed.stop() }
        #expect(await eventually { sockets.made.count == 2 && store.connected })
        #expect(await eventually { dropped.bases == [endpoint.base] }, "the way that did not answer is let go")
    }

    @Test func whatPiledUpIsTakenAtOnceInItsOrder() async {
        let words = (1...200).map { #"{"type":"message","rev":\#($0),"message":{"id":"m\#($0)","chat":"c1","author":{"kind":"person","id":"p1","name":"Ada"},"parts":[],"createdAt":\#($0),"status":"done"}}"# }
        let socket = FakeSocket(inbox: words)
        let inbox = FeedInbox()
        let reading = Task { await inbox.read(socket) }
        #expect(await eventually { socket.isDrained })
        socket.cancel()
        await reading.value
        var rings = 0
        for await _ in inbox.bell { rings += 1 }
        #expect(rings == 1, "one look for all of them")
        let store = ChatStore()
        store.select(chat: "c1")
        store.apply(inbox.take())
        #expect(store.messages.map(\.id) == (1...200).map { "m\($0)" })
        #expect(inbox.take().isEmpty)
        #expect(inbox.end != nil)
    }

    @Test func stoppingClosesTheSocket() async {
        let store = ChatStore()
        let sockets = Sockets([FakeSocket(inbox: [Self.hello], answersPings: true)])
        let feed = feed(store, sockets)
        feed.start()
        #expect(await eventually { store.connected })
        feed.stop()
        #expect(await eventually { sockets.made[0].isCancelled })
        try? await Task.sleep(for: .milliseconds(300))
        #expect(sockets.made.count == 1, "a stopped feed opens nothing more")
    }
}

/// The ways a feed let go of, in order.
@MainActor
final class Dropped {
    var bases: [URL] = []
}
