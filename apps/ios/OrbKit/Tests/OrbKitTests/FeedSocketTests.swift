import Foundation
import Network
import Testing
@testable import OrbKit

/// A WebSocket server on this computer that sends one message to whoever connects.
private final class OneMessage: Sendable {
    let listener: NWListener

    init(_ text: String) throws {
        let parameters = NWParameters.tcp
        parameters.requiredInterfaceType = .loopback
        let ws = NWProtocolWebSocket.Options()
        ws.autoReplyPing = true
        parameters.defaultProtocolStack.applicationProtocols.insert(ws, at: 0)
        listener = try NWListener(using: parameters)
        listener.newConnectionHandler = { connection in
            connection.stateUpdateHandler = { state in
                guard case .ready = state else { return }
                let context = NWConnection.ContentContext(identifier: "text", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
                connection.send(content: Data(text.utf8), contentContext: context, completion: .idempotent)
            }
            connection.start(queue: .global())
        }
    }

    func start() async -> UInt16 {
        await withCheckedContinuation { c in
            listener.stateUpdateHandler = { [listener] state in
                guard case .ready = state else { return }
                listener.stateUpdateHandler = nil
                c.resume(returning: listener.port?.rawValue ?? 0)
            }
            listener.start(queue: .global())
        }
    }
}

/// The feed goes on from the last change it read, so one it cannot take in is sent again at every try, and the phone
/// never gets past it.
@Test(.timeLimit(.minutes(1))) func aLongReplyComesThroughTheFeedsSocket() async throws {
    // A reply of a few hundred steps and thoughts passes the system's own limit of 1 MiB.
    let reply = String(repeating: "ş", count: 1 << 20)
    let server = try OneMessage(reply)
    let port = await server.start()
    defer { server.listener.cancel() }
    let socket = URLFeedSocket(URLRequest(url: URL(string: "ws://127.0.0.1:\(port)/")!))
    socket.resume()
    defer { socket.cancel() }
    guard case .string(let text) = try await socket.receive() else {
        Issue.record("the message came as data")
        return
    }
    #expect(text.utf8.count == reply.utf8.count)
}
