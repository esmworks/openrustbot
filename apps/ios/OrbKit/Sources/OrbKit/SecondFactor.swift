import Foundation

/// The codes of the person's authenticator app, and the change of the server's access key.
extension Api {
    public func secondFactor() async throws -> SecondFactor {
        try await call("GET", "/api/second-factor", body: Optional<WithCode>.none)
    }

    /// A new secret for the authenticator app; nothing asks for its codes before one is confirmed.
    public func beginSecondFactor() async throws -> SecondFactorSetup {
        try await call("POST", "/api/second-factor", body: WithCode())
    }

    public func confirmSecondFactor(code: String, device: String) async throws -> SecondFactorOn {
        try await call("POST", "/api/second-factor/confirm", body: ConfirmSecondFactor(code: code, device: device))
    }

    public func newRecoveryCodes(code: String) async throws -> RecoveryCodes {
        try await call("POST", "/api/second-factor/recovery", body: WithCode(code: code))
    }

    public func endSecondFactor(code: String) async throws {
        _ = try await raw("POST", "/api/second-factor/off", body: JSONEncoder().encode(WithCode(code: code)))
    }

    public func changeAccessKey(code: String?) async throws -> AccessKey {
        try await call("POST", "/api/access-key/change", body: WithCode(code: code))
    }

    /// Trades the access key, and a code where the server asks for one, for a session of this device's own. A server too
    /// old to trade it is opened with the key itself.
    public static func session(withKey written: Credentials, code: String?, device: String) async throws -> Credentials {
        guard let base = URL(string: written.url) else { throw ServerError(message: "The address cannot be read.") }
        do {
            let api = Api(endpoint: Endpoint(base: base, key: ""))
            let token: DeviceToken = try await api.call("POST", "/api/sessions/key", body: KeyDevice(key: written.token, code: code, device: device))
            return Credentials(url: written.url, token: token.token, session: token.session)
        } catch let error as ServerError where error.status == 404 || error.status == 405 {
            return written
        } catch let error as ServerError where error.status == 401 && error.code == .unauthorized {
            // An older server takes the path for that of one session and asks who calls before it looks at more, so its
            // answer is that of a wrong key. Whether the key opens it tells the two apart.
            guard (try? await Api(endpoint: Endpoint(base: base, key: written.token)).state()) != nil else { throw error }
            return written
        }
    }
}
