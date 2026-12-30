import CoreGraphics
import Foundation

/// The size of every computer's screen and of a bot's browser window, in their own pixels.
public enum BotScreen {
    public static let width = 1280
    public static let height = 800

    /// Where a point of a picture drawn `size` large is on the screen itself.
    public static func point(_ at: CGPoint, in size: CGSize) -> (x: Int, y: Int) {
        func side(_ v: CGFloat, _ of: CGFloat, _ whole: Int) -> Int {
            guard of > 0 else { return 0 }
            return min(whole - 1, max(0, Int(v / of * CGFloat(whole))))
        }
        return (side(at.x, size.width, width), side(at.y, size.height, height))
    }
}

/// How the bot's computer stands to one viewer of it.
public enum ComputerStanding: Equatable, Sendable {
    case asleep, starting, preparing, idle, busy, mine

    public init(_ state: ComputerState?, viewer: String) {
        guard let state else { self = .asleep; return }
        switch state.status {
        case .running: self = state.controller == viewer ? .mine : state.busy ? .busy : .idle
        case .starting: self = state.preparing == true ? .preparing : .starting
        case .off, .unknown: self = .asleep
        }
    }
}

public extension ComputerState {
    /// Its screen can be opened.
    var showsScreen: Bool { status == .running && desktop }
}

/// The live screen of a bot's computer. What is sent with the mouse and keyboard reaches the computer only while this
/// viewer has control of it.
public final class ComputerLine: @unchecked Sendable {
    let task: URLSessionWebSocketTask

    init(_ task: URLSessionWebSocketTask) { self.task = task }

    /// Reads the screen until it closes: `shown` is given each picture of it. The next change is asked for once
    /// `every` has passed, so a small picture on a page does not take a phone's whole connection.
    public func run(every: Duration = .zero, shown: @escaping @Sendable (CGImage) async -> Void) async throws {
        var viewer = RfbViewer()
        while !Task.isCancelled {
            guard case .data(let data) = try await task.receive() else { continue }
            let (events, answer) = try viewer.push(data)
            if events.contains(.drawn) {
                if let image = viewer.frame.image { await shown(image) }
                if every > .zero { try await Task.sleep(for: every) }
            }
            if !answer.isEmpty { try await task.send(.data(answer)) }
        }
    }

    public func send(_ input: Data) { task.send(.data(input)) { _ in } }

    public func close() { task.cancel(with: .normalClosure, reason: nil) }
}

public extension BrowserLine {
    /// The bot browses on its computer's desktop, so its browser is seen there.
    var onComputer: Bool { (task.response as? HTTPURLResponse)?.statusCode == 409 }

    /// The person's mouse and keys, which reach the page only while they hold the browser.
    func send(_ input: Data) { task.send(.data(input)) { _ in } }

    func ask(_ ask: BrowserAsk) {
        guard let data = try? JSONEncoder().encode(ask) else { return }
        task.send(.string(String(decoding: data, as: UTF8.self))) { _ in }
    }
}

public extension BrowserView {
    var tab: BrowserTab? { tabs.first { $0.id == shown } }

    /// The address of the page shown; empty for a new tab.
    var address: String { tab.map { $0.url == "about:blank" ? "" : $0.url } ?? "" }

    /// The page's site and the address its things in the browser are forgotten by; none for what is no web page.
    var site: (address: String, name: String)? {
        guard let url = URL(string: address), let scheme = url.scheme, ["http", "https"].contains(scheme), let host = url.host(), !host.isEmpty else { return nil }
        let port = url.port.map { ":\($0)" } ?? ""
        return ("\(scheme)://\(host)\(port)/", host.hasPrefix("www.") ? String(host.dropFirst(4)) : host)
    }
}

public extension Api {
    /// Whether this server can run the computers bots are given.
    func computerStatus() async throws -> ComputerStatus {
        try await call("GET", "/api/computer", body: Optional<ComputerControl>.none)
    }

    func computer(of bot: String) async throws -> ComputerState {
        try await call("GET", "/api/bots/\(bot)/computer", body: Optional<ComputerControl>.none)
    }

    func wakeComputer(of bot: String) async throws -> ComputerState {
        try await call("POST", "/api/bots/\(bot)/computer/wake", body: Optional<ComputerControl>.none)
    }

    /// Takes the mouse and keyboard for the screen opened under `viewer`, or gives them back.
    func controlComputer(of bot: String, viewer: String, on: Bool) async throws -> ComputerState {
        try await call("POST", "/api/bots/\(bot)/computer/control", body: ComputerControl(viewer: viewer, on: on))
    }

    func openScreen(of bot: String, viewer: String) async throws -> ComputerLine {
        ComputerLine(try await socket("/api/bots/\(bot)/computer/screen", query: [URLQueryItem(name: "viewer", value: viewer)]))
    }

    /// Opens a glance at `bot`'s browser. It starts no browser: one that is not open answers `closed`.
    func glanceBrowser(bot: String) async throws -> BrowserLine {
        BrowserLine(try await socket("/api/bots/\(bot)/browser/screen", query: [URLQueryItem(name: "watch", value: "1"), URLQueryItem(name: "glance", value: "1")]))
    }

    /// Watches `bot`'s browser, which opens for it if it is not open yet, to take it over when the person asks.
    func watchBrowser(bot: String) async throws -> BrowserLine {
        BrowserLine(try await socket("/api/bots/\(bot)/browser/screen", query: [URLQueryItem(name: "watch", value: "1")]))
    }

    private func socket(_ path: String, query: [URLQueryItem]) async throws -> URLSessionWebSocketTask {
        let endpoint = try await route.resolve()
        var components = URLComponents(url: endpoint.base.appending(path: path), resolvingAgainstBaseURL: false)!
        components.scheme = endpoint.base.scheme == "https" ? "wss" : "ws"
        components.queryItems = query
        var req = URLRequest(url: components.url!)
        req.setValue(Api.language, forHTTPHeaderField: "Accept-Language")
        if !endpoint.key.isEmpty {
            req.setValue("Bearer \(endpoint.key)", forHTTPHeaderField: "Authorization")
        }
        let task = URLSession.shared.webSocketTask(with: req)
        task.maximumMessageSize = 8 << 20
        task.resume()
        return task
    }
}

public extension ChatStore {
    /// Bots have few computers, one each at most, so nothing is dropped until the server is met again.
    func heard(computer state: ComputerState) { computers[state.bot] = state }
}
