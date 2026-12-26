import Foundation
import Testing
@testable import OrbKit

@MainActor struct TypingTests {
    func writes(_ id: String, _ on: Bool = true) -> ServerMsgTyping {
        ServerMsgTyping(chat: "c", person: Person(id: id, name: id.uppercased()), on: on)
    }

    func message(_ id: String, by: Author) -> ServerMsg {
        .message(ServerMsgMessage(rev: 1, message: ChatMessage(id: id, chat: "c", author: by, parts: [], createdAt: 1, status: .done)))
    }

    func names(_ store: ChatStore) -> [String] { (store.typing["c"] ?? []).map(\.person.name) }

    @Test func someoneShowsAsWritingUntilTheyStopOrTheirMessageComes() throws {
        let store = ChatStore()
        store.apply(json: Data(#"{"type":"typing","chat":"c","person":{"id":"ada","name":"ADA"},"on":true}"#.utf8))
        store.apply(.typing(writes("bo")))
        #expect(names(store) == ["ADA", "BO"])
        store.apply(.typing(writes("bo", false)))
        store.apply(message("m1", by: .bot(AuthorBot(id: "ada", name: "Bot"))))
        #expect(names(store) == ["ADA"])
        let ada = Author.person(AuthorPerson(id: "ada", name: "Ada"))
        store.apply(message("m2", by: ada))
        #expect(names(store).isEmpty)
        // A change to a message sent before says nothing of what they write now.
        store.apply(.typing(writes("ada")))
        store.apply(message("m2", by: ada))
        #expect(names(store) == ["ADA"])
    }

    @Test func someoneNoLongerHeardOfIsLetGo() {
        let (store, start) = (ChatStore(), ContinuousClock.now)
        store.heardTyping(writes("ada"), now: start)
        store.heardTyping(writes("bo"), now: start + .seconds(3))
        store.dropOldTyping(now: start + .seconds(5))
        #expect(names(store) == ["ADA", "BO"])
        store.dropOldTyping(now: start + .seconds(6))
        #expect(names(store) == ["BO"])
        store.dropOldTyping(now: start + .seconds(9))
        #expect(store.typing.isEmpty)
    }

    @Test func theServerHearsOfWritingNowAndThenAndOfAnEmptiedFieldOnce() {
        let (told, start) = (TypingTold(), ContinuousClock.now)
        #expect(told.changed("c", empty: true, now: start) == nil)
        #expect(told.changed("c", empty: false, now: start) == true)
        #expect(told.changed("c", empty: false, now: start + .seconds(1)) == nil)
        #expect(told.changed("c", empty: false, now: start + .seconds(3)) == true)
        #expect(told.changed("c", empty: true, now: start + .seconds(3)) == false)
        #expect(told.changed("c", empty: true, now: start + .seconds(3)) == nil)
        _ = told.changed("c", empty: false, now: start + .seconds(3))
        told.sent()
        #expect(told.changed("c", empty: false, now: start + .seconds(3)) == true)
    }

    @Test func onlyAChatOthersReadIsToldOf() {
        let store = ChatStore()
        let owner = Person(id: "ada", name: "Ada")
        store.setCatalog(bots: [], groups: [], chats: [
            Chat(id: "own", title: "", bot: "b"),
            Chat(id: "bots", title: "", bot: "b", group: GroupInfo(owner: owner, bots: [], people: [])),
            Chat(id: "team", title: "", bot: "b", group: GroupInfo(owner: owner, bots: [], people: [Person(id: "bo", name: "Bo")])),
            Chat(id: "shared", title: "", bot: "b", together: true),
        ])
        #expect(["own", "bots", "team", "shared", "gone"].map(store.readByOthers) == [false, false, true, true, false])
    }
}
