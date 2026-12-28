import Foundation
import Testing
@testable import OrbKit

@Test func aBotIsOfferedTheAccountsOfItsOwnService() {
    let list = [
        AiAccountInfo(id: defaultAccount, kind: "claude", label: "", credential: "sign_in"),
        AiAccountInfo(id: "a", kind: "claude", label: "Work", credential: "token"),
        AiAccountInfo(id: "b", kind: "codex", label: "Work", credential: "sign_in"),
    ]
    #expect(accounts(list, for: "claude").map(\.id) == [defaultAccount, "a"])
    #expect(accounts(list, for: "codex").map(\.id) == [defaultAccount, "b"])
    #expect(accounts(list, for: "opencode").isEmpty)
    #expect(accounts([], for: "claude").isEmpty)
}
