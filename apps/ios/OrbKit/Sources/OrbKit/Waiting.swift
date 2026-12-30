// The messages a chat's bot has yet to read. The rules match the desktop's (`crates/client/src/store/waiting.rs`).

extension ChatStore {
    /// The person's own messages of the open chat that the bot has yet to read, oldest first, each with how it waits.
    public var waitingHere: [(message: ChatMessage, inTurn: Bool)] {
        guard let chat, liveOpen, let now = waiting[chat] else { return [] }
        return messages.compactMap { m in
            guard case .person(let who) = m.author, who.id == me, let w = now.messages.first(where: { $0.id == m.id }) else { return nil }
            return (m, w.inTurn == true)
        }
    }

    /// Whether the turn the chat's messages wait behind does work of its own, such as a routine's run, rather than
    /// answer a person.
    public func waitsBehindOtherWork(_ chat: String) -> Bool { waiting[chat]?.otherWork == true }

    func heardWaiting(_ w: ServerMsgWaiting) {
        waiting[w.chat] = w.messages.isEmpty ? nil : w
    }
}
