import Foundation
import Testing
@testable import OrbKit

/// Answers as a server from before the access key was traded for a session: any path but its own is refused to who
/// brings no key, before it is looked at.
private final class OldServer: URLProtocol, @unchecked Sendable {
    static let host = "old.example.test"
    static let key = "the-right-key"

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host() == host }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        guard let url = request.url else { return }
        let known = request.value(forHTTPHeaderField: "Authorization") == "Bearer \(Self.key)"
        let status = known && url.path() == "/api/state" ? 200 : 401
        let body = status == 200 ? Self.state : #"{"code":"unauthorized","message":"A key is needed."}"#
        guard let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil) else { return }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    static let state = ##"{"me":{"id":"p","name":"Ada","role":"owner"},"bots":[],"chats":[],"serverVersion":"0.1.0"}"##
}

struct OldServerTests {
    @Test func aServerTooOldToTradeTheKeyIsOpenedWithTheKeyItself() async throws {
        URLProtocol.registerClass(OldServer.self)
        defer { URLProtocol.unregisterClass(OldServer.self) }
        let written = Credentials(url: "https://\(OldServer.host)", token: OldServer.key)
        #expect(try await Api.session(withKey: written, code: nil, device: "Phone").token == OldServer.key)
        let wrong = Credentials(url: written.url, token: "another")
        let refused = await #expect(throws: ServerError.self) { try await Api.session(withKey: wrong, code: nil, device: "Phone") }
        #expect(refused?.message == "A key is needed.")
    }
}
