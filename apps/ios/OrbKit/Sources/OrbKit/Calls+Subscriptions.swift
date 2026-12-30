import Foundation

/// The sign-ins bots run on: the server's own to each subscription, and the accounts added beside them. Where a path
/// names a subscription, an added account's id stands for that account's own sign-in.
extension Api {
    public func subscriptions() async throws -> [Subscription] {
        try await get("/api/subscriptions")
    }

    public func startSignIn(_ id: String) async throws -> Subscription {
        try await call("POST", "/api/subscriptions/\(id)/sign-in", body: Optional<SignInCode>.none)
    }

    /// The code the vendor's page showed.
    public func signInCode(_ id: String, _ code: String) async throws -> Subscription {
        try await call("POST", "/api/subscriptions/\(id)/code", body: SignInCode(code: code))
    }

    /// Ends the sign-in under way, or forgets one that has ended.
    public func cancelSignIn(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/subscriptions/\(id)/sign-in", body: nil)
    }

    public func signOutSubscription(_ id: String) async throws {
        _ = try await raw("POST", "/api/subscriptions/\(id)/sign-out", body: nil)
    }

    public func addAiAccount(_ new: NewAiAccount) async throws -> AiAccountInfo {
        try await call("POST", "/api/accounts", body: new)
    }

    public func editAiAccount(_ id: String, _ edit: EditAiAccount) async throws -> AiAccountInfo {
        try await call("PATCH", "/api/accounts/\(id)", body: edit)
    }

    public func deleteAiAccount(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/accounts/\(id)", body: nil)
    }
}

extension SignIn {
    /// Whether it still goes on, so how it stands is worth asking again.
    public var goesOn: Bool { state == .waiting || state == .checking }
}
