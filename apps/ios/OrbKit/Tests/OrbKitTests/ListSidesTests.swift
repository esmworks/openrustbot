import Foundation
import Testing
@testable import OrbKit

struct ListSidesTests {
    func bot(_ id: String, owner: String = "me", group: String? = nil) -> Bot {
        var b = try! JSONDecoder().decode(Bot.self, from: Data(#"{"id":"\#(id)","name":"\#(id)","owner":"\#(owner)"}"#.utf8))
        b.group = group
        return b
    }

    func person(_ id: String, _ role: Role = .member) -> PersonInfo { PersonInfo(id: id, name: id, role: role) }

    let folder = OrbKit.Group(id: "folder", name: "Folder", position: 0)
    let space = OrbKit.Group(id: "space", name: "Space", position: 1, kind: .closed, members: ["me", "ada"])
    let other = OrbKit.Group(id: "other", name: "Other", position: 1, kind: .open, members: ["ada"])

    func sides(_ bots: [Bot], chats: [Chat] = [], role: Role = .member) -> ListSides {
        ListSides(bots: bots, groups: [folder, space, other], groupChats: chats, people: [person("me", role), person("ada")], me: "me")
    }

    @Test func aBotIsListedWhereItIsKept() {
        let s = sides([])
        #expect(s.section(of: bot("a")) == ListSides.own)
        #expect(s.section(of: bot("a", group: "folder")) == "folder")
        #expect(s.section(of: bot("a", owner: "ada", group: "space")) == "space")
        #expect(s.section(of: bot("a", owner: "ada")) == ListSides.shared)
        #expect(s.section(of: bot("a", group: "gone")) == ListSides.own)
    }

    @Test func theListHasTwoSidesOnlyWithSomethingOnEach() {
        #expect(!sides([]).twoSided)
        #expect(sides([bot("a"), bot("b", owner: "ada")]).twoSided)
        // A space the person is in counts though no bot is there yet, as bots are put in it from the list.
        #expect(sides([bot("a")]).twoSided)
        let alone = ListSides(bots: [bot("a"), bot("b", group: "space")], groups: [space], groupChats: [], people: [person("me")], me: "me")
        #expect(!alone.twoSided)
    }

    @Test func aMemberPutsOnlyTheirOwnBotsInSpacesTheyAreIn() {
        let s = sides([bot("a"), bot("b", owner: "ada")])
        #expect(s.mayMove(bot("a"), to: "space"))
        #expect(!s.mayMove(bot("a"), to: "other"))
        #expect(!s.mayMove(bot("b", owner: "ada"), to: "space"))
        #expect(!s.mayMove(bot("b", owner: "ada", group: "space"), to: ListSides.own))
        #expect(sides([], role: .admin).mayMove(bot("b", owner: "ada", group: "space"), to: ListSides.own))
        #expect(s.candidates(for: "space").map(\.id) == ["a"])
    }

    @Test func aMoveThatOpensOrClosesABotToPeopleIsAskedAbout() {
        let s = sides([])
        #expect(s.crossing(bot("a"), to: "space") == .into(space, others: 1))
        #expect(s.crossing(bot("a", group: "space"), to: ListSides.own) == .out(space, others: 1))
        #expect(s.crossing(bot("a", group: "space"), to: "space") == nil)
        #expect(s.crossing(bot("a"), to: "folder") == nil)
    }

    @Test func foldersSwapEvenAtOnePosition() {
        let s = sides([])
        #expect(s.swap("folder", by: -1).isEmpty)
        #expect(s.swap("folder", by: 1).map(\.position) == [1, 0])
        #expect(s.swap("space", by: 1).map(\.position) == [2, 1])
    }
}
