import Foundation
import Testing
@testable import OrbKit

@MainActor struct TogetherTests {
    func store(me: String, _ chats: [Chat]) -> ChatStore {
        let store = ChatStore()
        store.me = me
        store.setCatalog(bots: [Bot(id: "b", name: "Fiyat", owner: "ada")], groups: [], chats: chats)
        return store
    }

    func approval(_ chat: String) -> Card {
        let json = #"{"id":"k","chat":"\#(chat)","turn":"t","bot":"b","spec":{"kind":"question","questions":[{"id":"approval","question":"?"}]},"state":"pending","createdAt":1}"#
        return try! JSONDecoder().decode(Card.self, from: Data(json.utf8))
    }

    @Test func anApprovalInASharedChatIsItsOwnersToAnswer() {
        let shared = Chat(id: "c", title: "Fiyat", bot: "b", together: true, owner: "ada", readers: ["*"])
        let bo = store(me: "bo", [shared])
        #expect(bo.othersChat("c") == "ada")
        #expect(bo.othersToAnswer(approval("c")) == "ada")
        var confirm = approval("c")
        confirm.spec = .question(CardSpecQuestion(questions: [CardQuestion(id: "confirm", question: "?")]))
        #expect(bo.othersToAnswer(confirm) == nil)
        confirm.byServer = true
        #expect(bo.othersToAnswer(confirm) == "ada")
        #expect(bo.shareable(shared) == nil)
        let ada = store(me: "ada", [shared])
        #expect(ada.othersToAnswer(approval("c")) == nil)
        #expect(ada.shareable(shared) == true)
    }

    @Test func aCardInAGroupChatIsForTheOneWhoMadeIt() {
        let group = Chat(id: "g", title: "Fiyat", bot: "b", group: GroupInfo(owner: Person(id: "ada", name: "Ada"), bots: [], people: []))
        #expect(store(me: "bo", [group]).othersToAnswer(approval("g")) == "ada")
        #expect(store(me: "ada", [group]).othersToAnswer(approval("g")) == nil)
    }

    @Test func theOwnerIsAskedOnceAndOnTheMainChatOnly() {
        let main = Chat(id: "c", title: "Fiyat", bot: "b", readers: ["bo"])
        let later = Chat(id: "d", title: "Yeni", bot: "b", readers: ["bo"])
        let asked = store(me: "ada", [main, later])
        #expect(asked.asksToShare(main) && !asked.asksToShare(later))
        // Answered with no: not asked again, there or in another chat, and still theirs to open.
        let kept = Chat(id: "c", title: "Fiyat", bot: "b", together: false)
        let answered = store(me: "ada", [kept, later])
        #expect(!answered.asksToShare(kept) && !answered.asksToShare(later))
        #expect(answered.shareable(kept) == false)
        // A bot that is shared with nobody has nothing to ask.
        let alone = Chat(id: "c", title: "Fiyat", bot: "b")
        #expect(!store(me: "ada", [alone]).asksToShare(alone))
    }
}
