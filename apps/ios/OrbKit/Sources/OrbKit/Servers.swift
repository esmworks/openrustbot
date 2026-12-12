import Foundation
import Security

/// A server this phone can open. One with an address is reached directly with its own key; one of the person's
/// openrustbot.com account has no address and is reached through the relay, with the account's sign-in.
public struct SavedServer: Codable, Sendable, Hashable, Identifiable {
    /// Made by this app, so the server's cache and push registration can be named before it is ever reached.
    public var id: String
    /// What the list calls it: the host for one with an address, the account's name for it otherwise.
    public var name: String
    /// The address and this device's key, for a server reached directly.
    public var credentials: Credentials?
    /// The server's id in the openrustbot.com account, for a server reached through the relay.
    public var relayed: String?
    /// This phone's entry in the server's notices, to take back when the phone opens another server: the key that
    /// opens the notices is the phone's own, and a server left behind would send words nothing on screen belongs to.
    public var pushDevice: String?

    public init(id: String = UUID().uuidString, name: String, credentials: Credentials? = nil, relayed: String? = nil, pushDevice: String? = nil) {
        self.id = id
        self.name = name
        self.credentials = credentials
        self.relayed = relayed
        self.pushDevice = pushDevice
    }

    /// A server with an address, named after its host.
    public static func direct(_ credentials: Credentials) -> SavedServer {
        SavedServer(name: URL(string: credentials.url)?.host() ?? credentials.url, credentials: credentials)
    }

    /// Where it is, in words for the list: its host, with the port when the address names one so two servers on one
    /// machine stay apart, or that it goes through openrustbot.com.
    public var place: String {
        guard let credentials else { return "openrustbot.com" }
        guard let url = URL(string: credentials.url), let host = url.host() else { return credentials.url }
        return url.port.map { "\(host):\($0)" } ?? host
    }
}

/// The servers this phone keeps, and the one open. They hold keys, so they live in the Keychain, on this device only.
public struct ServerList: Codable, Sendable, Equatable {
    public var servers: [SavedServer] = []
    public var open: String?

    public init(servers: [SavedServer] = [], open: String? = nil) {
        self.servers = servers
        self.open = open
    }

    public var current: SavedServer? {
        servers.first { $0.id == open } ?? servers.first
    }

    /// Adds `server`, or for one already kept (the same address, or the same account server) takes the new key in
    /// its place, keeping its id so its cache stays its own; either way it becomes the open one.
    @discardableResult
    public mutating func add(_ server: SavedServer) -> SavedServer {
        var kept = server
        if let i = servers.firstIndex(where: { $0.same(as: server) }) {
            kept.id = servers[i].id
            kept.pushDevice = servers[i].pushDevice
            servers[i] = kept
        } else {
            servers.append(kept)
        }
        open = kept.id
        return kept
    }

    public mutating func remove(_ id: String) {
        servers.removeAll { $0.id == id }
        if open == id { open = servers.first?.id }
    }

    public mutating func update(_ id: String, _ change: (inout SavedServer) -> Void) {
        if let i = servers.firstIndex(where: { $0.id == id }) { change(&servers[i]) }
    }
}

extension SavedServer {
    /// The same server: the same address, or the same server of the account.
    func same(as other: SavedServer) -> Bool {
        if let a = relayed, let b = other.relayed { return a == b }
        if let a = credentials?.url, let b = other.credentials?.url { return normalized(a) == normalized(b) }
        return false
    }

    private func normalized(_ url: String) -> String {
        var s = url.trimmingCharacters(in: .whitespaces).lowercased()
        while s.hasSuffix("/") { s.removeLast() }
        return s
    }
}

/// The list in the Keychain. A phone paired before there was a list kept one server under another name; it is moved
/// into the list the first time, and the old item is removed only once the list is saved.
public enum ServerStore {
    static let service = "com.openrustbot.phone"
    static let account = "servers"

    public static func load() -> ServerList {
        if let data = read(account), let list = try? JSONDecoder().decode(ServerList.self, from: data) {
            return list
        }
        guard let old = CredentialStore.load() else { return ServerList() }
        var list = ServerList()
        list.add(.direct(old))
        if (try? save(list)) != nil { CredentialStore.delete() }
        return list
    }

    public static func save(_ list: ServerList) throws {
        let data = try JSONEncoder().encode(list)
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
        let update: [String: Any] = [kSecValueData as String: data]
        var status = SecItemUpdate(query as CFDictionary, update as CFDictionary)
        if status == errSecItemNotFound {
            var item = query
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            item[kSecValueData as String] = data
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw ServerError(message: "The servers could not be kept on this device (\(status)).") }
    }

    static func read(_ account: String) -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
        ]
        var out: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess else { return nil }
        return out as? Data
    }
}
