import Testing
@testable import OrbKit

@Suite struct BotLinksTests {
    @Test func aBotIsElsewhereByItsLinkAndNeverByItsName() {
        var links = BotLinks()
        links.read([LinkedBot(bot: "b1", link: "l1")], of: "home", names: ["b1": "Books"])
        links.read([LinkedBot(bot: "b7", link: "l1"), LinkedBot(bot: "b8", link: "l2")], of: "office", names: ["b7": "Accounts", "b8": "Books"])
        #expect(links.elsewhere("b1", on: "home", among: ["home", "office"]).map(\.name) == ["Accounts"])
        #expect(links.elsewhere("b8", on: "office", among: ["home", "office"]).isEmpty)
        #expect(links.elsewhere("b1", on: "home", among: ["home"]).isEmpty)
        links.unlinked("b7", on: "office")
        #expect(links.elsewhere("b1", on: "home", among: ["home", "office"]).isEmpty)
        links.forget("home")
        #expect(links.link(of: "b1", on: "home") == nil)
    }

    @Test func aBotJoinedAgainLeavesTheLinkItHad() {
        var links = BotLinks()
        links.read([LinkedBot(bot: "b1", link: "l1")], of: "home", names: ["b1": "Books"])
        links.read([LinkedBot(bot: "b7", link: "left over")], of: "office", names: ["b7": "Accounts"])
        links.linked("b7", named: "Accounts", to: "l1", on: "office")
        #expect(links.elsewhere("b1", on: "home", among: ["home", "office"]).map(\.name) == ["Accounts"])
        #expect(links.known["office"]?.count == 1)
        links.linked("b9", named: "New", to: "l1", on: "garage")
        #expect(links.bot(with: "l1", on: "garage") == "b9")
    }
}
