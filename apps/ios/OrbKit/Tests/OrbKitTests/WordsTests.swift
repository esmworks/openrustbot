import Foundation
import Testing
@testable import OrbKit

struct WordsTests {
    @Test func inlineMarksAreDrawnAndBlockMarksBecomeWhatTheyMean() {
        let shown = shownWords("# Plan\n- **Cuma** gelir\n  * alt\n50% done, `code` and [link](https://example.com)")
        let text = String(shown.characters)
        #expect(text == "Plan\n• Cuma gelir\n  • alt\n50% done, code and link")
        #expect(shown.runs.contains { $0.link == URL(string: "https://example.com") })
        #expect(shown.runs.contains { $0.inlinePresentationIntent?.contains(.stronglyEmphasized) == true })
    }

    @Test func linesInACodeBlockAreLeftAsWritten() {
        let shown = shownWords("Run:\n```sh\n# install\n- name: x\n```\n- after")
        #expect(String(shown.characters) == "Run:\n# install\n- name: x\n• after")
        #expect(shown.runs.contains { String(shown[$0.range].characters) == "# install\n- name: x" && $0.inlinePresentationIntent == .code })
        #expect(String(shownWords("```\nnever closed").characters) == "never closed")
    }

    @Test func paragraphsReadApartAreDrawnAsTheWholeIs() {
        // Read a paragraph at a time, from what was read before where it can: a reply streaming in, then whole.
        let growing = ["**Bir** iki", "**Bir** iki\n\nüç *dö", "**Bir** iki\n\nüç *dört*\n  \nbeş"]
        let drawn = ["Bir iki", "Bir iki\n\nüç *dö", "Bir iki\n\nüç dört\n  \nbeş"]
        for (text, words) in zip(growing, drawn) {
            #expect(String(shownWords(text).characters) == words)
        }
        let whole = shownWords(growing[2])
        #expect(whole.runs.contains { String(whole[$0.range].characters) == "Bir" && $0.inlinePresentationIntent?.contains(.stronglyEmphasized) == true })
        #expect(whole.runs.contains { String(whole[$0.range].characters) == "dört" && $0.inlinePresentationIntent?.contains(.emphasized) == true })
    }

    @Test func plainWordsComeBackAsWritten() {
        #expect(String(shownWords("Fiyat 3.5 TL, #etiket ve %d").characters) == "Fiyat 3.5 TL, #etiket ve %d")
        #expect(String(shownWords("1. bir\n2. iki").characters) == "1. bir\n2. iki")
    }

    @Test func aTableIsDrawnApartFromTheWordsAroundIt() {
        let text = "Rapor\n\n| Alan | Değer |\n|---|:--:|\n| Ciro | 49.151,03 |\n| Not | a \\| b |\n| Kısa |\n\nKontroller tamam."
        #expect(wordBlocks(text) == [
            .words("Rapor"),
            .table(WordTable(header: ["Alan", "Değer"], rows: [["Ciro", "49.151,03"], ["Not", "a | b"], ["Kısa", ""]])),
            .words("Kontroller tamam."),
        ])
    }

    @Test func aBreakTagInACellIsALineBreakButNotInCode() {
        let text = "| Ad<BR/>ve yer | Not |\n|---|---|\n| Ada<br>İzmir<br />Türkiye | `<br>` ve <ad> |"
        #expect(wordBlocks(text) == [
            .table(WordTable(header: ["Ad\nve yer", "Not"], rows: [["Ada\nİzmir\nTürkiye", "`<br>` ve <ad>"]])),
        ])
        #expect(wordBlocks("a <br> b") == [.words("a <br> b")])
    }

    @Test func pipesWithoutARuleUnderThemOrInCodeStayWords() {
        #expect(wordBlocks("a | b\nc | d") == [.words("a | b\nc | d")])
        let code = "```\n| a | b |\n|---|---|\n```"
        #expect(wordBlocks(code) == [.words(code)])
        #expect(wordBlocks("") == [])
    }

    @Test func quotedLinesAreDrawnApartWithoutTheirMarks() {
        let text = "Bak:\n> You wrote: **Merhaba**\n>\n>> iç içe\n  > girintili\nSon"
        #expect(wordBlocks(text) == [
            .words("Bak:"),
            .quote("You wrote: **Merhaba**\n\niç içe\ngirintili"),
            .words("Son"),
        ])
        #expect(wordBlocks("```\n> komut\n```") == [.words("```\n> komut\n```")])
        #expect(wordBlocks("a > b") == [.words("a > b")])
    }
}
