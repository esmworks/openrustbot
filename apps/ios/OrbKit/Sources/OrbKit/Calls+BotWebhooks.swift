import Foundation

/// A bot's web addresses for calls from other services.
extension Api {
    public func botWebhooks(_ bot: String) async throws -> [BotWebhook] {
        let list: BotWebhooks = try await get("/api/bots/\(bot)/webhooks")
        return list.webhooks
    }

    /// The answer holds the address, and the secret when the server made it; neither is given again.
    public func newBotWebhook(_ bot: String, _ new: NewBotWebhook) async throws -> MadeBotWebhook {
        try await call("POST", "/api/bots/\(bot)/webhooks", body: new)
    }

    public func editBotWebhook(_ bot: String, _ id: String, _ change: EditBotWebhook) async throws -> BotWebhook {
        try await call("PATCH", "/api/bots/\(bot)/webhooks/\(id)", body: change)
    }

    /// A new address, or with `secret` a new secret, in place of the one before.
    public func renewBotWebhook(_ bot: String, _ id: String, secret: Bool) async throws -> MadeBotWebhook {
        try await call("POST", "/api/bots/\(bot)/webhooks/\(id)/renew", body: RenewBotWebhook(secret: secret))
    }

    public func deleteBotWebhook(_ bot: String, _ id: String) async throws -> [BotWebhook] {
        let list: BotWebhooks = try await call("DELETE", "/api/bots/\(bot)/webhooks/\(id)", body: RenewBotWebhook?.none)
        return list.webhooks
    }

    public func botWebhookCalls(_ bot: String, _ id: String) async throws -> [WebhookCall] {
        let list: WebhookCalls = try await get("/api/bots/\(bot)/webhooks/\(id)/calls")
        return list.calls
    }

    /// Where a service calls `path`.
    public func webhookAddress(_ path: String) async throws -> URL {
        try await route.resolve().base.appending(path: path)
    }
}
