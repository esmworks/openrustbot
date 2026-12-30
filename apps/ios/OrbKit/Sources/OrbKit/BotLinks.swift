import Foundation

/// Which of the person's bots are one bot on several servers, as far as this phone has seen. A server only knows that
/// its bot has a link; the phone, which is signed in to all of them, keeps which server has which link. What a server
/// has is read again whenever it is the open one.
public struct BotLinks: Codable, Sendable, Equatable {
    public struct Known: Codable, Sendable, Equatable {
        public var link: String
        public var bot: String
        public var name: String

        public init(link: String, bot: String, name: String) {
            self.link = link
            self.bot = bot
            self.name = name
        }
    }

    /// The same bot on another server.
    public struct Elsewhere: Sendable, Equatable, Identifiable {
        public var server: String
        public var link: String
        /// What the bot is called there.
        public var name: String
        public var id: String { server }
    }

    /// The linked bots of each server read so far, by the server's id on this phone.
    public private(set) var known: [String: [Known]] = [:]

    public init() {}

    public mutating func read(_ bots: [LinkedBot], of server: String, names: [String: String]) {
        known[server] = bots.compactMap { b in names[b.bot].map { Known(link: b.link, bot: b.bot, name: $0) } }
    }

    /// A bot that was joined with the ones that have `link`; it is that one alone from here on.
    public mutating func linked(_ bot: String, named name: String, to link: String, on server: String) {
        known[server, default: []].removeAll { $0.bot == bot || $0.link == link }
        known[server]?.append(Known(link: link, bot: bot, name: name))
    }

    /// A server taken off the phone, or one from before links.
    public mutating func forget(_ server: String) { known[server] = nil }

    public mutating func unlinked(_ bot: String, on server: String) { known[server]?.removeAll { $0.bot == bot } }

    public func link(of bot: String, on server: String) -> String? {
        known[server]?.first { $0.bot == bot }?.link
    }

    public func bot(with link: String, on server: String) -> String? {
        known[server]?.first { $0.link == link }?.bot
    }

    /// The other servers the bot is on, in the order given.
    public func elsewhere(_ bot: String, on server: String, among servers: [String]) -> [Elsewhere] {
        guard let link = link(of: bot, on: server) else { return [] }
        return servers.filter { $0 != server }.compactMap { other in
            known[other]?.first { $0.link == link }.map { Elsewhere(server: other, link: link, name: $0.name) }
        }
    }
}

extension Api {
    /// The person's own bots here that are on another server too.
    public func linkedBots() async throws -> [LinkedBot] {
        let all: LinkedBots = try await get("/api/linked-bots")
        return all.bots
    }

    /// Makes the bot the one with `link` elsewhere, or with none gives it a link for another server to take.
    public func link(bot: String, to link: String? = nil) async throws -> String {
        let made: LinkedBot = try await call("PUT", "/api/bots/\(bot)/link", body: LinkBot(link: link))
        return made.link
    }

    /// What the bot is, to make one like it on another server, and what of it does not go along.
    public func definition(bot: String) async throws -> ExportedTemplate {
        try await get("/api/bots/\(bot)/definition")
    }

    /// What would change to make the bot as it is elsewhere, and with the `seen` of that answer, the change itself.
    public func match(bot: String, _ given: MatchBot) async throws -> BotChanges {
        try await call("POST", "/api/bots/\(bot)/match", body: given)
    }

    /// Only this server's bot is separated; the others stay one among themselves.
    public func unlink(bot: String) async throws {
        _ = try await raw("DELETE", "/api/bots/\(bot)/link", body: nil)
    }
}
