import Foundation
import Testing
@testable import OrbKit

/// A sending that failed here may have reached the server all the same; sent again it must not come twice.
@MainActor
struct UnsentTests {
    func arrives(_ nonce: String, in chat: String, to store: ChatStore) {
        let line = #"{"type":"message","rev":5,"message":{"id":"m1","chat":"\#(chat)","author":{"kind":"person","id":"p1","name":"Ada"},"parts":[{"kind":"text","text":"merhaba"}],"createdAt":7,"turn":null,"clientNonce":"\#(nonce)","status":"done"}}"#
        store.apply(json: Data(line.utf8))
        #expect(store.decodeErrors.isEmpty)
    }

    @Test func theSameMessageSentAgainKeepsItsNonceAndAChangedOneGetsItsOwn() {
        let store = ChatStore()
        let file = UUID()
        #expect(store.couldNotSend(Unsent(chat: "c1", nonce: "n1", text: "merhaba", files: [file])))
        #expect(store.nonce(for: "merhaba", files: [file], in: "c1") == "n1")
        #expect(store.nonce(for: "merhaba!", files: [file], in: "c1") != "n1")
        #expect(store.nonce(for: "merhaba", files: [], in: "c1") != "n1")
        #expect(store.nonce(for: "merhaba", files: [file], in: "c2") != "n1")
        #expect(store.nonce(for: "merhaba", files: [file], replyTo: "b1", in: "c1") != "n1", "it answers another message")
        // An earlier failed one is still known after another failed.
        #expect(store.couldNotSend(Unsent(chat: "c1", nonce: "n2", text: "evet", files: [], replyTo: "b1")))
        #expect(store.nonce(for: "merhaba", files: [file], in: "c1") == "n1")
        #expect(store.nonce(for: "evet", files: [], replyTo: "b1", in: "c1") == "n2")
    }

    @Test func oneThatHadArrivedIsNotPutBack() {
        let store = ChatStore()
        store.select(chat: "c1")
        arrives("n1", in: "c1", to: store)
        #expect(!store.couldNotSend(Unsent(chat: "c1", nonce: "n1", text: "merhaba", files: [])))
        #expect(store.nonce(for: "merhaba", files: [], in: "c1") != "n1", "the same words again are a new message")
    }

    @Test func oneThatArrivesLateIsTakenOutOfTheDraftUnlessItWasChanged() {
        for (kept, left) in [("merhaba", ""), ("merhaba, nasılsın", "merhaba, nasılsın"), ("merhaba\n\nbir de şunu", "bir de şunu"),
                             ("önce\n\nmerhaba", "önce"), ("önce\n\nmerhaba\n\nsonra", "önce\n\nsonra")] {
            let store = ChatStore()
            store.select(chat: "c1")
            #expect(store.couldNotSend(Unsent(chat: "c2", nonce: "n1", text: "merhaba", files: [])))
            store.addToDraft(kept, in: "c2")
            arrives("n1", in: "c2", to: store)
            #expect(store.arrivedLate?.nonce == "n1")
            #expect(store.takeDraft(of: "c2") == left)
            #expect(store.nonce(for: "merhaba", files: [], in: "c2") != "n1")
        }
    }
}
