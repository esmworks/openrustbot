import Foundation
import Testing
@testable import OrbKit

/// `events.jsonl` is the feed of one scripted turn as the server writes it; the Rust side reads the same file
/// in `crates/protocol`, so both decoders are held to one sample.
@MainActor
struct StoreTests {
    func lines() throws -> [Data] {
        let url = try #require(Bundle.module.url(forResource: "events", withExtension: "jsonl"))
        return try String(contentsOf: url, encoding: .utf8).split(separator: "\n").map { Data($0.utf8) }
    }

    @Test func theRecordedFeedDecodesWithoutHelp() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        for line in try lines() { store.apply(json: line) }
        #expect(store.decodeErrors.isEmpty)
        #expect(store.live == nil)
        #expect(store.lastRev == 3)
        #expect(store.messages.count == 3)
        #expect(store.messages[1].status == .done)
        #expect(store.messages[2].status == .interrupted)
        #expect(store.resumableTurn == "t2")
    }

    @Test func aThoughtGrowsUntilWordsOrAStepEndIt() {
        let store = ChatStore()
        store.select(chat: "c1")
        let say = { (json: String) in store.apply(json: Data(json.utf8)) }
        say(#"{"type":"turn.started","chat":"c1","turn":"t1","bot":"b"}"#)
        say(#"{"type":"thought","chat":"c1","turn":"t1","text":"They ask ","at":10}"#)
        say(#"{"type":"thought","chat":"c1","turn":"t1","text":"for two.","at":11}"#)
        #expect(store.live?.parts == [.thought(PartThought(text: "They ask for two.", startedAt: 10))])
        say(#"{"type":"delta","chat":"c1","turn":"t1","text":"Two."}"#)
        say(#"{"type":"thought","chat":"c1","turn":"t1","text":"Now look.","at":20}"#)
        say(#"{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"running"}"#)
        let parts = store.live?.parts ?? []
        #expect(parts.count == 4)
        for i in [0, 2] {
            if case .thought(let t) = parts[i] { #expect(t.endedAt != nil) } else { Issue.record("thought part") }
        }
        #expect(parts[1] == .text(PartText(text: "Two.")))
        // A turn this phone does not know takes no thought.
        say(#"{"type":"thought","chat":"c1","turn":"t0","text":"Late","at":30}"#)
        #expect(store.live?.parts.count == 4)
    }

    @Test func aBotsQuickAnswersStandUntilAnyoneWritesAgain() {
        let store = ChatStore()
        store.select(chat: "c1")
        #expect(store.quickAnswers.isEmpty)
        store.apply(json: Data(#"{"type":"message","rev":1,"message":{"id":"m1","chat":"c1","author":{"kind":"bot","id":"b","name":"B"},"parts":[{"kind":"text","text":"Which?"},{"kind":"replies","options":["The first","Both"]}],"status":"done","rev":1,"createdAt":1}}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.quickAnswers == ["The first", "Both"])
        store.apply(json: Data(#"{"type":"turn.started","chat":"c1","turn":"t1","bot":"b"}"#.utf8))
        #expect(store.quickAnswers.isEmpty)
    }

    @Test func whatRunsInTheBackgroundIsReplacedWholeAndForgottenOnConnectingAgain() {
        let store = ChatStore()
        store.apply(json: Data(#"{"type":"background","chat":"c1","work":[{"id":"b1","what":"Build it","since":7}]}"#.utf8))
        #expect(store.background["c1"] == [BackgroundWork(id: "b1", what: "Build it", since: 7)])
        store.apply(json: Data(#"{"type":"background","chat":"c1","work":[]}"#.utf8))
        #expect(store.background["c1"] == nil)
        store.apply(json: Data(#"{"type":"background","chat":"c1","work":[{"id":"b2","what":""}]}"#.utf8))
        store.apply(.hello(ServerMsgHello(rev: 0, minApp: "0.1.0", serverVersion: "0.1.0")))
        #expect(store.background.isEmpty)
    }

    @Test func whatThePersonHearsOfIsReadAgainWhenItChangesAndOnConnectingAgain() {
        let store = ChatStore()
        store.apply(json: Data(#"{"type":"notice_choices.changed","person":"p1"}"#.utf8))
        #expect(store.noticeChoicesChanges == 1)
        store.apply(.hello(ServerMsgHello(rev: 0, minApp: "0.1.0", serverVersion: "0.1.0")))
        #expect(store.noticeChoicesChanges == 2)
    }

    @Test func aFileBeingWrittenShowsUntilItsStepEnds() {
        let store = ChatStore()
        store.select(chat: "c1")
        store.apply(json: Data(#"{"type":"turn.started","chat":"c1","turn":"t1","bot":"b1"}"#.utf8))
        store.apply(json: Data(#"{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Write","status":"running"}"#.utf8))
        store.apply(json: Data(#"{"type":"writing","chat":"c1","turn":"another","id":"x","path":"a.txt","lines":9,"text":"no"}"#.utf8))
        #expect(store.live?.writing == nil)
        store.apply(json: Data(#"{"type":"writing","chat":"c1","turn":"t1","id":"x","path":"a.txt","lines":2,"text":"one\ntwo"}"#.utf8))
        #expect(store.live?.writing?.lines == 2)
        store.apply(json: Data(#"{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Write","status":"completed"}"#.utf8))
        #expect(store.live?.writing == nil)
    }

    @Test func liveTurnStreamsAndGivesWayToTheSavedMessage() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        let all = try lines()
        // Through the tool and the second delta, before the saved answer.
        for line in all.prefix(7) { store.apply(json: line) }
        let live = try #require(store.live)
        #expect(live.parts.count == 3)
        if case .tool(let t) = live.parts[1] { #expect(t.status == .completed) } else { Issue.record("tool part") }
        if case .text(let t) = live.parts[2] { #expect(t.text == "dünya") } else { Issue.record("text part") }
        #expect(store.liveOpen && store.isLive("c1") && !store.isLive("c2"))
        // The saved answer ends the turn.
        for line in all.dropFirst(7) { store.apply(json: line) }
        #expect(store.live == nil && !store.liveOpen && !store.isLive("c1"))
    }

    @Test func aCardShowsInItsTurnAndWaitsUntilAnswered() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        store.apply(json: Data(#"{"type":"turn.started","chat":"c1","turn":"t1","bot":"b1"}"#.utf8))
        let pending = #"{"type":"card","rev":4,"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"question","questions":[{"id":"q1","question":"Hangi gün?","options":[{"id":"1","label":"Cuma"}]}]},"state":"pending","createdAt":1}}"#
        store.apply(json: Data(pending.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.live?.parts == [.card(PartCard(id: "k1"))])
        #expect(store.waitingCard?.id == "k1")
        store.apply(json: Data(pending.replacingOccurrences(of: "\"pending\"", with: "\"answered\"").utf8))
        #expect(store.live?.parts.count == 1)
        #expect(store.waitingCard == nil)
        #expect(store.lastRev == 4)
    }

    @Test func aWaitingCardNoLoadedMessageHoldsIsStillShown() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        let card = #"{"type":"card","rev":4,"card":{"id":"k9","chat":"c1","turn":"old","bot":"b1","spec":{"kind":"question","questions":[{"id":"q1","question":"Hangi gün?","options":[]}]},"state":"pending","createdAt":1}}"#
        store.apply(json: Data(card.utf8))
        #expect(store.unplacedCards(shown: store.messages).map(\.id) == ["k9"])
        store.apply(json: Data(#"{"type":"turn.started","chat":"c1","turn":"old","bot":"b1"}"#.utf8))
        store.apply(json: Data(card.replacingOccurrences(of: "\"rev\":4", with: "\"rev\":5").utf8))
        #expect(store.unplacedCards(shown: store.messages).isEmpty, "shown in its turn, not twice")
    }

    @Test func aStepKeepsItsTitleAndSaysWhyItFailed() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        store.apply(json: Data(#"{"type":"turn.started","chat":"c1","turn":"t1","bot":"b1"}"#.utf8))
        store.apply(json: Data(#"{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"running","title":"ls"}"#.utf8))
        store.apply(json: Data(#"{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"failed","error":"ls: nope"}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.live?.parts == [.tool(PartTool(id: "x", name: "Bash", status: .failed, title: "ls", error: "ls: nope"))])
    }

    @Test func anAppOlderThanTheServerAsksForIsToldToUpdate() throws {
        #expect(versionOlder("0.9.3", "0.10.0"))
        #expect(versionOlder("0.37", "0.37.1"))
        #expect(!versionOlder("0.37.0", "0.37.0"))
        #expect(!versionOlder("1.0.0-beta", "0.99.0"))
        #expect(!versionOlder("", "9.0.0"))
        let store = ChatStore()
        #expect(store.needsNewerApp("0.1.0") == nil)
        store.apply(json: Data(#"{"type":"hello","rev":0,"minApp":"0.40.0","serverVersion":"0.40.0"}"#.utf8))
        #expect(store.needsNewerApp("0.39.2") == "0.40.0")
        #expect(store.needsNewerApp("0.40.0") == nil)
    }

    @Test func pendingCopyGoesWhenTheServerSavesIt() throws {
        let store = ChatStore()
        store.select(chat: "c1")
        store.addPending(ChatMessage(id: "local", chat: "c1", author: .person(AuthorPerson(id: "p1", name: "Ada")),
                                     parts: [.text(PartText(text: "Merhaba"))], createdAt: 0, turn: nil,
                                     clientNonce: "n1", status: .done))
        #expect(store.pending.count == 1)
        store.apply(json: try lines()[1])
        #expect(store.pending.isEmpty)
        #expect(store.messages.count == 1)
    }

    @Test func everyChatKeepsItsMessagesForWhenItIsOpened() throws {
        let store = ChatStore()
        // The feed came while another chat was open; the first one's messages wait for it.
        store.select(chat: "c2")
        for line in try lines() { store.apply(json: line) }
        #expect(store.messages.isEmpty)
        store.select(chat: "c1")
        #expect(store.messages.count == 3)
        // The feed goes on from where it was.
        #expect(store.lastRev == 3)
        store.select(chat: "c2")
        #expect(store.messages.isEmpty)
    }

    @Test func catalogFollowsBotGroupAndChatEvents() {
        let store = ChatStore()
        store.apply(json: Data(#"{"type":"group","rev":1,"group":{"id":"g","name":"İş","position":1}}"#.utf8))
        store.apply(json: Data(#"{"type":"group","rev":2,"group":{"id":"h","name":"Ev","position":0}}"#.utf8))
        store.apply(json: Data(#"{"type":"bot","rev":3,"bot":{"id":"b","name":"Ada","group":"g","avatar":"🦉"}}"#.utf8))
        store.apply(json: Data(#"{"type":"chat","rev":4,"chat":{"id":"c","title":"Ada","bot":"b"}}"#.utf8))
        store.apply(json: Data(#"{"type":"bot","rev":5,"bot":{"id":"b","name":"Ada","archived":true}}"#.utf8))
        store.apply(json: Data(#"{"type":"group.deleted","rev":6,"id":"g"}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.groups.map(\.id) == ["h"])
        #expect(store.bots.count == 1)
        #expect(store.bots.first?.archived == true)
        #expect(store.bots.first?.group == nil)
        #expect(store.chats.map(\.id) == ["c"])
        #expect(store.lastRev == 6)
    }

    @Test func pinnedBotsAndTheirOrderFollowThePlacesEvent() {
        let store = ChatStore()
        let bots = ["a", "b", "c", "d"].map { Bot(id: $0, name: $0) }
        store.setCatalog(bots: bots, groups: [], chats: [], places: [BotPlace(bot: "c", pinned: true, position: 0)])
        #expect(store.isPinned("c"))
        #expect(!store.isPinned("a"))
        store.apply(json: Data(#"{"type":"places","rev":1,"person":"p","places":[{"bot":"d","pinned":true,"position":1},{"bot":"b","position":2}]}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.isPinned("c") && store.isPinned("d"))
        #expect(!store.isPinned("b"))
        // Placed bots by position, then the unplaced ones as they came.
        #expect(store.inOrder(bots).map(\.id) == ["c", "d", "b", "a"])
    }

    @Test func unknownEventsAndValuesDoNotStopTheFeed() {
        let store = ChatStore()
        store.select(chat: "c1")
        store.apply(json: Data(#"{"type":"reaction.added","rev":9}"#.utf8))
        store.apply(json: Data(#"{"type":"turn.snapshot","chat":"c1","turn":"t","bot":"b","parts":[{"kind":"image","hash":"x"},{"kind":"tool","id":"a","name":"Bash","status":"queued"}]}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.live?.parts.count == 2)
    }

    @Test func everyChatKeepsItsNewestLineForTheList() throws {
        // Started before the sample's messages were written, so the bot's are new to it.
        let store = ChatStore(now: Date(timeIntervalSince1970: 1))
        store.select(chat: "c2")
        for line in try lines() { store.apply(json: line) }
        #expect(store.messages.isEmpty)
        #expect(store.latest["c1"]?.id == "m3")
        #expect(store.unread == ["c1"])
        store.select(chat: "c1")
        #expect(store.unread.isEmpty)
        // The feed brought again after a reconnect leaves what was read as read.
        store.select(chat: "c2")
        for line in try lines() { store.apply(json: line) }
        #expect(store.unread.isEmpty)
        store.apply(json: Data(#"{"type":"messages.deleted","rev":4,"chat":"c1","ids":["m3"]}"#.utf8))
        #expect(store.latest["c1"] == nil)
    }

    @Test func whatWasWrittenBeforeTheAppStartedIsNotNew() throws {
        let store = ChatStore(now: Date(timeIntervalSince1970: 10))
        for line in try lines() { store.apply(json: line) }
        #expect(store.latest["c1"]?.id == "m3")
        #expect(store.unread.isEmpty)
    }

    @Test func aChatLeftForTheListGetsNewWordsMarked() throws {
        let store = ChatStore(now: Date(timeIntervalSince1970: 1))
        store.select(chat: "c1")
        store.hide(chat: "c1")
        let later = Int64(Date().timeIntervalSince1970 * 1000) + 60_000
        let reply = #"{"type":"message","rev":5,"message":{"id":"m9","chat":"c1","author":{"kind":"bot","id":"b1","name":"Claude"},"parts":[{"kind":"text","text":"Bitti"}],"createdAt":\#(later),"turn":"t9","clientNonce":null,"status":"done"}}"#
        store.apply(json: Data(reply.utf8))
        #expect(store.decodeErrors.isEmpty)
        #expect(store.unread == ["c1"])
        // Opening the same chat again, which stays selected, clears it.
        store.select(chat: "c1")
        #expect(store.unread.isEmpty)
    }

    @Test func theListIsCaughtUpOnceTheSavedChangesUpToHelloHaveCome() throws {
        let store = ChatStore()
        store.apply(json: Data(#"{"type":"hello","rev":3,"minApp":"0.1.0","serverVersion":"0.1.0"}"#.utf8))
        #expect(store.decodeErrors.isEmpty)
        let all = try lines().filter { !String(decoding: $0, as: UTF8.self).contains("\"hello\"") }
        for line in all {
            #expect(!store.caughtUp || store.lastRev == 3)
            store.apply(json: line)
        }
        #expect(store.caughtUp)
    }

    @Test func theFeedBringingThePastAgainLeavesTheBotsReadFromTheServer() {
        let store = ChatStore()
        store.setCatalog(bots: [Bot(id: "b1", name: "Kahya", avatar: "object:mascot-mint")], groups: [], chats: [])
        store.apply(.hello(ServerMsgHello(rev: 5, minApp: "0.1.0", serverVersion: "0.1.0")))
        // The bot's first face, from long before the list was read.
        store.apply(.bot(ServerMsgBot(rev: 1, bot: Bot(id: "b1", name: "Kahya", avatar: "object:chat"))))
        #expect(store.bots.first?.avatar == "object:mascot-mint")
        #expect(store.catalogStale)
        store.apply(.bot(ServerMsgBot(rev: 5, bot: Bot(id: "b1", name: "Kahya", avatar: "object:mascot-moon"))))
        #expect(store.caughtUp)
        #expect(store.bots.first?.avatar == "object:mascot-moon")
        // Read again from the server once caught up.
        store.setCatalog(bots: store.bots, groups: [], chats: [])
        #expect(!store.catalogStale)
        store.apply(.bot(ServerMsgBot(rev: 6, bot: Bot(id: "b1", name: "Kahya", avatar: "object:mascot-bell"))))
        #expect(store.bots.first?.avatar == "object:mascot-bell")
    }

    @Test func aDraftStaysWithItsChatUntilItIsOpenedAgain() {
        let store = ChatStore()
        store.keepDraft("half a thought", in: "a")
        store.keepDraft("   ", in: "b")
        #expect(store.takeDraft(of: "b") == "")
        #expect(store.takeDraft(of: "a") == "half a thought")
        // Taken once: the field holds it now.
        #expect(store.takeDraft(of: "a") == "")
    }

    @Test func wordsThatCouldNotBeSentWaitInTheirChatsDraft() {
        let store = ChatStore()
        store.addToDraft("not sent", in: "a")
        #expect(store.takeDraft(of: "a") == "not sent")
        store.keepDraft("half a thought  ", in: "b")
        store.addToDraft("not sent", in: "b")
        #expect(store.takeDraft(of: "b") == "half a thought\n\nnot sent")
        #expect(store.takeDraft(of: "b") == "")
    }

    private func form(_ state: String) -> Data {
        Data(#"{"type":"card","rev":\#(state == "pending" ? 1 : 2),"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"form","title":"Sign in","fields":[{"id":"user","kind":"text","label":"User"},{"id":"pass","kind":"text","label":"Password","secret":true}]},"state":"\#(state)","createdAt":1}}"#.utf8)
    }

    @Test func whatWasFilledInOnACardStaysUntilItIsAnsweredWithoutItsSecrets() throws {
        let store = ChatStore()
        store.apply(.hello(ServerMsgHello(rev: 1, minApp: "0", serverVersion: "1")))
        store.apply(json: form("pending"))
        let card = try #require(store.cards["k1"])
        store.keepAnswers(CardAnswers(written: ["user": "ada", "pass": "hunter2"]), on: card)
        #expect(store.answers(on: "k1") == CardAnswers(written: ["user": "ada"]))

        // It comes back after the app was ended, and the password is nowhere in what the phone keeps.
        let data = try JSONEncoder().encode(try #require(store.snapshot(me: nil, people: [])))
        #expect(!String(decoding: data, as: UTF8.self).contains("hunter2"))
        let again = ChatStore()
        again.restore(try JSONDecoder().decode(StoreSnapshot.self, from: data))
        #expect(again.answers(on: "k1")?.written == ["user": "ada"])

        // Only a password written keeps nothing; an answered card holds nothing more.
        store.keepAnswers(CardAnswers(written: ["pass": "hunter2"]), on: card)
        #expect(store.answers(on: "k1") == nil)
        again.apply(json: form("answered"))
        #expect(again.answers(on: "k1") == nil)
    }

    @Test func aSecretBeingTypedForACardIsNeverKept() {
        let store = ChatStore()
        let secret = #"{"type":"card","rev":1,"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"question","questions":[{"id":"q1","question":"Code?","secret":true}]},"state":"pending","createdAt":1}}"#
        store.apply(json: Data(secret.utf8))
        #expect(store.asksSecret(in: "c1"))
        store.keepDraft("123456", in: "c1")
        #expect(store.keptDrafts["c1"] == nil)
        // A message that could not be sent is still kept, to come back once the card is answered.
        store.addToDraft("not sent", in: "c1")
        #expect(store.keptDrafts["c1"] == "not sent")
        #expect(!store.asksSecret(in: "c2"))
    }
}
