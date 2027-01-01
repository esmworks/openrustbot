import Foundation
import Testing
@testable import OrbKit

struct DocumentWordsTests {
    @Test func aReportIsReadInHeadingsParagraphsAndTables() {
        let text = "# Price check\n\nRead: 01.01.2027.\nRows: 118\n\n## Missing (118)\n| Field | Missing |\n|---|---:|\n| HP | 13 |\n\nAll of one brand.\n\n## Examples\n- Empty: [ML80FB](https://example.com/p/1)\n- Other"
        #expect(documentBlocks(text) == [
            .heading(1, "Price check"),
            .words("Read: 01.01.2027. Rows: 118"),
            .heading(2, "Missing (118)"),
            .table(WordTable(header: ["Field", "Missing"], rows: [["HP", "13"]])),
            .words("All of one brand."),
            .heading(2, "Examples"),
            .words("- Empty: [ML80FB](https://example.com/p/1)\n- Other"),
        ])
    }

    @Test func aFileWrittenOnWindowsReadsTheSame() {
        #expect(documentBlocks("\u{FEFF}# Plan\r\n\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n") == [
            .heading(1, "Plan"),
            .table(WordTable(header: ["a", "b"], rows: [["1", "2"]])),
        ])
    }

    @Test func marksInsideACodeBlockAreItsOwnLines() {
        #expect(documentBlocks("Run:\n```sh\n# install\n\n---\n| a | b |\n```\nDone") == [
            .words("Run:"), .code("# install\n\n---\n| a | b |"), .words("Done"),
        ])
        #expect(documentBlocks("````\n```\nx\n```\n````") == [.code("```\nx\n```")], "a longer fence holds a shorter one")
        #expect(documentBlocks("- a\n  ```\n  b\n    c\n  ```") == [.words("- a"), .code("b\n  c")])
        #expect(documentBlocks("~~~\nnever closed") == [.code("never closed")])
    }

    @Test func headingsAreReadHoweverTheyAreWritten() {
        #expect(documentBlocks("Title\n===\nPart\n---\n### Small ###\n# C#\n#tag\n#") == [
            .heading(1, "Title"), .heading(2, "Part"), .heading(3, "Small"), .heading(1, "C#"), .words("#tag"),
        ])
    }

    @Test func aLineOfDashesUnderAListOrATableCrossesThePage() {
        #expect(documentBlocks("- a\n---\n| a | b |\n|---|---|\n| 1 | 2 |\n---\n> q\n\n* * *\nend") == [
            .words("- a"), .rule,
            .table(WordTable(header: ["a", "b"], rows: [["1", "2"]])), .rule,
            .quote("q"), .rule,
            .words("end"),
        ])
    }

    @Test func aLineBrokenAtItsWritersWidthRunsOnAndOneBrokenOnPurposeDoesNot() {
        #expect(documentBlocks("one\n  two  \nthree\\\nfour\n\nfive") == [.words("one two\nthree\nfour"), .words("five")])
        #expect(documentBlocks("> a\n> b\n>\n> c") == [.quote("a b\n\nc")])
        #expect(documentBlocks("ends with two \\\\\nnext") == [.words("ends with two \\\\ next")])
    }

    @Test func aListKeepsItsItemsAndJoinsTheirLines() {
        #expect(documentBlocks("Intro\nends:\n- one\n  goes on\n  - inner\n    too\n* two") == [
            .words("Intro ends:\n- one goes on\n  - inner too\n* two"),
        ])
        #expect(documentBlocks("3. c\n4. d\n   on") == [.words("3. c\n4. d on")])
        #expect(documentBlocks("It began in\n2026. Then\nmore") == [.words("It began in 2026. Then more")])
    }

    @Test func linesSetInByFourSpacesAreCodeButNotUnderAListsItem() {
        #expect(documentBlocks("Run:\n\n    a\n      b") == [.words("Run:"), .code("a\n  b")])
        #expect(documentBlocks("1. a\n\n    more\n    of it\n\n    and more") == [.words("1. a"), .words("    more of it"), .words("    and more")])
    }

    @Test func onlyWebAndMailLinksStayLinksInAFile() {
        let shown = documentWords("[a](https://example.com) [b](out/b.pdf) `c.csv` [d](#part)")
        #expect(String(shown.characters) == "a b c.csv d")
        #expect(shown.runs.compactMap(\.link) == [URL(string: "https://example.com")])
    }

    @Test func aFileThatIsNoPageIsLeftToQuickLook() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).md")
        defer { try? FileManager.default.removeItem(at: file) }
        try Data("# Plan".utf8).write(to: file)
        #expect(documentBlocks(at: file) == [.heading(1, "Plan")])
        for other in [Data(), Data([0xFF, 0xFE, 0x41, 0x00]), Data(repeating: 0x61, count: 1_000_001)] {
            try other.write(to: file)
            #expect(documentBlocks(at: file) == nil)
        }
    }
}
