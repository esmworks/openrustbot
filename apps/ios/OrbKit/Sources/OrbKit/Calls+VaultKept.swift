import Foundation

/// The rest of what the vault keeps: contact details, payment cards, password managers and API documents, and whether
/// the server's database file is encrypted. Each answers with the list as it is after the change.
extension Api {
    public func vaultContacts() async throws -> [ContactDetails] {
        let list: ContactList = try await get("/api/vault/contacts")
        return list.contacts
    }

    public func saveVaultContact(_ new: NewContactDetails) async throws {
        let _: ContactDetails = try await call("POST", "/api/vault/contacts", body: new)
    }

    public func deleteVaultContact(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/contacts/\(id)", body: nil)
    }

    public func vaultCards() async throws -> [PaymentCard] {
        let list: PaymentCardList = try await get("/api/vault/cards")
        return list.cards
    }

    public func saveVaultCard(_ new: NewPaymentCard) async throws {
        let _: PaymentCard = try await call("POST", "/api/vault/cards", body: new)
    }

    public func deleteVaultCard(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/cards/\(id)", body: nil)
    }

    public func vaultManagers() async throws -> [PasswordManager] {
        let list: PasswordManagerList = try await get("/api/vault/managers")
        return list.managers
    }

    /// The server reads the manager before it keeps it, which can take seconds.
    public func saveVaultManager(_ new: NewPasswordManager) async throws {
        let _: PasswordManager = try await call("POST", "/api/vault/managers", body: new)
    }

    public func refreshVaultManager(_ id: String) async throws {
        _ = try await raw("POST", "/api/vault/managers/\(id)/refresh", body: nil)
    }

    public func deleteVaultManager(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/managers/\(id)", body: nil)
    }

    public func vaultApis() async throws -> [ApiDocument] {
        let list: ApiDocumentList = try await get("/api/vault/apis")
        return list.apis
    }

    public func saveVaultApi(_ new: NewApiDocument) async throws {
        let _: ApiDocument = try await call("POST", "/api/vault/apis", body: new)
    }

    public func refreshVaultApi(_ id: String) async throws {
        _ = try await raw("POST", "/api/vault/apis/\(id)/refresh", body: nil)
    }

    public func deleteVaultApi(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/apis/\(id)", body: nil)
    }

    /// Reads a browser's or a password manager's CSV; nothing is kept unless `apply`.
    public func importVaultLogins(csv: String, apply: Bool) async throws -> VaultImportResult {
        try await call("POST", "/api/vault/logins/import", body: VaultImport(csv: csv, apply: apply))
    }

    public func databaseEncryption() async throws -> DatabaseEncryption {
        try await get("/api/database/encryption")
    }

    /// Kept by the server for its next start, when the file is converted.
    public func setDatabaseEncryption(_ on: Bool) async throws -> DatabaseEncryption {
        try await call("PUT", "/api/database/encryption", body: SetDatabaseEncryption(on: on))
    }
}

/// The month and year of a card's expiry as people type it: `12/30`, `12/2030`, `1230` or `122030`.
public func cardExpiry(_ typed: String) -> (month: UInt32, year: UInt32)? {
    let month: UInt32?
    let year: UInt32?
    let halves = typed.split(separator: "/", maxSplits: 1, omittingEmptySubsequences: false)
    if halves.count == 2 {
        month = UInt32(halves[0].trimmingCharacters(in: .whitespaces))
        year = UInt32(halves[1].trimmingCharacters(in: .whitespaces))
    } else {
        let digits = typed.filter { "0123456789".contains($0) }
        guard digits.count == 4 || digits.count == 6 else { return nil }
        month = UInt32(digits.prefix(2))
        year = UInt32(digits.dropFirst(2))
    }
    guard let month, let year, (1...12).contains(month), year < 100 || (2000...2100).contains(year) else { return nil }
    return (month, year)
}

/// Several values typed into one field: separated by commas or put on lines of their own.
public func severalTyped(_ typed: String) -> [String] {
    typed.split(whereSeparator: { $0 == "," || $0.isNewline }).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
}
