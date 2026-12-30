import CryptoKit
import Foundation
import Security

/// The openrustbot.com account service: where the phone signs in, finds the person's servers, and gets the tickets the
/// relay tunnel to one of them proves.
public enum OpenRustBotApp {
    public static let account = URL(string: "https://api.openrustbot.com")!
    /// The page that signs the person in and hands this app back a code made for its PKCE challenge.
    public static let website = URL(string: "https://www.openrustbot.com")!
    /// The scheme the website's links back to this app use: the code its sign-in page sends back, and a server's
    /// connect link. openrustbot.com's account service makes them as `openrustbot://`.
    public static let returnScheme = "openrustbot"
}

/// A server of the person's account.
public struct OpenRustBotServer: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    public var name: String
    public var role: String
    /// Another computer's desktop app's own server.
    public var desktop: Bool?
}

public struct AccountUser: Codable, Sendable, Equatable {
    public var id: String
    public var email: String
    public var name: String?
}

/// The phone signed in: who, and the token its calls carry.
public struct AccountSignIn: Codable, Sendable, Equatable {
    public var user: AccountUser
    public var sessionId: String
    public var token: String
}

/// The account's refusal, by its own code (`invalid_code`, `unauthorized`…), or none reached it (status 0).
public struct AccountError: Error, LocalizedError, Sendable, Equatable {
    public var status: Int
    public var code: String
    public var errorDescription: String? { code }
    public var signedOut: Bool { status == 401 }
}

/// Calls to the account, signed in with `token` when there is one.
public struct AccountClient: Sendable {
    public var base: URL
    public var token: String?

    public init(base: URL = OpenRustBotApp.account, token: String? = nil) {
        self.base = base
        self.token = token
    }

    /// Spends a connect code for a sign-in of this phone's own; `verifier` for one the phone asked for through the
    /// website, which spends only with it.
    public func redeem(code: String, verifier: String? = nil) async throws -> AccountSignIn {
        var body = ["code": code]
        if let verifier { body["verifier"] = verifier }
        return try await call("POST", "/connect-codes/redeem", body: body, signed: false)
    }

    public func servers() async throws -> [OpenRustBotServer] {
        struct List: Decodable { var servers: [OpenRustBotServer] }
        let list: List = try await call("GET", "/servers", body: Optional<[String: String]>.none)
        return list.servers
    }

    /// A one-time code that links a server being installed to the account, under `name`.
    public func installCode(name: String) async throws -> String {
        struct Made: Decodable { var code: String }
        let made: Made = try await call("POST", "/servers/install-codes", body: ["name": name])
        return made.code
    }

    /// Gives the account this phone's APNs token under its sign-in. A server linked to openrustbot.com sends notices
    /// through the account, which reaches the phone only by a token it was given so; signing out takes it back.
    public func registerPush(token: String, language: String) async throws {
        struct Phone: Encodable {
            var token: String
            var platform = "ios"
            var lang: String
        }
        let _: Empty = try await call("PUT", "/push/devices", body: Phone(token: token, lang: language == "tr" ? "tr" : "en"))
    }

    /// Ends this phone's sign-in at the account.
    public func signOut() async throws {
        let _: Empty = try await call("POST", "/auth/signout", body: Optional<[String: String]>.none)
    }

    struct Empty: Decodable {}
    struct Refusal: Decodable { var error: String? }

    func call<B: Encodable, T: Decodable>(_ method: String, _ path: String, body: B?, signed: Bool = true) async throws -> T {
        var req = URLRequest(url: base.appending(path: "/v1\(path)"))
        req.httpMethod = method
        req.timeoutInterval = 20
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        if signed {
            guard let token else { throw AccountError(status: 401, code: "unauthorized") }
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.httpBody = try JSONEncoder().encode(body)
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await URLSession.shared.data(for: req)
        } catch {
            throw AccountError(status: 0, code: "unreachable")
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            let code = (try? JSONDecoder().decode(Refusal.self, from: data))?.error ?? "http_\(status)"
            throw AccountError(status: status, code: code)
        }
        if T.self == Empty.self, let empty = Empty() as? T { return empty }
        return try JSONDecoder().decode(T.self, from: data)
    }
}

/// A PKCE pair for the website's sign-in: the page is given the challenge, and its code spends only with the verifier.
public struct Pkce: Sendable {
    public var verifier: String
    public var challenge: String

    public init() {
        var bytes = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        verifier = NoticeSeal.base64url(Data(bytes))
        challenge = NoticeSeal.base64url(Data(SHA256.hash(data: Data(verifier.utf8))))
    }

    /// The website's page that signs in and sends the code back, in Turkish for a phone set to it.
    public func page(language: String = Api.language) -> URL {
        let prefix = language == "tr" ? "/tr" : ""
        var parts = URLComponents(url: OpenRustBotApp.website, resolvingAgainstBaseURL: false)!
        parts.path = "\(prefix)/connect"
        parts.queryItems = [URLQueryItem(name: "challenge", value: challenge)]
        return parts.url!
    }
}

/// A connect code as the account shows it (`ABCDE-FGHJK`), from what was typed, pasted or scanned; case, spaces and
/// dashes do not matter, and an `openrustbot://connect?code=…` link gives its code.
public func connectCode(_ raw: String) -> String? {
    var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    if text.contains("://") {
        guard let parts = URLComponents(string: text), parts.scheme == OpenRustBotApp.returnScheme, parts.host == "connect",
              let code = parts.queryItems?.first(where: { $0.name == "code" })?.value else { return nil }
        text = code
    }
    // No 0, 1, I, L or O, which look alike.
    let alphabet = Set("ABCDEFGHJKMNPQRSTUVWXYZ23456789")
    let code = text.uppercased().filter { $0.isLetter || $0.isNumber }
    guard code.count == 10, code.allSatisfy(alphabet.contains) else { return nil }
    return "\(code.prefix(5))-\(code.suffix(5))"
}

/// The phone's openrustbot.com sign-in and the Ed25519 key its tickets are bound to, in the Keychain. The key stays through
/// a sign-out, so the servers keep knowing this phone.
public struct AccountKeys: Codable, Sendable, Equatable {
    public var signIn: AccountSignIn?
    /// The 32-byte seed of the phone's Ed25519 key.
    public var deviceKey: Data

    /// The seed's length; the tunnel library reads exactly this many bytes from the key it is given.
    public static let seedLength = 32

    public static func load() -> AccountKeys {
        kept(ServerStore.read(account))
    }

    /// The keys kept in `data`, or new ones. A key of another length than a seed's is made again: the tunnel would read
    /// past its end, so no server can know this phone by it, and the sign-in stays.
    static func kept(_ data: Data?) -> AccountKeys {
        var keys = data.flatMap { try? JSONDecoder().decode(AccountKeys.self, from: $0) } ?? AccountKeys(signIn: nil, deviceKey: Data())
        if keys.deviceKey.count != seedLength {
            keys.deviceKey = Curve25519.Signing.PrivateKey().rawRepresentation
        }
        return keys
    }

    public func save() throws {
        let data = try JSONEncoder().encode(self)
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: ServerStore.service, kSecAttrAccount as String: Self.account]
        var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var item = query
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            item[kSecValueData as String] = data
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw ServerError(message: "The sign-in could not be kept on this device (\(status)).") }
    }

    static let account = "openrustbot"

    public var client: AccountClient { AccountClient(token: signIn?.token) }
}
