// Who is writing in a chat now, and telling the others that the person is. The rules match the desktop's
// (`crates/client/src/store/typing.rs`).
import Foundation

/// Someone writing in a chat, and when they were last said to.
public struct Writer: Equatable, Sendable {
    public let person: Person
    var said: ContinuousClock.Instant
}

extension ChatStore {
    /// How long someone shows as writing after they were last said to be: two of the reports sent while they write, so
    /// one that comes late does not make the line blink.
    static let writerShown: Duration = .seconds(6)

    func heardTyping(_ t: ServerMsgTyping, now: ContinuousClock.Instant = .now) {
        guard t.on else { return stoppedTyping(t.person.id, in: t.chat) }
        var writers = typing[t.chat] ?? []
        if let i = writers.firstIndex(where: { $0.person.id == t.person.id }) {
            writers[i] = Writer(person: t.person, said: now)
        } else {
            writers.append(Writer(person: t.person, said: now))
        }
        typing[t.chat] = writers
        // Nothing says that an app was closed half way through a sentence, so each report ends by itself.
        Task { [weak self] in
            try? await Task.sleep(for: Self.writerShown)
            self?.dropOldTyping()
        }
    }

    func stoppedTyping(_ person: String, in chat: String) {
        guard let writers = typing[chat], writers.contains(where: { $0.person.id == person }) else { return }
        let left = writers.filter { $0.person.id != person }
        typing[chat] = left.isEmpty ? nil : left
    }

    func dropOldTyping(now: ContinuousClock.Instant = .now) {
        let left = typing.compactMapValues { writers in
            let kept = writers.filter { $0.said.duration(to: now) < Self.writerShown }
            return kept.isEmpty ? nil : kept
        }
        // Said to have changed only when it did, so the lists are not drawn again for nothing.
        if left != typing { typing = left }
    }

    /// Whether people besides the person read `chat`, who are told when the person writes in it.
    public func readByOthers(_ chat: String) -> Bool {
        guard let chat = chats.first(where: { $0.id == chat }) else { return false }
        return chat.group.map { !$0.people.isEmpty } ?? (chat.together == true)
    }
}

/// When the server is to be told that the person writes, so that it hears of it now and then and not of every key.
@MainActor
public final class TypingTold {
    /// How often the server is told that the person still writes.
    static let sayEvery: Duration = .seconds(3)
    private var last: (chat: String, at: ContinuousClock.Instant)?

    public init() {}

    /// The person changed what they write in `chat`: what to tell the server now, if anything.
    public func changed(_ chat: String, empty: Bool, now: ContinuousClock.Instant = .now) -> Bool? {
        let said = last?.chat == chat ? last?.at : nil
        if empty {
            guard said != nil else { return nil }
            last = nil
            return false
        }
        if let said, said.duration(to: now) < Self.sayEvery { return nil }
        last = (chat, now)
        return true
    }

    /// The message was sent, which itself ends the writing for the others.
    public func sent() { last = nil }
}

extension Api {
    /// Tells the others who read `chat` that the person writes in it, or stopped without sending.
    public func setTyping(chat: String, _ on: Bool) async throws {
        _ = try await raw("POST", "/api/chats/\(chat)/typing", body: JSONEncoder().encode(SetTyping(on: on)))
    }
}
