import Foundation

/// Who may do what: the person's rules for all their bots, the addresses mailed without asking, the keys programs ask
/// bots with, the people on the server and the devices let in.
extension Api {
    public func personRules() async throws -> PersonRules {
        try await get("/api/rules")
    }

    public func setPersonRules(_ rules: PersonRules) async throws -> PersonRules {
        try await call("PUT", "/api/rules", body: rules)
    }

    public func mailSettings() async throws -> MailSettings {
        try await get("/api/mail")
    }

    public func setMailSettings(_ change: MailSettings) async throws -> MailSettings {
        try await call("PUT", "/api/mail", body: change)
    }

    public func mailRelay() async throws -> MailRelay {
        try await get("/api/mail-relay")
    }

    public func setMailDomain(_ domain: String) async throws -> MailRelay {
        try await call("PUT", "/api/mail-relay", body: SetMailDomain(domain: domain))
    }

    /// Makes the relay's secret anew; the one before it stops at once.
    public func newMailSecret() async throws -> MailSecret {
        try await call("POST", "/api/mail-relay/secret", body: Optional<SetMailDomain>.none)
    }

    public func mailbox(bot: String) async throws -> BotMailbox {
        try await get("/api/bots/\(bot)/mail")
    }

    public func setMailName(bot: String, _ name: String) async throws -> BotMailbox {
        try await call("PUT", "/api/bots/\(bot)/mail", body: ClaimMailName(name: name))
    }

    public func askKeys() async throws -> [AskKey] {
        try await get("/api/ask-keys")
    }

    /// The key itself comes back only here.
    public func makeAskKey(_ name: String) async throws -> MadeAskKey {
        try await call("POST", "/api/ask-keys", body: NewAskKey(name: name))
    }

    public func deleteAskKey(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/ask-keys/\(id)", body: nil)
    }

    /// Changes what a person may do on the server.
    public func setRole(person: String, _ role: Role) async throws {
        _ = try await raw("PATCH", "/api/account/members/\(person)", body: JSONEncoder().encode(EditMember(role: role)))
    }

    public func removePerson(_ person: String) async throws {
        _ = try await raw("DELETE", "/api/account/members/\(person)", body: nil)
    }

    public func invite(_ invite: NewInvite) async throws {
        _ = try await raw("POST", "/api/account/invites", body: JSONEncoder().encode(invite))
    }

    /// Who changed who may do what, newest first; `before` is the oldest one already shown.
    public func accessChanges(before: Int64? = nil) async throws -> AccessChanges {
        try await get("/api/access-log", query: before.map { [URLQueryItem(name: "before", value: String($0))] } ?? [])
    }

    public func setPersonLimits(_ person: String, _ limits: SetLimits) async throws -> Limits {
        try await call("PUT", "/api/people/\(person)/limits", body: limits)
    }

    /// A code another device joins this server with; `code` is the authenticator app's, where the server asks for one.
    public func pairCode(code: String? = nil) async throws -> PairCode {
        try await call("POST", "/api/pair", body: WithCode(code: code))
    }
}
