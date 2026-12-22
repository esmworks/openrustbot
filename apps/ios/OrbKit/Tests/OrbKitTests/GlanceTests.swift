import Foundation
import Testing
@testable import OrbKit

private func bot(_ id: String, at: Int64) -> Glance.Bot {
    Glance.Bot(id: id, name: id, color: nil, chat: "c-\(id)", words: "…", at: at)
}

@Test func aNoticeBringsItsBotToTheTopAndCountsItsChatOnce() {
    var glance = Glance(server: "s", bots: [bot("ada", at: 1), bot("bora", at: 3)], unread: [])
    #expect(glance.bots.map(\.id) == ["bora", "ada"])
    glance.heard(chat: "c-ada", words: "Done", at: 5)
    glance.heard(chat: "c-ada", words: "Done, really", at: 6)
    #expect(glance.bots.first?.words == "Done, really")
    #expect(glance.unread == ["c-ada"])
    // A group's chat has no row, and still waits to be read.
    glance.heard(chat: "group", words: "Hi", at: 7)
    #expect(glance.unread.count == 2 && glance.bots.count == 2)
}

@Test func theBotsWithSomethingToReadComeFirst() {
    let glance = Glance(server: "s", bots: [bot("ada", at: 1), bot("bora", at: 3), bot("cem", at: 2)], unread: ["c-ada"])
    #expect(glance.ordered.map(\.id) == ["ada", "bora", "cem"])
}

@Test func onlyAChangeIsWritten() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    var glance = Glance(server: "s", bots: [bot("ada", at: 1)], unread: [])
    #expect(glance.save(to: folder))
    #expect(!glance.save(to: folder))
    glance.unread = ["c-ada"]
    #expect(glance.save(to: folder))
    #expect(Glance.load(from: folder) == glance)
}
