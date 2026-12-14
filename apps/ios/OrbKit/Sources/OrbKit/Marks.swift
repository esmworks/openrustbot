import Foundation

/// The words before a mark line's name.
public enum MarkWords: Sendable, Equatable {
    case runGoing
    case runDone
    case routineCreated
    case routineUpdated
    case routineDeleted
    case routineStopped
    /// A message between this chat's bot and another, drawn as a line that counts the messages of the ask and opens
    /// in place to show them.
    case exchange
}

/// Which messages of a chat draw a line for what happened in it rather than a bubble for what was said
/// (`ChatEvent`), and the words of each line. Every function reads the saved messages of one chat, so they can be
/// tested without a store or a screen.
public enum Marks {
    /// Whether `m` draws a line. `shown` holds the routine runs and the exchanges whose line is drawn already: a later
    /// step of the same run draws nothing, nor does an answer from a bot this chat asked, which the line of the ask
    /// counts, nor an event this app does not know.
    public static func draws(_ m: ChatMessage, shown: inout Set<String>) -> Bool {
        switch m.event {
        case .routineRun(let r): return shown.insert(r.run).inserted
        case .botMessage(let b):
            let asked = "asked:\(b.chat)"
            if b.sent { shown.insert(asked) } else if shown.contains(asked) { return false }
            return true
        case .unknown, nil: return false
        default: return true
        }
    }

    /// The ids of the messages in `messages` that draw a line.
    public static func lines(_ messages: [ChatMessage]) -> Set<String> {
        var shown: Set<String> = []
        var ids: Set<String> = []
        for m in messages where m.event != nil && draws(m, shown: &shown) { ids.insert(m.id) }
        return ids
    }

    /// Whether the run that `messages[at]` started still goes: the chat has a turn running and no bot has answered since.
    public static func runGoing(_ messages: [ChatMessage], at: Int, live: Bool) -> Bool {
        guard live else { return false }
        return !messages.dropFirst(at + 1).contains { if case .bot = $0.author { true } else { false } }
    }

    /// The messages of one ask in an exchange, the chat in which another bot writes to `own`: the last message that
    /// bot wrote there at or before `at`, the time of the line that tells of it (the ask is saved before its line), and
    /// what came after it until that bot wrote there again. An exchange holds every ask between the two, so a line
    /// shows only its own.
    public static func ask(_ messages: [ChatMessage], own: String, at: Int64) -> ArraySlice<ChatMessage> {
        func asks(_ m: ChatMessage) -> Bool {
            if m.event == nil, case .bot(let b) = m.author { b.id != own } else { false }
        }
        guard let start = messages.lastIndex(where: { $0.createdAt <= at && asks($0) }) else { return [] }
        let end = messages[(start + 1)...].firstIndex(where: asks) ?? messages.endIndex
        return messages[start..<end]
    }

    /// What the bots said in an ask: their messages with words, not lines from the server.
    public static func said(_ messages: ArraySlice<ChatMessage>) -> [ChatMessage] {
        messages.filter { m in
            guard m.event == nil, case .bot = m.author else { return false }
            return m.parts.contains { if case .text(let t) = $0 { !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty } else { false } }
        }
    }

    /// The words before the name of the line `messages[at]` draws, or none for a message that draws no line.
    public static func words(_ messages: [ChatMessage], at: Int, live: Bool) -> MarkWords? {
        guard messages.indices.contains(at) else { return nil }
        switch messages[at].event {
        case .routineRun: return runGoing(messages, at: at, live: live) ? .runGoing : .runDone
        case .routine(let r):
            switch r.change {
            case .created: return .routineCreated
            case .deleted: return .routineDeleted
            case .stopped: return .routineStopped
            default: return .routineUpdated
            }
        case .botMessage: return .exchange
        case .unknown, nil: return nil
        }
    }

    /// Whether a bot's message names its bot where that is not plain from the chat: in a group, between two bots, or
    /// another bot's words in this bot's chat. `speakers` is how many bots wrote in a chat not listed yet.
    public static func namesBot(chat: Chat?, bot: String, speakers: Int) -> Bool {
        guard let chat else { return speakers > 1 }
        return chat.group != nil || chat.fromBot != nil || chat.bot != bot
    }
}
