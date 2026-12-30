import Foundation
import Testing
@testable import OrbKit

struct WorkbookTests {
    let turkish = Locale(identifier: "tr_TR")
    let american = Locale(identifier: "en_US")

    func book() throws -> Workbook {
        try Workbook(Data(contentsOf: #require(Bundle.module.url(forResource: "book", withExtension: "xlsx"))), locale: turkish)
    }

    @Test func aSheetsCellsShowAsTheirFormatsSay() throws {
        let book = try book()
        #expect(book.sheets.map(\.name) == ["Faturalar", "Boş"], "a hidden sheet is left out")
        let sheet = book.sheets[0]
        #expect(sheet.columns == ["A", "B", "C", "D", "E", "F", "G"])
        #expect(sheet.rows.prefix(4).map(\.number) == [1, 2, 3, 5], "a hidden row is left out")
        #expect(!sheet.cut)
        #expect(sheet.rows[1].cells.prefix(5).map(\.shown) == ["00123", "Yılmaz İnşaat", "12.500,50 TL", "22.12.2026", "20%"])
        #expect(sheet.rows[1].cells.prefix(5).map(\.typed) == ["00123", "Yılmaz İnşaat", "12500,5", "22.12.2026", "20%"])
        #expect(sheet.rows[2].cells[4].typed == "7%")
        #expect(sheet.rows[3].cells[1].shown == "TRUE")
        #expect(sheet.rows[3].cells[2].shown == "13.500,40 TL")
        #expect(sheet.rows[3].cells[2].typed == "=SUM(C2:C3)")
        #expect(sheet.rows[3].cells[3].shown == "=C5*2", "a formula nobody worked out shows itself")
        // An empty cell still has its format, for what is typed there.
        #expect(sheet.rows[2].cells[3].format.kind == .date)
        #expect(!book.sheets[1].rows.isEmpty, "an empty sheet has room to write in")
    }

    @Test func whatIsNoWorkbookIsRefused() throws {
        #expect(throws: Workbook.Broken.self) { try Workbook(Data("not a workbook at all, only words".utf8)) }
        let whole = try Data(contentsOf: #require(Bundle.module.url(forResource: "book", withExtension: "xlsx")))
        for cut in [40, whole.count / 2, whole.count - 30] {
            #expect(throws: Workbook.Broken.self) { try Workbook(whole.prefix(cut)) }
        }
    }

    @Test func cellNamesAreReadAndWritten() {
        #expect([0, 25, 26, 701, 702].map(Workbook.letters) == ["A", "Z", "AA", "ZZ", "AAA"])
        #expect(Workbook.place("AB12").map { [$0.column, $0.row] } == [27, 12])
        #expect(Workbook.place("12") == nil)
    }

    @Test func typedWordsAreWhatThePersonMeansByThem() {
        let en = { (typed: String) in SheetWords(locale: american).value(typed, .general) }
        #expect(["12", "-3.5", "12,5", "1.250,50", "1,250"].map(en) == [.whole(12), .number(-3.5), .number(12.5), .number(1250.5), .whole(1250)])
        #expect(["%15", "15%", "7,5%"].map(en) == [.text("%15"), .number(0.15), .number(0.075)])
        #expect([" ", "=A1*2", "'=A1", "'12", "true"].map(en) == [.empty, .text("=A1*2"), .text("'=A1"), .text("12"), .yes(true)])
        #expect(["05321234567", "0", "12345678901234567890", "Vida, somun"].map(en) == [.text("05321234567"), .whole(0), .text("12345678901234567890"), .text("Vida, somun")])
        #expect(en("2026-12-22") == .text("2026-12-22"), "a date in a cell that shows no dates stays as typed")
        let tr = { (typed: String) in SheetWords(locale: turkish).value(typed, .general) }
        #expect(["1.250", "1.250,50", "1,250", "12,5", "12.5", "1.25"].map(tr) == [.whole(1250), .number(1250.5), .number(1.25), .number(12.5), .number(12.5), .number(1.25)])
    }

    @Test func aCellsFormatSaysWhatANumberTypedInItIs() {
        let day = CellFormat(code: "dd.mm.yyyy")
        #expect(SheetWords(locale: american).value("3/5/2026", day) == .whole(46086))
        #expect(SheetWords(locale: turkish).value("05/03/2026", day) == .whole(46086))
        #expect(SheetWords(locale: turkish).value("2026-03-05", day) == .whole(46086))
        #expect(SheetWords(locale: turkish).value("12/25/2026", day) == .text("12/25/2026"), "never turned round to find a day")
        #expect(SheetWords(locale: turkish).value("05.03.2026 18:00", CellFormat(code: "dd.mm.yyyy hh:mm")) == .number(46086.75))
        let percent = CellFormat(code: "0%")
        #expect(["20", "20%", "7,5", "7", "=A1"].map { SheetWords(locale: turkish).value($0, percent) } == [.number(0.2), .number(0.2), .number(0.075), .number(0.07), .text("=A1")])
        let text = CellFormat(code: "@")
        #expect(["20", "1.250", "true", "=A1", ""].map { SheetWords(locale: turkish).value($0, text) } == [.text("20"), .text("1.250"), .text("true"), .text("'=A1"), .empty])
    }

    @Test func whatTheBoxHoldsIsReadBackAsTheSameNumber() {
        for id in ["en_US", "en_GB", "tr_TR", "de_DE", "fr_FR", "ru_RU", "ar_EG", "hi_IN", "zh_CN", "vi_VN", "pt_BR"] {
            for from1904 in [false, true] {
                let words = SheetWords(locale: Locale(identifier: id), from1904: from1904)
                for (code, numbers) in [
                    ("General", [12.5, -0.001, 1250.5, 1.25, 1e20]), ("0%", [0.15, 0.07, 0.075, 1.5]), ("dd.mm.yyyy", [46378, 46086, 1, 59, 61]),
                    ("dd.mm.yyyy hh:mm", [46378.75, 46378]), ("hh:mm", [0.5, 0.75, 1.5]), ("[h]:mm", [1.5, 0.25]),
                ] as [(String, [Double])] {
                    let format = CellFormat(code: code)
                    for n in numbers {
                        let typed = words.typed(n, format)
                        let back: Double? = switch words.value(typed, format) {
                        case .whole(let w): Double(w)
                        case .number(let d): d
                        default: nil
                        }
                        #expect(back.map { abs($0 - n) <= abs(n) * 1e-9 } == true, "\(id) \(code): \(n) as \(typed)")
                    }
                }
            }
        }
    }

    @Test func aChangeIsSentAsTheServerReadsIt() throws {
        let cells: [String: CellValue] = ["A1": .empty, "B1": .whole(3), "C1": .number(0.5), "D1": .yes(true), "E1": .text("=A1")]
        let sent = try JSONSerialization.jsonObject(with: JSONEncoder().encode(cells)) as? [String: Any]
        #expect(sent?["A1"] is NSNull)
        #expect(sent?["B1"] as? Int == 3)
        #expect(sent?["C1"] as? Double == 0.5)
        #expect(sent?["D1"] as? Bool == true)
        #expect(sent?["E1"] as? String == "=A1")
    }
}
