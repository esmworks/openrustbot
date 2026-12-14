import Foundation

/// The address a link from a bot or a server opens, when it is a web or mail address. A link can name any app by its
/// scheme, this app's own included (`openrustbot://`), and what a bot writes is not trusted to start one.
public func webLink(_ text: String, relativeTo base: URL? = nil) -> URL? {
    guard let url = URL(string: text, relativeTo: base)?.absoluteURL, let scheme = url.scheme?.lowercased() else { return nil }
    switch scheme {
    case "http", "https":
        guard let host = url.host(), !host.isEmpty else { return nil }
        return url
    case "mailto": return url.absoluteString.count > "mailto:".count ? url : nil
    default: return nil
    }
}
