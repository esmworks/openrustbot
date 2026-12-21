import Foundation

/// Whether a running turn is in the bot's own browser, by its steps. The rules match the desktop's
/// (`apps/desktop/src/browser_view/glance.rs`).
public enum Browsing: Equatable, Sendable {
    case no
    /// A step runs that may be in the browser: an agent given the server's tools as three names the one that runs
    /// them, not the tool it ran. The server's word on what the bot does there decides.
    case maybe
    /// The turn used the browser. `doing` is its step there now, by the tool's name.
    case yes(doing: String?)

    /// The tool that runs this server's tools by their name.
    static let runTool = "mcp__openrustbot__run_tool"

    public static func of(_ parts: [Part]) -> Browsing {
        var used = false, maybe = false
        var doing: String?
        for case .tool(let t) in parts {
            if let tool = tool(t.name) {
                used = true
                if t.status == .running { doing = tool }
            } else if t.name == runTool, t.status == .running {
                maybe = true
            }
        }
        if used { return .yes(doing: doing) }
        return maybe ? .maybe : .no
    }

    /// A browser tool of this server's, by its name with no server before it; none for another server's tool, such as
    /// a browser of the person's own.
    static func tool(_ name: String) -> String? {
        var bare = name[...]
        if bare.hasPrefix("mcp__") {
            guard bare.hasPrefix("mcp__openrustbot__") else { return nil }
            bare = bare.dropFirst("mcp__openrustbot__".count)
        }
        return bare.hasPrefix("browser_") ? String(bare) : nil
    }
}

/// A glance at the bot's browser on the server: pictures of its page, each asked for once the last is shown, and what
/// the bot does in it. Nothing goes to the page, and the bot is not told.
public final class BrowserLine: @unchecked Sendable {
    public enum Frame: Sendable {
        /// The page, as a whole JPEG.
        case picture(Data)
        case said(BrowserSays)
    }

    /// RFB's request for what changed on the screen, which the server reads as leave to send the next picture.
    static let next = Data([3, 1, 0, 0, 0, 0, 0, 0, 0, 0])

    let task: URLSessionWebSocketTask

    init(_ task: URLSessionWebSocketTask) {
        self.task = task
    }

    public func askNext() {
        task.send(.data(Self.next)) { _ in }
    }

    /// The next thing the server sends. A text this app does not read is skipped.
    public func receive() async throws -> Frame {
        while true {
            switch try await task.receive() {
            case .data(let jpeg):
                return .picture(jpeg)
            case .string(let text):
                if let said = try? JSONDecoder().decode(BrowserSays.self, from: Data(text.utf8)) { return .said(said) }
            @unknown default:
                continue
            }
        }
    }

    /// The server refused the glance: the bot browses on its computer's desktop, or the browser is not this person's.
    public var refused: Bool {
        guard let status = (task.response as? HTTPURLResponse)?.statusCode else { return false }
        return (400..<500).contains(status)
    }

    public func close() {
        task.cancel(with: .normalClosure, reason: nil)
    }
}

public extension Api {
    /// Opens a glance at `bot`'s browser. It starts no browser: one that is not open answers `closed`.
    func glanceBrowser(bot: String) async throws -> BrowserLine {
        let endpoint = try await route.resolve()
        var components = URLComponents(url: endpoint.base.appending(path: "/api/bots/\(bot)/browser/screen"), resolvingAgainstBaseURL: false)!
        components.scheme = endpoint.base.scheme == "https" ? "wss" : "ws"
        components.queryItems = [URLQueryItem(name: "watch", value: "1"), URLQueryItem(name: "glance", value: "1")]
        var req = URLRequest(url: components.url!)
        if !endpoint.key.isEmpty {
            req.setValue("Bearer \(endpoint.key)", forHTTPHeaderField: "Authorization")
        }
        let task = URLSession.shared.webSocketTask(with: req)
        task.maximumMessageSize = 8 << 20
        task.resume()
        return BrowserLine(task)
    }
}
