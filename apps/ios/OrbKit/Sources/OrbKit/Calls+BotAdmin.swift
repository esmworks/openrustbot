import Foundation

/// What a manager's bot may see and do of the server's own running.
extension Api {
    public func botAdmin(_ bot: String) async throws -> BotAdmin {
        try await get("/api/bots/\(bot)/server-admin")
    }

    /// Keeps the whole grant, in place of the one before; no rights takes it back.
    public func setBotAdmin(_ bot: String, _ set: SetBotAdmin) async throws -> BotAdmin {
        try await call("PUT", "/api/bots/\(bot)/server-admin", body: set)
    }
}
