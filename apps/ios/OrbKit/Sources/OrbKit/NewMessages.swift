import Foundation

/// The first message bots wrote in the open chat since the person last had it on screen. The chat opens on it, so a long
/// answer is read from its start.
public struct FirstNew: Equatable, Sendable {
    public let id: String
    /// The chat starts with it: all of it is new, and no line tells the new from the old.
    public let whole: Bool
}

/// One time the open chat came on screen. What was written after `read`, when it was last seen, and before `opened` is
/// new; what is written while the person looks at it is not. A message of the time away often comes a moment after the
/// chat shows, as the feed connects again, and is told from one written meanwhile by when it was written.
struct Visit {
    let read: Int64
    let opened: Int64

    /// The person's own words end what is new: they answered from another device, having read what came before.
    func firstNew(in messages: [ChatMessage], me: String?) -> FirstNew? {
        let before = messages.prefix { $0.createdAt < opened }
        let own = before.lastIndex { if case .person(let p) = $0.author { p.id == me } else { false } }
        let at = before[(own.map { $0 + 1 } ?? 0)...].firstIndex { m in
            if m.event == nil, m.createdAt > read, case .bot = m.author { true } else { false }
        }
        return at.map { FirstNew(id: messages[$0].id, whole: $0 == 0) }
    }
}

extension ChatStore {
    /// Where the open chat's new messages start. The line stays while the person reads on; coming back to the app moves
    /// it only when something came meanwhile.
    public var firstNew: FirstNew? {
        guard showing else { return nil }
        return visits.reversed().lazy.compactMap { $0.firstNew(in: self.messages, me: self.me) }.first
    }

    /// The app left the screen with this chat open: what comes from now on is not seen as it comes.
    public func away() {
        guard let chat, showing else { return }
        seen[chat] = Self.now
    }

    /// The app is on the screen again, on the chat it was left on.
    public func back() {
        guard let chat, showing, let read = seen[chat] else { return }
        // Only the last visit that found something still has a line to keep.
        let kept = visits.last { $0.firstNew(in: messages, me: me) != nil }
        visits = [kept, Visit(read: read, opened: Self.now)].compactMap { $0 }
    }

    /// The chats left with something unread and when each was last read, to keep on this phone.
    var keptReads: [String: Int64] {
        Dictionary(uniqueKeysWithValues: unread.map { ($0, readUntil($0)) })
    }

    func readUntil(_ chat: String) -> Int64 { seen[chat] ?? newFrom }

    static var now: Int64 { Int64(Date().timeIntervalSince1970 * 1000) }
}
