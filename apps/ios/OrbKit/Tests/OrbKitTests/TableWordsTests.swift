import Testing
@testable import OrbKit

struct TableWordsTests {
    @Test func aTableIsPutInTheOrderOfAColumnAndTurnedRound() throws {
        let table = try #require(wordTables("Prices:\n\n| Item | Price |\n|---|---:|\n| Lamp | 1.250,50 |\n| Cup | 9 |\n| Desk | **300** |\n| Rug | |\n\nThat is all.").first)
        let names = { (rows: [[String]]) in rows.map { $0[0] } }
        #expect(names(table.sorted(by: 1, down: false)) == ["Rug", "Cup", "Desk", "Lamp"], "as numbers")
        #expect(names(table.sorted(by: 1, down: true)) == ["Lamp", "Desk", "Cup", "Rug"])
        #expect(names(table.sorted(by: 0, down: false)) == ["Cup", "Desk", "Lamp", "Rug"])
        #expect(table.sorted(by: 5, down: false) == table.rows)
    }

    @Test func aReplysTablesCopyAsMarkdownAndAsCsv() throws {
        let reply = "Here:\n\n| Name | Price |\n|:-----|------:|\n| Fan, 40 cm | `12` |\n| \"Big\" \\| small | **8** |\n\nAnd code:\n```\n| a | b |\n|---|---|\n```\n"
        let found = wordTables(reply)
        #expect(found.count == 1, "a table in a code block is not one")
        let table = try #require(found.first)
        #expect(table.markdown == "| Name | Price |\n| --- | --- |\n| Fan, 40 cm | `12` |\n| \"Big\" \\| small | **8** |")
        #expect(table.csv == "Name,Price\n\"Fan, 40 cm\",12\n\"\"\"Big\"\" | small\",8")
    }

    @Test func aNumberIsReadHoweverItsMarksAreWritten() {
        #expect(writtenNumber("1.250.000") == 1_250_000)
        #expect(writtenNumber("1,250,000.5") == 1_250_000.5)
        #expect(writtenNumber("12,5") == 12.5)
        #expect(writtenNumber("1.2.3") == nil)
    }
}
