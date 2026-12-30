import Foundation
import Testing
@testable import OrbKit

struct ChatMediaTests {
    @Test func filesAReplyNamesAreFoundInCodeAndLinks() {
        #expect(namedPaths("Kapak: `out/kapak.png`, yine `out/kapak.png` ve [video](/data/klip.mp4)") == ["out/kapak.png", "/data/klip.mp4"])
        #expect(namedPaths("```\n`a.png`\n```\nbitti `b.png`") == ["b.png"], "a code block's lines are code")
        #expect(namedPaths("`cat notes.txt` ve [site](https://x.example/a.png)") == [])
        #expect(namedPaths("![k](sandbox:/data/k.png)") == ["/data/k.png"])
    }

    @Test func aPictureWhoseNameHasSpacesOrBracketsIsFoundFromItsLink() {
        #expect(namedPaths("[a](<out/yeni kapak (1).png>), [b](out/yeni%20kapak.png), [c](not a link.png)") == ["out/yeni kapak (1).png", "out/yeni kapak.png"])
        #expect(namedPaths("[a](<b) ve [kapak](out/k.png)") == ["out/k.png"])
        #expect(namedPaths("[a](<b) ve [kapak](<out/k.png>)") == ["out/k.png"])
    }

    @Test func onlyPicturesAndVideosAreShownEachOnce() {
        let parts: [Part] = [.text(PartText(text: "`a.PNG` ve `rapor.pdf`")), .text(PartText(text: "`a.PNG`, `b.mov`"))]
        let found = namedMedia(parts, in: "c1")
        #expect(found[0]?.map(\.name) == ["a.PNG"])
        #expect(found[1]?.map(\.kind) == [.video])
        #expect(MediaItem(PartFile(id: "", name: "a.png", mime: "image/png", size: 1)) == nil, "not on the server yet")
    }

    @Test func inlineCodeThatNamesAFileOpensIt() throws {
        let words = shownWords("Hazır: `out/yıllık.xlsx`, `cat a.txt`\n```\nb.pdf\n```")
        let links = words.runs.compactMap(\.link)
        #expect(links.count == 1)
        #expect(try replyLink(#require(links.first)) == .file("out/yıllık.xlsx"))
    }

    @Test func aPictureInTheWordsIsALinkToIt() throws {
        let words = shownWords("![kapak](/data/shared/k.png) bitti")
        #expect(String(words.characters).contains("kapak"))
        #expect(try replyLink(#require(words.runs.compactMap(\.link).first)) == .file("/data/shared/k.png"))
    }
}
