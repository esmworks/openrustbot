import Foundation
import Testing
@testable import OrbKit

@Suite struct RoutineDraftTests {
    @Test func aWhatsAppNumberIsSentAsItsDigitsAndAGroupAsItIs() {
        var s = RoutineSettings()
        s.whatsapp = WhatsAppTrigger(link: "l1", chat: " +90 (532) 123-45 67 ")
        #expect(s.tidied.whatsapp?.chat == "905321234567")
        s.whatsapp?.chat = "0090 532 123 45 67"
        #expect(s.tidied.whatsapp?.chat == "905321234567")
        s.whatsapp?.chat = "120363000000000001@g.us"
        #expect(s.tidied.whatsapp?.chat == "120363000000000001@g.us")
        s.whatsapp?.chat = "  "
        #expect(s.tidied.whatsapp?.chat == nil)
    }

    @Test func aTriggerThatNamesNothingIsToldBeforeItIsSent() {
        var s = RoutineSettings()
        #expect(s.problem == nil)
        s.slack = SlackTrigger(channel: "#general")
        #expect(s.problem == .slackChannel)
        s.slack?.channel = " C0123ABCD "
        #expect(s.tidied.problem == nil)
        s.teams = TeamsTrigger(channel: "general")
        #expect(s.tidied.problem == .teamsChannel)
        s.teams = nil
        s.table = TableTrigger(table: "")
        #expect(s.tidied.problem == .table)
        s.table = nil
        s.whatsapp = WhatsAppTrigger(link: "l1", wait: 601)
        #expect(s.tidied.problem == .whatsAppWait)
        s.whatsapp = nil
        s.watchTool = WatchedTool(connection: "crm", tool: "search", arguments: "[1]")
        #expect(s.tidied.problem == .toolArguments)
        s.watchTool?.arguments = " {\"q\": 1} "
        #expect(s.tidied.problem == nil)
        s.watchUrl = "https://example.com"
        #expect(s.tidied.problem == .toolAndPage)
    }

    @Test func aFilterFromTheListNamesItsAppUntilItIsChanged() throws {
        let app = try #require(HookApp.all.first { $0.id == "github" })
        let event = try #require(app.events.first { $0.id == "prMerged" })
        let filter = app.filter(for: event)
        #expect(HookApp.of(filter: filter)?.event == event)
        #expect(HookApp.of(filter: filter + "\nrepository.name=site") == nil)
        #expect(HookApp.of(filter: "action=opened") == nil)
    }

    /// The server reads the conditions, so an event it changed or added must be changed here too.
    @Test func theAppsAndEventsAreTheServers() throws {
        let source = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../../../../crates/protocol/src/hook_apps.rs").standardized
        let text = try String(contentsOf: source, encoding: .utf8)
        let theirs = text.matches(of: /[\[ ]e\("(\w+)", "([^"]*)"\)/).map { [String($0.1), String($0.2).replacingOccurrences(of: "\\n", with: "\n")] }
        #expect(theirs == HookApp.all.flatMap(\.events).map { [$0.id, $0.filter] })
        #expect(!theirs.isEmpty)
    }
}
