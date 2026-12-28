import Foundation

// What the person reads on one of their devices is read on the others: the server keeps how far they read each chat and
// tells it on. The desktop goes by the same rules (`apps/desktop/src/reads.rs`).

/// How far a chat is read: up to the time of a message, by the server's clock.
public struct ReadPoint: Equatable, Sendable {
    public let chat: String
    public let at: Int64
}

extension ChatStore {
    /// What the open chat shows, read by whoever looks at it; none while no chat is on screen.
    public var onScreen: ReadPoint? {
        guard showing, let chat, let last = messages.last else { return nil }
        return ReadPoint(chat: chat, at: last.createdAt)
    }

    /// The server said how far the person has read, on whichever device.
    func heardReads(_ told: ServerMsgChatsRead) {
        for read in told.reads {
            reads[read.chat] = max(reads[read.chat] ?? 0, read.at)
            seen[read.chat] = max(seen[read.chat] ?? 0, read.at)
            if isRead(read.chat) { unread.remove(read.chat) }
        }
    }

    /// Whether the last words bots wrote in `chat`, of those this phone has, were read by what the server said.
    func isRead(_ chat: String) -> Bool {
        guard let read = reads[chat] else { return false }
        let last = messages(of: chat).last { if case .bot = $0.author { true } else { false } }
        return last.map { $0.createdAt <= read } ?? false
    }
}

extension Api {
    /// The person has read `chat` up to `at`, the time of the last message they saw.
    public func readChat(_ chat: String, at: Int64) async throws {
        _ = try await raw("PUT", "/api/chats/\(chat)/read", body: JSONEncoder().encode(ReadChat(at: at)))
    }
}

/// Tells the server what was read on this phone, again when it was not reached: a chat is often left before a
/// connection lost meanwhile is made anew.
@MainActor
public final class ReadReports {
    private let send: @MainActor (String, Int64) async throws -> Void
    private let again: Duration
    /// What the server has yet to be told, at its last.
    private var owed: [String: Int64] = [:]
    private var told: [String: Int64] = [:]
    private var task: Task<Void, Never>?

    public init(again: Duration = .seconds(10), send: @escaping @MainActor (String, Int64) async throws -> Void) {
        self.again = again
        self.send = send
    }

    /// The person looks at `point`; `known` is how far the server said the chat is read.
    public func read(_ point: ReadPoint, known: Int64?) {
        guard point.at > max(told[point.chat] ?? 0, known ?? 0) else { return }
        told[point.chat] = point.at
        owed[point.chat] = point.at
        if task == nil { task = Task { await report() } }
    }

    /// The phone left the server.
    public func stop() {
        owed = [:]
        task?.cancel()
        task = nil
    }

    private func report() async {
        while let (chat, at) = owed.first {
            do {
                try await send(chat, at)
            } catch let refusal as ServerError where (400..<500).contains(refusal.status) {
                // The chat is gone, or the server is from before this: asked again it would say the same.
            } catch {
                try? await Task.sleep(for: again)
                if Task.isCancelled { return }
                continue
            }
            if Task.isCancelled { return }
            if owed[chat] == at { owed[chat] = nil }
        }
        task = nil
    }
}
