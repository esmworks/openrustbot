import Foundation

/// What is wrong with a routine's triggers as they are written, so the person is told before anything is sent. The
/// words are the app's.
public enum TriggerProblem: Error, Equatable, Sendable {
    case table, slackChannel, teamsChannel, telegramChat, minutes, whatsAppAccount, whatsAppWait, toolArguments, toolAndPage
}

extension RoutineSettings {
    /// The longest a WhatsApp chat is waited for to go quiet, in seconds.
    public static let whatsAppWaitMax: UInt32 = 600
    /// The most numbers a routine may write to by itself.
    public static let recipientsMax = 20

    /// The settings as they are sent: channel ids without the spaces a paste brings, and a WhatsApp number as its
    /// digits, which is how the server names a chat.
    public var tidied: RoutineSettings {
        var s = self
        let trim = { (t: String) in t.trimmingCharacters(in: .whitespacesAndNewlines) }
        if let slack = s.slack { s.slack?.channel = trim(slack.channel) }
        if let teams = s.teams { s.teams?.channel = trim(teams.channel) }
        if let telegram = s.telegram { s.telegram?.chat = trim(telegram.chat) }
        if let chat = s.whatsapp?.chat {
            let kept = Self.whatsAppChat(chat)
            s.whatsapp?.chat = kept.isEmpty ? nil : kept
        }
        if let tool = s.watchTool, let words = tool.arguments {
            let kept = trim(words)
            s.watchTool?.arguments = kept.isEmpty ? nil : kept
        }
        return s
    }

    /// Why these settings cannot be saved; the server checks them again.
    public var problem: TriggerProblem? {
        if let table, table.table.isEmpty { return .table }
        if let checkTable, checkTable.table.isEmpty { return .table }
        if let slack, !Self.slackChannel(slack.channel) { return .slackChannel }
        if let teams, !teams.channel.hasPrefix("19:") || teams.channel.contains(where: \.isWhitespace) { return .teamsChannel }
        if let telegram, telegram.chat.isEmpty { return .telegramChat }
        if let calendar, (calendar.minutes ?? 0) > 1440 { return .minutes }
        if let whatsapp {
            if whatsapp.link.isEmpty { return .whatsAppAccount }
            if (whatsapp.wait ?? 0) > Self.whatsAppWaitMax { return .whatsAppWait }
        }
        if let watchTool {
            if let words = watchTool.arguments, !words.isEmpty,
               !((try? JSONSerialization.jsonObject(with: Data(words.utf8))) is [String: Any]) { return .toolArguments }
            if let watchUrl, !watchUrl.isEmpty { return .toolAndPage }
        }
        return nil
    }

    static func slackChannel(_ id: String) -> Bool {
        (9...15).contains(id.count) && (id.hasPrefix("C") || id.hasPrefix("G"))
            && id.utf8.allSatisfy { (65...90).contains($0) || (48...57).contains($0) }
    }

    /// A chat as the server keeps it: a number by its digits, without the 00 some write before a country code; a
    /// group's address, or anything else that is no number, as it is.
    static func whatsAppChat(_ given: String) -> String {
        let given = given.trimmingCharacters(in: .whitespacesAndNewlines)
        guard given.allSatisfy({ ("0"..."9").contains($0) || " +-().".contains($0) }) else { return given }
        let digits = given.filter { ("0"..."9").contains($0) }
        return digits.hasPrefix("00") ? String(digits.dropFirst(2)) : digits
    }
}

/// A tool of a connection a routine can watch.
public struct WatchChoice: Equatable, Sendable {
    public let connection: String
    public let tool: String
    /// The connection's name and the tool's title.
    public let label: String

    /// Only tools that read are offered, since nobody looks at the call.
    public static func of(_ connections: [Connection], bot: String) -> [WatchChoice] {
        connections.filter { $0.allBots || ($0.bots ?? []).contains(bot) }.flatMap { c in
            c.tools.filter { $0.enabled && $0.reads == true }.map {
                WatchChoice(connection: c.slug, tool: $0.name, label: "\(c.name) › \($0.title ?? $0.name)")
            }
        }
    }
}
