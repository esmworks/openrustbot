import Foundation
import Testing
@testable import OrbKit

struct ReplyLinksTests {
    /// What the link a bot wrote as `[…](to)` opens, read from the words as they are drawn.
    private func opened(_ to: String) throws -> ReplyLink? {
        let link = try #require(shownWords("The [table](\(to)) is ready.").runs.compactMap(\.link).first, "\(to) is not drawn as a link")
        return replyLink(link)
    }

    @Test func aLinkToAFileAsksTheServerForItsPath() throws {
        for (to, path) in [
            ("sandbox:/data/group-workspaces/c-1/table.csv", "/data/group-workspaces/c-1/table.csv"),
            ("sandbox:out/table.csv", "out/table.csv"),
            // The server takes this prefix off itself.
            ("file:///data/x.pdf", "file:///data/x.pdf"),
            ("/data/x.pdf", "/data/x.pdf"),
            ("out/x.PDF", "out/x.PDF"),
            ("x.pdf", "x.pdf"),
            // Escaped by the Markdown reader, or by the bot itself: the server is asked for the name as it is.
            ("sandbox:/data/çizelge.csv", "/data/çizelge.csv"),
            ("/data/%C3%A7izelge.csv", "/data/çizelge.csv"),
            ("/data/my%20files/x.pdf", "/data/my files/x.pdf"),
            ("/data/3E%20Kural%20Defteri.md", "/data/3E Kural Defteri.md"),
            ("</data/3E Kural Defteri.md>", "/data/3E Kural Defteri.md"),
            ("/data/50%.csv", "/data/50%.csv"),
            ("/data/a#1.csv", "/data/a#1.csv"),
            ("/data/a?b.csv", "/data/a?b.csv"),
        ] {
            #expect(try opened(to) == .file(path), "\(to)")
        }
    }

    @Test func webAndMailLinksOpenAsAddressesEvenWhenTheyEndLikeAFile() throws {
        for to in ["https://example.com/x.pdf", "http://example.com/a?b=c%20d", "mailto:someone@example.com"] {
            #expect(try opened(to) == .web(#require(URL(string: to))), "\(to)")
        }
    }

    @Test func aChatsLinkOpensThatChat() throws {
        #expect(try opened("openrustbot://chat/c-1") == .chat("c-1"))
    }

    @Test func everyOtherLinkIsRefused() throws {
        for to in [
            "sandbox:https://example.com/a.png", "sandbox:javascript:x.html", "sandbox:", "sandbox:sandbox:/data/x.csv", "other:/data/x.csv",
            "openrustbot://connect?code=ABCDE-FGHJK", "openrustbot://pair?url=https%3A%2F%2Fbot.example.com&code=AB-1", "javascript:alert(1)", "tel:123", "v1.2", "/data/out/", "/data/.csv", "/data/run.sh",
        ] {
            #expect(try opened(to) == nil, "\(to)")
        }
    }
}
