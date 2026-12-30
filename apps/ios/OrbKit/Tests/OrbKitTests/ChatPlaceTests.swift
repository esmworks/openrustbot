import Foundation
import Testing
@testable import OrbKit

@MainActor
struct ChatPlaceTests {
    func message(_ id: String, _ author: Author, _ parts: [Part], _ at: Int64) -> ChatMessage {
        ChatMessage(id: id, chat: "c", author: author, parts: parts, createdAt: at, status: .done)
    }

    let me = Author.person(AuthorPerson(id: "p", name: "Ada"))
    let bot = Author.bot(AuthorBot(id: "b", name: "Bot"))

    @Test func aSnoozeEndsInAnHourTomorrowAtNineOrOnTheNextMonday() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 3 * 3600)!
        // Wednesday 2 December 2026, 15:30 in a place three hours east of UTC.
        let wed = Date(timeIntervalSince1970: 1_796_214_600)
        let t = ChatPlace.snoozeTimes(now: wed, calendar: calendar)
        #expect(t.hour == wed.addingTimeInterval(3600))
        #expect(t.tomorrow == Date(timeIntervalSince1970: 1_796_277_600), "Thursday 3 December, 09:00 there")
        #expect(t.monday == Date(timeIntervalSince1970: 1_796_623_200), "Monday 7 December, 09:00 there")
        // On a Monday, before nine or after, the next Monday is a week on.
        for hours in [-2.0, 2.0] {
            let mon = t.monday.addingTimeInterval(hours * 3600)
            #expect(ChatPlace.snoozeTimes(now: mon, calendar: calendar).monday == t.monday.addingTimeInterval(7 * 86_400))
        }
    }

    @Test func theLogHasEachTurnThatTookStepsWithWhatWasAskedTheNewestFirst() {
        func said(_ t: String) -> Part { .text(PartText(text: t)) }
        func tool(_ name: String, _ status: ToolStatus) -> Part { .tool(PartTool(id: name, name: name, status: status)) }
        let turns = ActionLog.turns([
            message("1", me, [said("Find the invoices")], 1),
            message("2", bot, [tool("mcp__gmail__search", .completed), said("Found")], 2),
            message("3", me, [said("Thanks")], 3),
            message("4", bot, [said("Welcome")], 4),
            message("5", bot, [tool("mcp__openrustbot__notes_write", .failed)], 5),
        ])
        #expect(turns.count == 2, "a turn without steps is not in it")
        #expect(turns[0].at == 5 && turns[0].asked == nil, "a run no message asked for")
        #expect(turns[0].steps[0].name == "notes_write", "the bot's own tools by their names")
        #expect(turns[1].at == 1 && turns[1].asked == "Find the invoices")
        #expect(turns[1].steps[0].name == "gmail.search")
    }

    @Test func onlyThePersonsUnreadMessagesWaitAndAreForgottenWhenTheFeedConnectsAgain() {
        let store = ChatStore()
        store.me = "p"
        store.select(chat: "c")
        store.apply(.turnStarted(ServerMsgTurnStarted(chat: "c", turn: "t", bot: "b")))
        store.apply(.message(ServerMsgMessage(rev: 1, message: message("m1", me, [], 1))))
        store.apply(.message(ServerMsgMessage(rev: 2, message: message("m2", .person(AuthorPerson(id: "q", name: "Q")), [], 2))))
        let waits = [WaitingMessage(id: "m1", inTurn: true), WaitingMessage(id: "m2")]
        store.apply(.waiting(ServerMsgWaiting(chat: "c", messages: waits, otherWork: true)))
        #expect(store.waitingHere.map(\.message.id) == ["m1"], "another person's message is theirs to change")
        #expect(store.waitingHere[0].inTurn && store.waitsBehindOtherWork("c"))
        store.apply(.waiting(ServerMsgWaiting(chat: "c", messages: [], otherWork: false)))
        #expect(store.waitingHere.isEmpty && !store.waitsBehindOtherWork("c"))
    }
}
