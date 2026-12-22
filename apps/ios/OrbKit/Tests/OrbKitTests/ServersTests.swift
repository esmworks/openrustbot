import Foundation
import Testing
@testable import OrbKit

struct ServersTests {
    @Test func theSameServerAddedAgainKeepsItsPlaceAndCache() {
        var list = ServerList()
        let first = list.add(.direct(Credentials(url: "https://home.example/", token: "a")))
        list.update(first.id) { $0.pushDevice = "p1" }
        let other = list.add(SavedServer(name: "Office", relayed: "srv-1"))
        #expect(list.open == other.id)
        let again = list.add(.direct(Credentials(url: "HTTPS://home.example", token: "b")))
        #expect(again.id == first.id, "the same address, a new key")
        #expect(list.servers.count == 2)
        #expect(list.current?.credentials?.token == "b")
        #expect(list.current?.pushDevice == "p1", "its notices entry stays its own")
        #expect(list.add(SavedServer(name: "Office again", relayed: "srv-1")).id == other.id)
    }

    @Test func removingTheOpenServerOpensAnother() {
        var list = ServerList()
        let a = list.add(.direct(Credentials(url: "https://a.example", token: "a")))
        let b = list.add(.direct(Credentials(url: "https://b.example", token: "b")))
        list.remove(b.id)
        #expect(list.current?.id == a.id)
        list.remove(a.id)
        #expect(list.current == nil)
    }

    @Test func twoServersOnOneMachineAreToldApartByTheirPort() {
        let a = SavedServer.direct(Credentials(url: "http://127.0.0.1:7498", token: "a"))
        let b = SavedServer.direct(Credentials(url: "http://127.0.0.1:7499", token: "b"))
        #expect(a.place == "127.0.0.1:7498")
        #expect(b.place == "127.0.0.1:7499")
        #expect(SavedServer.direct(Credentials(url: "https://home.example/", token: "c")).place == "home.example")
        #expect(SavedServer(name: "Home", relayed: "s1").place == "openrustbot.com")
    }

    @Test func connectCodesAreReadAsTheAccountShowsThem() {
        #expect(connectCode("abcde fghjk") == "ABCDE-FGHJK")
        #expect(connectCode("openrustbot://connect?code=abcde-fghjk") == "ABCDE-FGHJK")
        #expect(connectCode("ABCDE-FGHJ0") == nil, "0 looks like O and is not used")
        #expect(connectCode("openrustbot://pair?url=https://a&code=x") == nil)
        #expect(connectCode("ABCD") == nil)
    }

    @Test func aKeptKeyOfAnotherLengthIsMadeAgainAndTheSignInStays() throws {
        let signIn = AccountSignIn(user: AccountUser(id: "u", email: "a@example.com"), sessionId: "s", token: "t")
        let short = try JSONEncoder().encode(AccountKeys(signIn: signIn, deviceKey: Data(count: 16)))
        let keys = AccountKeys.kept(short)
        #expect(keys.deviceKey.count == AccountKeys.seedLength)
        #expect(keys.signIn == signIn)

        let good = AccountKeys(signIn: nil, deviceKey: Data(repeating: 7, count: AccountKeys.seedLength))
        #expect(AccountKeys.kept(try JSONEncoder().encode(good)) == good, "a seed of the right length is kept")
        #expect(AccountKeys.kept(nil).deviceKey.count == AccountKeys.seedLength)
    }

    @Test func theWebsiteIsGivenTheChallengeOfTheVerifier() {
        let pkce = Pkce()
        #expect(pkce.verifier.count == 43)
        let page = URLComponents(url: pkce.page(language: "tr"), resolvingAgainstBaseURL: false)
        #expect(page?.path == "/tr/connect")
        #expect(page?.queryItems?.first { $0.name == "challenge" }?.value == pkce.challenge)
    }
}

@MainActor
struct CacheTests {
    func message(_ id: String, chat: String, at: Int64) -> ChatMessage {
        ChatMessage(id: id, chat: chat, author: .bot(AuthorBot(id: "b", name: "Bot")), parts: [.text(PartText(text: "hi \(id)"))],
                    createdAt: at, turn: nil, clientNonce: nil, status: .done)
    }

    @Test func aSnapshotBringsBackTheChatsAndGoesOnFromItsRev() throws {
        let store = ChatStore()
        store.apply(.hello(ServerMsgHello(rev: 2, minApp: "0", serverVersion: "1")))
        #expect(store.snapshot(me: nil, people: []) == nil, "nothing to keep before the feed caught up")
        store.apply(.message(ServerMsgMessage(rev: 1, message: message("m1", chat: "c1", at: 10))))
        store.apply(.message(ServerMsgMessage(rev: 2, message: message("m2", chat: "c1", at: 20))))
        let snapshot = try #require(store.snapshot(me: Person(id: "p", name: "Ada"), people: []))
        let data = try JSONEncoder().encode(snapshot)
        let kept = try JSONDecoder().decode(StoreSnapshot.self, from: data)

        let again = ChatStore()
        again.restore(kept)
        again.select(chat: "c1")
        #expect(again.caughtUp)
        #expect(again.lastRev == 2)
        #expect(again.messages.map(\.id) == ["m1", "m2"])
        #expect(again.latest["c1"]?.id == "m2")
        // What changed while the phone was away comes as events after the kept rev, deletions too.
        again.apply(.messagesDeleted(ServerMsgMessagesDeleted(rev: 3, chat: "c1", ids: ["m1"])))
        #expect(again.messages.map(\.id) == ["m2"])
    }

    @Test func whatWasWrittenAndNotSentComesBackAfterTheAppIsEnded() throws {
        let store = ChatStore()
        store.apply(.hello(ServerMsgHello(rev: 1, minApp: "0", serverVersion: "1")))
        store.apply(.message(ServerMsgMessage(rev: 1, message: message("m1", chat: "c1", at: 10))))
        store.keepDraft("half a thought", in: "c1")
        let data = try JSONEncoder().encode(try #require(store.snapshot(me: nil, people: [])))
        let again = ChatStore()
        again.restore(try JSONDecoder().decode(StoreSnapshot.self, from: data))
        #expect(again.takeDraft(of: "c1") == "half a thought")
        // A snapshot kept before drafts were reads as having none.
        var old = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        old.removeValue(forKey: "drafts")
        let older = try JSONDecoder().decode(StoreSnapshot.self, from: JSONSerialization.data(withJSONObject: old))
        #expect(older.drafts == nil)
    }

    @Test func aServerWhoseHistoryEndsBeforeTheKeptRevStartsOver() throws {
        let store = ChatStore()
        store.apply(.hello(ServerMsgHello(rev: 50, minApp: "0", serverVersion: "1")))
        store.apply(.message(ServerMsgMessage(rev: 50, message: message("old", chat: "c1", at: 10))))
        let kept = try #require(store.snapshot(me: nil, people: []))

        let again = ChatStore()
        again.restore(kept)
        // The data folder was reset: the server is at rev 3 and says so instead of the kept 50.
        again.apply(.hello(ServerMsgHello(rev: 3, minApp: "0", serverVersion: "1")))
        again.select(chat: "c1")
        #expect(again.messages.isEmpty)
        #expect(again.latest.isEmpty)
        #expect(again.lastRev == nil)
        #expect(again.startOver)
        #expect(again.snapshot(me: nil, people: []) == nil, "nothing is kept until the new history is caught up")
    }

    @Test func aChatBetweenTwoBotsIsNotTheBotsOwn() {
        let store = ChatStore()
        store.setCatalog(bots: [], groups: [], chats: [
            Chat(id: "own", title: "Own", bot: "b"),
            Chat(id: "between", title: "Between", bot: "b", fromBot: "a"),
        ])
        #expect(store.chats(of: "b").map(\.id) == ["own"])
    }

    @Test func theFollowUpsOwnChatIsListedOnceAReportIsInIt() {
        let store = ChatStore()
        store.setCatalog(bots: [], groups: [], chats: [
            Chat(id: "own", title: "Own", bot: "b"),
            Chat(id: "work", title: "Work", bot: "b"),
        ], routines: [
            Routine(id: "r", bot: "b", chat: "work", name: "Work", prompt: "", schedule: .cron(ScheduleCron(expr: "50 7 * * *")), timezone: "UTC", enabled: true, followsWork: true),
        ])
        store.apply(.hello(ServerMsgHello(rev: 1, minApp: "0", serverVersion: "1")))
        #expect(store.chats(of: "b").map(\.id) == ["own"])
        // The main chat is archived or a chat app writes into it, so the server puts the report here.
        store.apply(.message(ServerMsgMessage(rev: 2, message: message("m1", chat: "work", at: 10))))
        #expect(store.chats(of: "b").map(\.id) == ["work", "own"])
    }
}
