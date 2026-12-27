import Foundation
import Testing
@testable import OrbKit

@MainActor
struct NewMessagesTests {
    let now = Int64(Date().timeIntervalSince1970 * 1000)

    func message(_ id: String, _ kind: String, at: Int64, chat: String = "c1", rev: Int = 5) -> Data {
        let author = kind == "bot" ? #"{"kind":"bot","id":"b1","name":"Claude"}"# : #"{"kind":"person","id":"\#(kind)","name":"Ada"}"#
        return Data(#"{"type":"message","rev":\#(rev),"message":{"id":"\#(id)","chat":"\#(chat)","author":\#(author),"parts":[{"kind":"text","text":"Bitti"}],"createdAt":\#(at),"turn":null,"clientNonce":null,"status":"done"}}"#.utf8)
    }

    /// A store of the person `me` that started ten minutes ago.
    func store() -> ChatStore {
        let store = ChatStore(now: Date(timeIntervalSinceNow: -600))
        store.me = "me"
        return store
    }

    @Test func aChatOpensOnTheFirstMessageWrittenSinceItWasRead() {
        let store = store()
        store.apply(json: message("old", "bot", at: now - 900_000))
        store.apply(json: message("a", "bot", at: now - 60_000))
        store.apply(json: message("b", "bot", at: now - 30_000))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.firstNew == nil, "no chat is open")
        store.select(chat: "c1")
        #expect(store.firstNew == FirstNew(id: "a", whole: false))
        // The view opening the same chat again is the same visit.
        store.select(chat: "c1")
        #expect(store.firstNew?.id == "a")
        store.hide(chat: "c1")
        #expect(store.firstNew == nil)
        store.select(chat: "c1")
        #expect(store.firstNew == nil, "read the time before")
    }

    @Test func thePersonsOwnWordsFromAnotherDeviceEndWhatIsNew() {
        let store = store()
        store.apply(json: message("a", "bot", at: now - 60_000))
        store.apply(json: message("mine", "me", at: now - 50_000))
        store.select(chat: "c1")
        #expect(store.firstNew == nil)
        store.hide(chat: "c1")
        store.select(chat: "c2")
        store.apply(json: message("x", "bot", at: now - 40_000, chat: "c2"))
        #expect(store.firstNew == FirstNew(id: "x", whole: true), "came a moment after the chat opened, written before")
    }

    @Test func whatIsWrittenWhileThePersonLooksIsNotNew() {
        let store = store()
        store.apply(json: message("old", "bot", at: now - 900_000))
        store.select(chat: "c1")
        store.apply(json: message("live", "bot", at: now + 60_000))
        #expect(store.firstNew == nil)
    }

    @Test func comingBackToTheAppMovesTheLineOnlyWhenSomethingCame() {
        let store = store()
        store.apply(json: message("old", "bot", at: now - 900_000))
        store.apply(json: message("a", "bot", at: now - 60_000))
        store.select(chat: "c1")
        store.away()
        store.back()
        #expect(store.firstNew?.id == "a", "nothing came: the line stays")
        store.away()
        store.seen["c1"] = now - 20_000
        store.back()
        store.apply(json: message("b", "bot", at: now - 10_000))
        #expect(store.firstNew?.id == "b")
    }

    @Test func aPhoneStartedAgainKnowsWhatItHadNotShown() throws {
        let before = store()
        before.apply(json: Data(#"{"type":"hello","rev":3,"minApp":"0.1.0","serverVersion":"0.1.0"}"#.utf8))
        before.apply(json: message("old", "bot", at: now - 900_000))
        before.apply(json: message("a", "bot", at: now - 60_000))
        before.apply(json: message("read", "bot", at: now - 60_000, chat: "c2"))
        before.select(chat: "c2")
        before.hide(chat: "c2")
        let kept = try #require(before.snapshot(me: nil, people: []))
        let after = ChatStore()
        after.me = "me"
        after.restore(try JSONDecoder().decode(StoreSnapshot.self, from: JSONEncoder().encode(kept)))
        after.select(chat: "c1")
        #expect(after.firstNew?.id == "a", "left unread before the app ended")
        after.select(chat: "c2")
        #expect(after.firstNew == nil)
        after.apply(json: message("b", "bot", at: now - 5000, chat: "c2", rev: 6))
        #expect(after.firstNew?.id == "b", "written while the app was not running")
    }
}
