import Foundation

/// Where a chat sits in its bot's list, and what its bot did in it. The rules match the desktop's
/// (`apps/desktop/src/chat_menu.rs`).
public enum ChatPlace {
    /// Whether the chat is out of the list now.
    public static func snoozed(_ c: Chat, now: Int64) -> Bool { (c.snoozedUntil ?? 0) > now }

    /// Whether the chat waits apart from the list: in the archive or out of it until a time.
    public static func away(_ c: Chat, now: Int64) -> Bool { c.archived == true || snoozed(c, now: now) }

    /// A routine's, a task's, a meeting's or a thread's chat goes with them, not from its own menu.
    public static func deletable(_ c: Chat) -> Bool {
        c.routine == nil && c.task == nil && c.meeting == nil && c.threadOf == nil
    }

    /// The times a chat can be put out of the list until: an hour on, tomorrow at nine, and next Monday at nine (a
    /// week on, on a Monday).
    public static func snoozeTimes(now: Date, calendar: Calendar = .current) -> (hour: Date, tomorrow: Date, monday: Date) {
        let nine = DateComponents(hour: 9, minute: 0, second: 0)
        let today = calendar.startOfDay(for: now)
        let next = calendar.date(byAdding: .day, value: 1, to: today) ?? now
        let tomorrow = calendar.date(bySettingHour: 9, minute: 0, second: 0, of: next) ?? next
        var monday = nine
        monday.weekday = 2
        // Searched from the end of today, so a Monday before nine gives the next one and not today's.
        let from = next.addingTimeInterval(-1)
        return (now.addingTimeInterval(3600), tomorrow, calendar.nextDate(after: from, matching: monday, matchingPolicy: .nextTime) ?? tomorrow)
    }
}

/// One turn of the bot in the action log: when it began, what the person asked (none for a routine's run or another
/// bot's message), and the steps it took.
public struct LogTurn: Equatable, Sendable {
    public struct Step: Equatable, Sendable {
        public let name: String
        public let title: String?
        public let status: ToolStatus
    }

    public let at: Int64
    public let asked: String?
    public let steps: [Step]
}

public enum ActionLog {
    /// The turns shown, the newest first.
    static let shown = 30

    /// The turns of `messages` (oldest first) that took a step, the newest first.
    public static func turns(_ messages: [ChatMessage]) -> [LogTurn] {
        var out: [LogTurn] = []
        var asked: (at: Int64, words: String)?
        for m in messages {
            switch m.author {
            case .person:
                asked = (m.createdAt, m.parts.compactMap { if case .text(let t) = $0 { t.text } else { nil } }.joined(separator: " "))
            case .bot:
                let steps: [LogTurn.Step] = m.parts.compactMap {
                    guard case .tool(let t) = $0 else { return nil }
                    let title = t.title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    return LogTurn.Step(name: stepName(t.name), title: title.isEmpty ? nil : t.title, status: t.status)
                }
                // What the person asked is answered once; a later turn without a message of theirs was not asked.
                let by = asked
                asked = nil
                guard !steps.isEmpty else { continue }
                let words = by?.words.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                out.append(LogTurn(at: by?.at ?? m.createdAt, asked: words.isEmpty ? nil : words, steps: steps))
            default: break
            }
        }
        return Array(out.reversed().prefix(shown))
    }

    /// A step's name as a person reads it: this server's own tools by their name, another server's as `server.tool`.
    static func stepName(_ name: String) -> String {
        guard name.hasPrefix("mcp__") else { return name }
        let rest = name.dropFirst(5)
        guard let cut = rest.range(of: "__") else { return name }
        let (server, tool) = (rest[..<cut.lowerBound], rest[cut.upperBound...])
        if server.isEmpty { return name }
        return server == "openrustbot" ? String(tool) : "\(server).\(tool)"
    }
}
