import Foundation

/// What the Discover and Apps pages ask of the server: the services bots reach through connections, the ready-made
/// bots, the pages bots made, and the bits of the bot list a person sets by hand (pins, mutes, a chat's place).
extension Api {
    // MARK: Connections

    /// The person's connections and the catalog of services one can be made to, in the app's language.
    public func connections() async throws -> Connections {
        try await get("/api/connections")
    }

    public func newConnection(_ connection: NewConnection) async throws -> Connection {
        try await call("POST", "/api/connections", body: connection)
    }

    public func editConnection(_ id: String, _ change: EditConnection) async throws -> Connection {
        try await call("PATCH", "/api/connections/\(id)", body: change)
    }

    public func deleteConnection(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/connections/\(id)", body: nil)
    }

    /// Asks the connection's server for its tools again.
    public func refreshConnection(_ id: String) async throws -> Connection {
        try await call("POST", "/api/connections/\(id)/refresh", body: Optional<EditChat>.none)
    }

    /// The address to open in a browser for an OAuth sign-in; the connection is signed in when it comes back.
    public func signInConnection(_ id: String) async throws -> URL {
        let answer: SignInUrl = try await call("POST", "/api/connections/\(id)/signin", body: Optional<EditChat>.none)
        guard let url = URL(string: answer.url) else { throw ServerError(message: "The sign-in address cannot be read.") }
        return url
    }

    /// Starts a sign-in with a code; the answer holds the code and where it is entered.
    public func beginCodeSignIn(_ id: String) async throws -> CodeSignIn {
        try await call("POST", "/api/connections/\(id)/signin/code", body: Optional<EditChat>.none)
    }

    /// How the connection's sign-in with a code stands.
    public func codeSignIn(_ id: String) async throws -> CodeSignIn {
        try await get("/api/connections/\(id)/signin/code")
    }

    public func endCodeSignIn(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/connections/\(id)/signin/code", body: nil)
    }

    public func signOutConnection(_ id: String) async throws -> Connection {
        try await call("POST", "/api/connections/\(id)/signout", body: Optional<EditChat>.none)
    }

    // MARK: Ready-made bots

    /// Makes the person a bot from a ready-made one; its routines come switched off. The time zone is the phone's,
    /// so a routine set for the morning runs in the person's morning.
    public func addStarter(_ id: String, group: String? = nil) async throws -> Created {
        try await call("POST", "/api/catalog/starters/\(id)", body: AddStarter(group: group, timezone: TimeZone.current.identifier))
    }

    // MARK: Skills

    public func skill(bot: String, name: String) async throws -> SkillText {
        try await get("/api/bots/\(bot)/skills/\(name)")
    }

    public func deleteSkill(bot: String, name: String) async throws {
        _ = try await raw("DELETE", "/api/bots/\(bot)/skills/\(name)", body: nil)
    }

    /// The skills every bot is given: the server's, and those of the person's own bots.
    public func sharedSkills() async throws -> [SharedSkill] {
        try await get("/api/shared-skills")
    }

    /// Gives a skill to every bot of the layer, or changes its lock; with nothing to put, no longer gives it.
    public func shareSkill(_ layer: SkillLayer, name: String, _ put: PutSharedSkill?) async throws {
        let path = "/api/shared-skills/\(layer == .server ? "server" : "person")/\(name)"
        _ = try await raw(put == nil ? "DELETE" : "PUT", path, body: try put.map { try JSONEncoder().encode($0) })
    }

    /// Turns a shared skill on again for one bot.
    public func turnOnSkill(bot: String, name: String) async throws {
        _ = try await raw("POST", "/api/bots/\(bot)/skills/\(name)/on", body: nil)
    }

    // MARK: Apps

    /// The pages the person's bots made, saved among their apps or only shown in a chat.
    public func pageApps() async throws -> [PageApp] {
        let list: PageApps = try await get("/api/apps")
        return list.apps
    }

    public func savePageApp(_ id: String) async throws -> PageApp {
        try await call("POST", "/api/apps/\(id)/save", body: Optional<EditChat>.none)
    }

    public func deletePageApp(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/apps/\(id)", body: nil)
    }

    /// Where a page opens: the server's address and the page's own path, which needs no key.
    public func pageURL(_ app: PageApp) async throws -> URL {
        let endpoint = try await route.resolve()
        return URL(string: app.link, relativeTo: endpoint.base)?.absoluteURL ?? endpoint.base.appending(path: app.link)
    }

    // MARK: The bot list

    /// The devices that get notices and the bots muted on them.
    public func pushDevices() async throws -> PushDevices {
        try await get("/api/push")
    }

    /// Sets how long the person must be away from their computer before the phones are told; none tells them at once.
    public func setPushAway(afterSeconds: UInt32?) async throws -> PushAway {
        try await call("PUT", "/api/push/away", body: PushAway(afterSeconds: afterSeconds))
    }

    /// Sets which news the person hears of; every choice they have then.
    public func chooseNotice(_ choice: EditNoticeChoice) async throws -> [NoticeChoice] {
        try await call("PUT", "/api/push/choices", body: choice)
    }

    /// Mutes a bot's notices until `until` (unix milliseconds), or for good.
    public func mute(bot: String, until: Int64? = nil) async throws {
        let body = try until.map { try JSONEncoder().encode(PushMute(bot: bot, until: $0)) }
        _ = try await raw("PUT", "/api/push/mutes/\(bot)", body: body)
    }

    public func unmute(bot: String) async throws {
        _ = try await raw("DELETE", "/api/push/mutes/\(bot)", body: nil)
    }

    /// Pins and orders bots; the bots not named keep their places.
    public func setPlaces(_ places: [BotPlace]) async throws -> [BotPlace] {
        try await call("PUT", "/api/places", body: SetPlaces(places: places))
    }

    public func editChat(_ id: String, _ change: EditChat) async throws -> Chat {
        try await call("PATCH", "/api/chats/\(id)", body: change)
    }
}
