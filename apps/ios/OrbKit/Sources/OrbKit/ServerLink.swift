import Foundation

/// A page's "add to" button for an MCP server: `openrustbot://mcp/install?name=<name>&config=<base64 of JSON>`, with the
/// server's object for `config` (`{"type":"http","url":"https://…"}`).
///
/// Anyone can write such a link, so it only fills the form of a server added by its address, and the person connects it.
/// What a link cannot be trusted with is refused rather than left out unseen: a command to run, and request headers or
/// variables, which would sign the person in as whoever made the link.
public enum ServerLink: Equatable, Sendable {
    case fills(name: String, url: String)
    case refused

    /// None for a link that is not about adding a server.
    public init?(_ link: URL) {
        guard link.scheme?.lowercased() == OpenRustBotApp.returnScheme, link.host() == "mcp", link.path() == "/install" else { return nil }
        self = Self.taken(link) ?? .refused
    }

    private static func taken(_ link: URL) -> ServerLink? {
        let items = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let field = { (key: String) in items.first { $0.name == key }?.value }
        guard var packed = field("config") else { return nil }
        // Either of base64's two alphabets, with its padding or without.
        packed = packed.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        packed = packed.trimmingCharacters(in: CharacterSet(charactersIn: "="))
        packed += String(repeating: "=", count: (4 - packed.count % 4) % 4)
        guard let json = Data(base64Encoded: packed), let config = try? JSONSerialization.jsonObject(with: json) as? [String: Any] else { return nil }
        // Only what is known to be harmless is let through, so a field added to the format later is not missed.
        guard config.keys.allSatisfy({ ["type", "url", "name", "description"].contains($0) }) else { return nil }
        if let type = config["type"], !["http", "streamable-http", "streamableHttp"].contains(type as? String ?? "") { return nil }
        guard let url = (config["url"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines), url.utf8.count <= 2_000 else { return nil }
        guard let start = ["https://", "http://"].first(where: url.hasPrefix) else { return nil }
        let host = url.dropFirst(start.count).prefix { !"/?#".contains($0) }
        let odd = CharacterSet.controlCharacters.union(.whitespacesAndNewlines)
        // A name before an @ passes for the host to someone who reads the address.
        guard !host.isEmpty, !host.contains("@"), url.unicodeScalars.allSatisfy({ !odd.contains($0) }) else { return nil }
        let name = String(String.UnicodeScalarView((field("name") ?? "").unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }).prefix(80))
        return .fills(name: name.trimmingCharacters(in: .whitespaces), url: url)
    }
}
