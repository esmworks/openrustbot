import Foundation
import Testing
@testable import OrbKit

struct MarksTests {
    func marked(_ id: String, _ event: ChatEvent?, author: Author = .system(AuthorSystem())) -> ChatMessage {
        ChatMessage(id: id, chat: "c", author: author, parts: [.text(PartText(text: "words"))], createdAt: 1, status: .done, event: event)
    }

    func run(_ id: String, _ run: String) -> ChatMessage {
        marked(id, .routineRun(ChatEventRoutineRun(routine: "r", run: run, name: "Kontrol")))
    }

    func bot(_ id: String) -> ChatMessage {
        marked(id, nil, author: .bot(AuthorBot(id: "b", name: "Bot")))
    }

    func between(_ id: String, chat: String, sent: Bool) -> ChatMessage {
        marked(id, .botMessage(ChatEventBotMessage(bot: "other", chat: chat, sent: sent)))
    }

    @Test func aRunDrawsOneLineForAllItsStepsAndAnUnknownEventNone() {
        var shown: Set<String> = []
        #expect(Marks.draws(run("m1", "run-1"), shown: &shown))
        #expect(!Marks.draws(run("m2", "run-1"), shown: &shown), "a later step of the same run")
        #expect(Marks.draws(run("m3", "run-2"), shown: &shown), "the next run")
        #expect(!Marks.draws(marked("m4", .unknown("later")), shown: &shown))
        #expect(Marks.draws(between("m5", chat: "x", sent: true), shown: &shown))
        #expect(!Marks.draws(bot("m6"), shown: &shown), "a plain message")
        #expect(Marks.lines([run("a", "r1"), run("b", "r1"), bot("c"), between("d", chat: "x", sent: false)]) == ["a", "d"])
    }

    @Test func aRunGoesWhileATurnRunsAndNoBotHasAnsweredSince() {
        let going = [run("m1", "r1"), marked("m2", nil, author: .person(AuthorPerson(id: "p", name: "P")))]
        #expect(Marks.words(going, at: 0, live: true) == .runGoing)
        #expect(Marks.words(going, at: 0, live: false) == .runDone)
        #expect(Marks.words(going + [bot("m3")], at: 0, live: true) == .runDone)
    }

    @Test func routineChangesNameTheirChange() {
        func change(_ c: RoutineChange) -> [ChatMessage] {
            [marked("m", .routine(ChatEventRoutine(routine: "r", name: "n", change: c)))]
        }
        #expect(Marks.words(change(.created), at: 0, live: false) == .routineCreated)
        #expect(Marks.words(change(.updated), at: 0, live: false) == .routineUpdated)
        #expect(Marks.words(change(.deleted), at: 0, live: false) == .routineDeleted)
        #expect(Marks.words(change(.stopped), at: 0, live: false) == .routineStopped)
        #expect(Marks.words(change(.unknown("x")), at: 0, live: false) == .routineUpdated)
    }

    @Test func anAnswerToAnAskShownHereDrawsNoLineOfItsOwn() {
        var shown: Set<String> = []
        #expect(Marks.draws(between("m1", chat: "x", sent: true), shown: &shown), "the ask")
        #expect(!Marks.draws(between("m2", chat: "x", sent: false), shown: &shown), "its answer, counted on the ask's line")
        #expect(Marks.draws(between("m3", chat: "y", sent: false), shown: &shown), "a message another bot started")
        #expect(Marks.draws(between("m4", chat: "x", sent: true), shown: &shown), "the next ask")
        #expect(Marks.words([between("m", chat: "x", sent: false)], at: 0, live: false) == .exchange)
        #expect(Marks.words([bot("m")], at: 0, live: false) == nil)
    }

    @Test func aLineShowsOnlyItsOwnAskOfTheExchange() {
        func said(_ id: String, _ bot: String, _ at: Int64) -> ChatMessage {
            ChatMessage(id: id, chat: "x", author: .bot(AuthorBot(id: bot, name: bot)), parts: [.text(PartText(text: "words"))], createdAt: at, status: .done)
        }
        // `asker` writes to `own` twice; `own` answers the first ask twice and the second once.
        let messages = [said("a1", "asker", 10), said("r1", "own", 20), said("r2", "own", 25), said("a2", "asker", 30), said("r3", "own", 40)]
        func ids(_ at: Int64) -> [String] { Marks.ask(messages, own: "own", at: at).map(\.id) }
        #expect(ids(10) == ["a1", "r1", "r2"], "the line is written just after its ask")
        #expect(ids(31) == ["a2", "r3"])
        #expect(ids(5).isEmpty, "a line older than every ask")
    }

    @Test func aBotIsNamedWhereItIsNotPlainFromTheChat() {
        #expect(!Marks.namesBot(chat: Chat(id: "c", title: "t", bot: "b"), bot: "b", speakers: 1))
        #expect(Marks.namesBot(chat: Chat(id: "c", title: "t", bot: "b"), bot: "other", speakers: 1))
        #expect(Marks.namesBot(chat: Chat(id: "c", title: "t", bot: "b", fromBot: "o"), bot: "b", speakers: 1))
        #expect(!Marks.namesBot(chat: nil, bot: "b", speakers: 1))
        #expect(Marks.namesBot(chat: nil, bot: "b", speakers: 2))
    }
}
