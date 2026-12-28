import Foundation
import Testing
@testable import OrbKit

@MainActor struct SummingUpTests {
    @Test func aTurnSumsUpUntilThatIsOverOrTheBotGoesOn() {
        let store = ChatStore()
        store.select(chat: "c")
        store.apply(.turnStarted(ServerMsgTurnStarted(chat: "c", turn: "t", bot: "b")))
        store.apply(json: Data(#"{"type":"summing_up","chat":"c","turn":"before","on":true}"#.utf8))
        #expect(store.live?.summingUp == false)
        store.apply(json: Data(#"{"type":"summing_up","chat":"c","turn":"t","on":true}"#.utf8))
        #expect(store.live?.summingUp == true)
        store.apply(json: Data(#"{"type":"summing_up","chat":"c","turn":"t","on":false}"#.utf8))
        #expect(store.live?.summingUp == false)
        store.apply(json: Data(#"{"type":"summing_up","chat":"c","turn":"t","on":true}"#.utf8))
        store.apply(.delta(ServerMsgDelta(chat: "c", turn: "t", text: "Hi")))
        #expect(store.live?.summingUp == false)
    }
}
