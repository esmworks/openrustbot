import Foundation

/// Where a bot goes on when none of its accounts can answer.
extension Api {
    public func fallbacks(_ bot: String) async throws -> Fallbacks {
        try await get("/api/bots/\(bot)/fallbacks")
    }

    /// Keeps the whole list, in place of the one before.
    public func setFallbacks(_ bot: String, _ list: Fallbacks) async throws -> Fallbacks {
        try await call("PUT", "/api/bots/\(bot)/fallbacks", body: list)
    }
}

extension Fallbacks {
    /// The most a bot has.
    public static let most = 6
}

extension FallbackTarget {
    /// Whether it can be kept: a model on a provider's key is written with its provider.
    public var complete: Bool {
        guard engine == "codezal" else { return !engine.isEmpty }
        let parts = (model ?? "").split(separator: "/", maxSplits: 1, omittingEmptySubsequences: false)
        return parts.count == 2 && parts.allSatisfy { !$0.isEmpty }
    }
}
