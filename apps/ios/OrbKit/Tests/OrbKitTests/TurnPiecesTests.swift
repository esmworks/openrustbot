import Foundation
import Testing

@testable import OrbKit

@MainActor struct TurnPiecesTests {
    func words(_ row: ChatMessage) -> String {
        row.parts.compactMap {
            switch $0 {
            case .text(let t): t.text
            case .file(let f): "(\(f.name))"
            default: nil
            }
        }.joined(separator: " | ")
    }

    func said(_ rows: ChatRows) -> [String] { rows.messages.map { "\($0.id): \(words($0))" } }

    func message(_ id: String, _ author: String, at: Int, parts: String, turn: String? = nil) -> String {
        let turn = turn.map { #","turn":"\#($0)""# } ?? ""
        return #"{"type":"message","rev":\#(at),"message":{"id":"\#(id)","chat":"c","author":{"kind":"\#(author)","id":"x","name":"X"},"parts":\#(parts),"createdAt":\#(at),"status":"done"\#(turn)}}"#
    }

    @Test func whatComesWhileABotWorksStandsWhereItCameWhileItRunsAndAfter() throws {
        let store = ChatStore()
        store.select(chat: "c")
        func hear(_ json: String) { store.apply(json: Data(json.utf8)) }
        func write(_ text: String) { hear(#"{"type":"delta","chat":"c","turn":"t","text":"\#(text)"}"#) }
        func place(_ id: String) { hear(#"{"type":"turn.placed","chat":"c","turn":"t","message":"\#(id)"}"#) }
        func step(_ id: String) { hear(#"{"type":"tool","chat":"c","turn":"t","id":"\#(id)","name":"Bash","status":"completed"}"#) }
        let picture = #"[{"kind":"file","id":"f","name":"a.png","mime":"image/png","size":1}]"#
        hear(message("ask", "person", at: 1, parts: #"[{"kind":"text","text":"go"}]"#))
        hear(#"{"type":"turn.started","chat":"c","turn":"t","bot":"x"}"#)
        write("Starting.")
        step("s1")
        hear(message("p1", "bot", at: 2, parts: picture))
        place("p1")
        step("s2")
        hear(message("p2", "bot", at: 3, parts: picture))
        place("p2")
        write("Look at")
        hear(message("also", "person", at: 4, parts: #"[{"kind":"text","text":"and this"}]"#))
        place("also")
        write(" these.")
        write("\\n\\nThat too.")
        #expect(store.decodeErrors.isEmpty)
        #expect(said(store.rows { _ in false }) == ["ask: go", "~0: Starting.", "p1: (a.png)", "p2: (a.png)", "~2: Look at these.", "also: and this"])
        #expect(store.liveRest == [.text(PartText(text: "That too."))])

        // Saved, it reads the same; the first piece has the button that opens the steps, and the line of what is new
        // stands over the words before the new picture.
        let parts = String(decoding: try JSONEncoder().encode(try #require(store.live).parts), as: UTF8.self)
        hear(message("answer", "bot", at: 5, parts: parts, turn: "t"))
        #expect(store.live == nil)
        let rows = store.rows { _ in false }
        #expect(said(rows) == ["ask: go", "answer~0: Starting.", "p1: (a.png)", "p2: (a.png)", "answer~2: Look at these.", "also: and this", "answer: That too."])
        #expect(rows.folding == ["answer~0"])
        #expect(rows.line(over: "p1") == "answer~0" && rows.line(over: "p2") == "p2")
        #expect(rows.row(of: "answer") == 1)
        #expect(TurnPieces.saved(row: "answer~2") == "answer" && TurnPieces.saved(row: "~0") == nil)
        // Opened, the step between the two pictures shows in its place.
        #expect(store.rows { $0 == "t" }.messages.map(\.id).contains("answer~1"))
        // A deleted message leaves its turn whole there.
        hear(#"{"type":"messages.deleted","rev":9,"chat":"c","ids":["also"]}"#)
        #expect(said(store.rows { _ in false }).last == "answer: Look at these. | That too.")
    }

    @Test func wordsWrittenAfterTheAnswersLastLeaveNoEmptyReply() {
        let store = ChatStore()
        store.select(chat: "c")
        store.apply(json: Data(message("late", "person", at: 1, parts: #"[{"kind":"text","text":"more"}]"#).utf8))
        store.apply(json: Data(message("answer", "bot", at: 2, parts: #"[{"kind":"text","text":"Done."},{"kind":"message","id":"late"}]"#, turn: "t").utf8))
        #expect(said(store.rows { _ in false }) == ["answer~0: Done.", "late: more"])
    }

    @Test func codeBeingWrittenIsNotCutInTwo() {
        var parts: [Part] = [.text(PartText(text: "```\nlet a;"))]
        TurnPieces.place("m", in: &parts)
        TurnPieces.add("\n\nlet b;\n```", to: &parts)
        TurnPieces.add("\n\nDone.", to: &parts)
        #expect(parts == [.text(PartText(text: "```\nlet a;\n\nlet b;\n```")), .message(PartMessage(id: "m")), .text(PartText(text: "Done."))])
        parts = [.thought(PartThought(text: "hm", startedAt: 1))]
        TurnPieces.place("m", in: &parts)
        #expect(parts.count == 1, "nothing is written yet")
    }
}
