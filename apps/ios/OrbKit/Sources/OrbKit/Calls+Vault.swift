import Foundation

/// What a bot may use of the vault, the server's own vault, and what bots used of either.
extension Api {
    public func vaultAccess(bot: String) async throws -> VaultAccess {
        try await get("/api/vault/access/\(bot)")
    }

    public func limitVault(bot: String, limited: Bool) async throws -> VaultAccess {
        try await call("PUT", "/api/vault/access/\(bot)", body: LimitVault(limited: limited))
    }

    /// Gives something of the person's vault to a bot, or takes it back.
    public func giveVaultItem(bot: String, kind: VaultKind, item: String, _ give: Bool) async throws -> VaultAccess {
        try await grant("/api/vault/access/\(bot)/\(kind.wire)/\(item)", give)
    }

    func grant<T: Decodable>(_ path: String, _ give: Bool) async throws -> T {
        if give { return try await call("PUT", path, body: GrantVaultItem()) }
        return try await call("DELETE", path, body: GrantVaultItem?.none)
    }

    public func vaultUses() async throws -> VaultUses {
        try await get("/api/vault/uses")
    }

    /// The keys and sign-ins kept for the server; refused to who does not look after it.
    public func serverVault() async throws -> ServerVault {
        try await get("/api/server-vault")
    }

    public func serverVaultUses() async throws -> VaultUses {
        try await get("/api/server-vault/uses")
    }

    public func newServerKey(_ key: NewVaultKey) async throws -> VaultKey {
        try await call("POST", "/api/server-vault/keys", body: key)
    }

    public func newServerLogin(_ login: NewVaultLogin) async throws -> VaultLogin {
        try await call("POST", "/api/server-vault/logins", body: login)
    }

    public func deleteServerVaultItem(kind: VaultKind, item: String) async throws {
        _ = try await raw("DELETE", "/api/server-vault/\(kind.wire)/\(item)", body: nil)
    }

    public func giveServerVaultItem(bot: String, kind: VaultKind, item: String, _ give: Bool) async throws -> ServerVault {
        try await grant("/api/server-vault/access/\(bot)/\(kind.wire)/\(item)", give)
    }
}

extension VaultKind {
    /// The kind as it stands in an address.
    var wire: String {
        switch self {
        case .key: "key"
        case .login: "login"
        case .card: "card"
        case .contact: "contact"
        case .manager: "manager"
        case .unknown(let word): word
        }
    }
}
