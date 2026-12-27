import Foundation

/// The id of the server's own sign-in among the accounts, whatever the service; a bot on it has no account of its own.
public let defaultAccount = "default"
/// The browser profile a bot keeps to itself.
public let ownBrowserProfile = "own"

/// An account a bot can run on (`GET /api/accounts`), the server's own sign-in to Claude first. Kept here because the
/// generated protocol leaves out what only the desktop's settings used.
public struct AiAccountInfo: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    /// The engine whose bots can run on it: `claude`, `codex`, `antigravity` or `opencode`.
    public var kind: String
    public var label: String
    /// `token`, `api_key`, or `sign_in` for one signed in on the server, its own sign-in among them.
    public var credential: String

    public init(id: String, kind: String, label: String, credential: String) {
        self.id = id
        self.kind = kind
        self.label = label
        self.credential = credential
    }
}

/// The accounts a bot on `engine` can run on: the server's own sign-in, which stands for each service's, and those added
/// for its service. Empty while it has only the one.
public func accounts(_ list: [AiAccountInfo], for engine: String) -> [AiAccountInfo] {
    let own = list.filter { $0.id == defaultAccount || $0.kind == engine }
    return own.contains { $0.id != defaultAccount } ? own : []
}

/// One of the owner's browser profiles (`GET /api/browser-profiles`).
public struct BrowserProfileInfo: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    public var name: String
}

struct NameBrowserProfile: Encodable {
    let name: String
}

struct AcceptInstructions: Encodable {
    let expected: String
}

struct DeclineInstructions: Encodable {
    let expected: String
}

/// What a bot's settings page asks of the server beyond the bot itself: its accounts and browser profile, its
/// instructions document, its spending limits, the chat apps it answers through, its follow-ups and its tables.
extension Api {
    // MARK: Place

    /// Makes a folder for the person's bots.
    public func newGroup(_ name: String) async throws -> Group {
        try await call("POST", "/api/groups", body: EditGroup(name: name))
    }

    // MARK: Accounts and browser profiles

    /// The accounts of every service; refused to someone the server does not let see them.
    public func aiAccounts() async throws -> [AiAccountInfo] {
        try await get("/api/accounts")
    }

    public func browserProfiles() async throws -> [BrowserProfileInfo] {
        try await get("/api/browser-profiles")
    }

    public func newBrowserProfile(_ name: String) async throws -> BrowserProfileInfo {
        try await call("POST", "/api/browser-profiles", body: NameBrowserProfile(name: name))
    }

    public func renameBrowserProfile(_ id: String, _ name: String) async throws -> BrowserProfileInfo {
        try await call("PATCH", "/api/browser-profiles/\(id)", body: NameBrowserProfile(name: name))
    }

    public func deleteBrowserProfile(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/browser-profiles/\(id)", body: nil)
    }

    // MARK: Instructions document and computer

    /// Reads the bot's instructions document now.
    public func checkInstructions(bot: String) async throws -> Bot {
        try await call("POST", "/api/bots/\(bot)/instructions/check", body: Optional<EditChat>.none)
    }

    /// Takes the document's waiting text, `expected`, as the bot's instructions.
    public func acceptInstructions(bot: String, expected: String) async throws -> Bot {
        try await call("POST", "/api/bots/\(bot)/instructions/accept", body: AcceptInstructions(expected: expected))
    }

    /// Turns the document's waiting text, `expected`, down.
    public func declineInstructions(bot: String, expected: String) async throws -> Bot {
        try await call("POST", "/api/bots/\(bot)/instructions/decline", body: DeclineInstructions(expected: expected))
    }

    /// Deletes the bot's computer with its files; an empty one is made the next time it is used.
    public func resetComputer(bot: String) async throws {
        _ = try await raw("POST", "/api/bots/\(bot)/computer/reset", body: nil)
    }

    // MARK: Limits

    public func botLimits(_ bot: String) async throws -> Limits {
        try await get("/api/bots/\(bot)/limits")
    }

    public func setBotLimits(_ bot: String, _ limits: SetLimits) async throws -> Limits {
        try await call("PUT", "/api/bots/\(bot)/limits", body: limits)
    }

    // MARK: Chat apps

    /// The Telegram bot it answers through; none when it has none. Only the owner is shown one.
    public func telegram(bot: String) async throws -> TelegramLink? {
        try await get("/api/bots/\(bot)/telegram")
    }

    public func connectTelegram(bot: String, token: String) async throws -> TelegramLink {
        try await call("PUT", "/api/bots/\(bot)/telegram", body: ConnectTelegram(token: token))
    }

    public func pairTelegram(bot: String) async throws -> TelegramLink {
        try await call("POST", "/api/bots/\(bot)/telegram/pair", body: Optional<EditChat>.none)
    }

    public func disconnectTelegram(bot: String) async throws {
        _ = try await raw("DELETE", "/api/bots/\(bot)/telegram", body: nil)
    }

    /// `kind` is `slack`, `discord` or `teams`.
    public func chatApp(bot: String, kind: String) async throws -> ChatAppLink? {
        try await get("/api/bots/\(bot)/chat-apps/\(kind)")
    }

    public func connectChatApp(bot: String, kind: String, _ given: ConnectChatApp) async throws -> ChatAppLink {
        try await call("PUT", "/api/bots/\(bot)/chat-apps/\(kind)", body: given)
    }

    public func pairChatApp(bot: String, kind: String) async throws -> ChatAppLink {
        try await call("POST", "/api/bots/\(bot)/chat-apps/\(kind)/pair", body: Optional<EditChat>.none)
    }

    public func disconnectChatApp(bot: String, kind: String) async throws {
        _ = try await raw("DELETE", "/api/bots/\(bot)/chat-apps/\(kind)", body: nil)
    }

    // MARK: Follow-ups and tables

    public func followUps(bot: String) async throws -> [FollowUp] {
        let list: FollowUps = try await get("/api/bots/\(bot)/followups")
        return list.followUps
    }

    public func dropFollowUp(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/followups/\(id)", body: nil)
    }

    public func tables(bot: String) async throws -> [BotTable] {
        let list: BotTables = try await get("/api/bots/\(bot)/tables")
        return list.tables
    }

    /// A page of a table's rows, the newest first; with `query`, of the rows holding every word of it.
    public func tableRows(_ table: String, query: String = "", limit: Int = 200) async throws -> TableRows {
        var items = [URLQueryItem(name: "offset", value: "0"), URLQueryItem(name: "limit", value: String(limit))]
        if !query.isEmpty { items.append(URLQueryItem(name: "q", value: query)) }
        return try await get("/api/tables/\(table)/rows", query: items)
    }

    public func deleteTable(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/tables/\(id)", body: nil)
    }
}
