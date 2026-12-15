import Foundation

/// One live voice call's line to the server: the microphone goes out as 16-bit PCM at `callRate`, and the voice comes
/// back the same way, with what happens in the call as JSON between.
public final class CallLine: @unchecked Sendable {
    /// The audio's sample rate both ways, in Hz.
    public static let callRate: Double = 24_000

    /// What the server sends.
    public enum Frame: Sendable {
        case audio(Data)
        case said(CallSays)
    }

    let task: URLSessionWebSocketTask

    init(_ task: URLSessionWebSocketTask) {
        self.task = task
    }

    /// Sends a piece of the microphone, from any thread. A piece the connection cannot take is dropped: the call
    /// ends on its own once the connection is gone.
    public func send(audio: Data) {
        task.send(.data(audio)) { _ in }
    }

    /// Hangs up; the server answers with the call's end and closes.
    public func hangUp() {
        guard let words = try? JSONEncoder().encode(CallAsk.hangUp(CallAskHangUp())), let text = String(data: words, encoding: .utf8) else { return }
        task.send(.string(text)) { _ in }
    }

    /// The next thing the server sends. A text this app does not read is skipped.
    public func receive() async throws -> Frame {
        while true {
            switch try await task.receive() {
            case .data(let audio):
                return .audio(audio)
            case .string(let text):
                if let said = try? JSONDecoder().decode(CallSays.self, from: Data(text.utf8)) { return .said(said) }
            @unknown default:
                continue
            }
        }
    }

    /// The HTTP status the server refused the call with, if it refused it.
    public var refused: Int? {
        guard let status = (task.response as? HTTPURLResponse)?.statusCode, status != 101 else { return nil }
        return status
    }

    public func close() {
        task.cancel(with: .normalClosure, reason: nil)
    }
}

public extension Api {
    /// Opens a live voice call with the bot of chat `chat`. Whether the server took it shows on the first `receive`.
    func voiceCall(chat: String) async throws -> CallLine {
        let endpoint = try await route.resolve()
        var components = URLComponents(url: endpoint.base.appending(path: "/api/chats/\(chat)/call"), resolvingAgainstBaseURL: false)!
        components.scheme = endpoint.base.scheme == "https" ? "wss" : "ws"
        var req = URLRequest(url: components.url!)
        req.setValue(Api.language, forHTTPHeaderField: "Accept-Language")
        if !endpoint.key.isEmpty {
            req.setValue("Bearer \(endpoint.key)", forHTTPHeaderField: "Authorization")
        }
        let task = URLSession.shared.webSocketTask(with: req)
        // A second of the voice is 48 KB; a long answer comes faster than it plays.
        task.maximumMessageSize = 4 << 20
        task.resume()
        return CallLine(task)
    }
}
