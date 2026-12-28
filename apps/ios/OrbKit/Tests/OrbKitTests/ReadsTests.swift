import Foundation
import Testing
@testable import OrbKit

@MainActor
struct ReadsTests {
    let now = Int64(Date().timeIntervalSince1970 * 1000)

    func said(_ id: String, at: Int64, chat: String = "c1") -> Data {
        Data(#"{"type":"message","rev":5,"message":{"id":"\#(id)","chat":"\#(chat)","author":{"kind":"bot","id":"b1","name":"Claude"},"parts":[{"kind":"text","text":"Bitti"}],"createdAt":\#(at),"turn":null,"clientNonce":null,"status":"done"}}"#.utf8)
    }

    func read(_ chat: String, at: Int64) -> Data {
        Data(#"{"type":"chats.read","person":"me","reads":[{"chat":"\#(chat)","at":\#(at)}]}"#.utf8)
    }

    @Test func aChatReadOnAnotherDeviceIsNotNewHere() {
        let store = ChatStore(now: Date(timeIntervalSinceNow: -600))
        store.apply(json: said("a", at: now - 60_000))
        store.apply(json: said("b", at: now - 30_000))
        store.apply(json: said("x", at: now - 30_000, chat: "c2"))
        #expect(store.unread == ["c1", "c2"])
        store.apply(json: read("c1", at: now - 60_000))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.unread == ["c1", "c2"], "read only up to the first of the two")
        store.apply(json: read("c1", at: now - 30_000))
        #expect(store.unread == ["c2"])
        // A notice told of it before it was read there; what comes later is new again.
        store.markUnread(["c1"])
        #expect(store.unread == ["c2"])
        store.apply(json: said("c", at: now - 10_000))
        #expect(store.unread == ["c1", "c2"])
        // Opened here, the chat starts at what was not read there.
        store.select(chat: "c1")
        #expect(store.firstNew?.id == "c")
    }

    @Test func onlyTheChatOnScreenIsRead() {
        let store = ChatStore()
        store.apply(json: said("a", at: 7))
        #expect(store.onScreen == nil)
        store.select(chat: "c1")
        #expect(store.onScreen == ReadPoint(chat: "c1", at: 7))
        store.hide(chat: "c1")
        #expect(store.onScreen == nil)
    }

    @Test func whatWasReadIsToldOnceAndAgainOnlyWhenTheServerWasNotReached() async throws {
        var asked: [String] = []
        var away = true
        let reports = ReadReports(again: .milliseconds(5)) { chat, at in
            asked.append("\(chat) \(at)")
            if chat == "gone" { throw ServerError(message: "no such chat", status: 404) }
            if away { away = false; throw ServerError(message: "away", status: 503) }
        }
        reports.read(ReadPoint(chat: "c1", at: 7), known: nil)
        try await until { asked.count == 2 }
        reports.read(ReadPoint(chat: "c1", at: 7), known: nil)
        reports.read(ReadPoint(chat: "c2", at: 4), known: 4)
        reports.read(ReadPoint(chat: "gone", at: 1), known: nil)
        try await until { asked.count == 3 }
        reports.read(ReadPoint(chat: "c1", at: 9), known: 7)
        try await until { asked.count == 4 }
        try await Task.sleep(for: .milliseconds(30))
        #expect(asked == ["c1 7", "c1 7", "gone 1", "c1 9"])
    }

    func until(_ done: () -> Bool) async throws {
        for _ in 0..<400 where !done() { try await Task.sleep(for: .milliseconds(5)) }
        #expect(done())
    }
}
