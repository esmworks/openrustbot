import Foundation
import Testing
@testable import OrbKit

struct LinksTests {
    @Test func onlyWebAndMailAddressesOpen() throws {
        #expect(webLink("https://example.com/a?b=c") != nil)
        #expect(webLink("HTTP://example.com") != nil)
        #expect(webLink("mailto:someone@example.com") != nil)
        let base = try #require(URL(string: "https://bots.example.com"))
        #expect(webLink("/p/abc", relativeTo: base)?.absoluteString == "https://bots.example.com/p/abc")
        for refused in ["openrustbot://connect?code=ABCDE-FGHJK", "file:///etc/passwd", "javascript:alert(1)", "tel:123", "https://", "mailto:", ""] {
            #expect(webLink(refused) == nil, "\(refused)")
        }
    }
}
