import Foundation

/// What a socket brought that the store has not taken yet. The socket is read and its words are decoded off the main
/// thread, and the store takes all that waits at once: after a while away the feed brings hundreds of changes one
/// behind another, and a chat drawn again for each of them left the app looking stuck until the last had come.
final class FeedInbox: Sendable {
    typealias Word = Result<ServerMsg, any Error>

    private let lock = NSLock()
    nonisolated(unsafe) private var waiting: [Word] = []
    nonisolated(unsafe) private var ended: (any Error)?
    /// Rings when something waits; it rings once for all that came since the last look.
    let bell: AsyncStream<Void>
    private let ring: AsyncStream<Void>.Continuation

    init() {
        (bell, ring) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
    }

    /// Reads `ws` until it closes, which is also how the reading is ended.
    func read(_ ws: any FeedSocket) async {
        do {
            while true {
                let data = switch try await ws.receive() {
                case .string(let s): Data(s.utf8)
                case .data(let d): d
                @unknown default: Data()
                }
                let word = Word { try JSONDecoder().decode(ServerMsg.self, from: data) }
                lock.withLock { waiting.append(word) }
                ring.yield()
            }
        } catch {
            lock.withLock { ended = error }
            ring.finish()
        }
    }

    /// Everything that waits, oldest first.
    func take() -> [Word] {
        lock.withLock {
            defer { waiting = [] }
            return waiting
        }
    }

    /// Why the socket closed, once it has.
    var end: (any Error)? { lock.withLock { ended } }
}
