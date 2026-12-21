import Foundation
import Testing
@testable import OrbKit

struct BrowserGlanceTests {
    func tool(_ name: String, _ status: String) -> Part {
        let json = #"{"kind":"tool","id":"\#(name)","name":"\#(name)","status":"\#(status)"}"#
        return try! JSONDecoder().decode(Part.self, from: Data(json.utf8))
    }

    @Test func onlyThisServersBrowserToolsCount() {
        #expect(Browsing.tool("browser_open") == "browser_open")
        #expect(Browsing.tool("mcp__openrustbot__browser_click") == "browser_click")
        #expect(Browsing.tool("mcp__playwright__browser_navigate") == nil)
        #expect(Browsing.tool("mcp__openrustbot__notes_write") == nil)
        #expect(Browsing.tool("web_fetch") == nil)
    }

    @Test func aTurnThatUsedTheBrowserStaysInItAndAToolRunByNameOnlyMayBe() {
        #expect(Browsing.of([tool("Bash", "running")]) == .no)
        #expect(Browsing.of([tool("mcp__openrustbot__browser_open", "done"), tool("Bash", "running")]) == .yes(doing: nil))
        #expect(Browsing.of([tool("mcp__openrustbot__browser_open", "done"), tool("mcp__openrustbot__browser_read", "running")]) == .yes(doing: "browser_read"))
        #expect(Browsing.of([tool("mcp__openrustbot__run_tool", "running")]) == .maybe)
        #expect(Browsing.of([tool("mcp__openrustbot__run_tool", "done")]) == .no)
    }

    @Test func whatTheServerSaysOfTheBrowserIsRead() throws {
        let view = #"{"kind":"view","held":false,"waiting":false,"doing":"browser_click","tabs":[{"id":"a","title":"Haberler","url":"https://example.com/"}],"shown":"a","back":true,"forward":false,"pointer":[12.5,40.0],"clicks":3}"#
        guard case .view(let v) = try JSONDecoder().decode(BrowserSays.self, from: Data(view.utf8)) else {
            Issue.record("not a view")
            return
        }
        #expect(v.doing == "browser_click" && v.shown == "a" && v.tabs.first?.title == "Haberler" && v.pointer == [12.5, 40])
        #expect(try JSONDecoder().decode(BrowserSays.self, from: Data(#"{"kind":"closed"}"#.utf8)) == .closed(BrowserSaysClosed()))
    }
}
