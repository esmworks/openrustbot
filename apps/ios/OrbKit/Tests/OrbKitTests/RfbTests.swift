import Foundation
import Testing
@testable import OrbKit

@Suite struct RfbTests {
    private func open(_ width: Int, _ height: Int) throws -> RfbViewer {
        var v = RfbViewer()
        #expect(try v.push(Data("RFB 003.008\n".utf8)).answer == Data("RFB 003.008\n".utf8))
        #expect(try v.push(Data([2, 2, 1])).answer == Data([1]), "no password is chosen")
        #expect(try v.push(Data([0, 0, 0, 0])).answer == Data([1]), "shared")
        let start = big(width) + big(height) + [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0] + [0, 0, 0, 4] + Array("desk".utf8)
        #expect(try v.push(Data(start[..<10])).events.isEmpty, "the rest is waited for")
        let (events, answer) = try v.push(Data(start[10...]))
        #expect(events == [.ready(width: width, height: height)])
        #expect(answer.first == 0, "the pixel format is set first")
        #expect(answer.suffix(10) == RfbViewer.ask(changes: false, width: width, height: height))
        return v
    }

    private func big(_ n: Int) -> [UInt8] { [UInt8(n >> 8 & 0xff), UInt8(n & 0xff)] }

    private func rect(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ kind: Int32) -> [UInt8] {
        big(x) + big(y) + big(w) + big(h) + withUnsafeBytes(of: kind.bigEndian, Array.init)
    }

    @Test func rawAndCopiedPartsAreDrawnAndTheNextChangeAskedFor() throws {
        var v = try open(4, 2)
        let said = [0, 0, 0, 2] + rect(0, 0, 2, 1, RfbViewer.raw) + [0, 0, 255, 0, 0, 255, 0, 0] + rect(2, 1, 2, 1, RfbViewer.copy) + [0, 0, 0, 0]
        let early = try v.push(Data(said[..<7]))
        #expect(early.events.isEmpty && early.answer.isEmpty)
        let (events, answer) = try v.push(Data(said[7...]))
        #expect(events == [.drawn])
        #expect(answer == RfbViewer.ask(changes: true, width: 4, height: 2))
        #expect(v.frame.rgb(0, 0) == 0xff0000)
        #expect(v.frame.rgb(1, 0) == 0x00ff00)
        #expect(v.frame.rgb(3, 1) == 0x00ff00, "copied from the first row")
        #expect(v.frame.image?.width == 4)
    }

    /// Two updates packed as one zlib stream, as the computer sends them: a solid blue tile beside a run-length one of
    /// red then white, then a two-colour one.
    @Test func packedTilesShareOneStream() throws {
        var v = try open(70, 2)
        let first: [UInt8] = [120, 156, 98, 252, 207, 192, 208, 196, 192, 240, 31, 8, 26, 152, 27, 217, 1, 0, 0, 0, 255, 255]
        #expect(try v.push(Data([0, 0, 0, 1] + rect(0, 0, 70, 2, RfbViewer.zrle) + [0, 0] + big(first.count) + first)).events == [.drawn])
        #expect(v.frame.rgb(10, 1) == 0x0000ff)
        #expect(v.frame.rgb(64, 0) == 0xff0000)
        #expect(v.frame.rgb(67, 0) == 0xff0000)
        #expect(v.frame.rgb(68, 0) == 0xffffff)
        #expect(v.frame.rgb(69, 1) == 0xffffff)
        let second: [UInt8] = [98, 98, 248, 15, 98, 59, 48, 0, 0, 0, 0, 255, 255]
        _ = try v.push(Data([0, 0, 0, 1] + rect(0, 0, 2, 2, RfbViewer.zrle) + [0, 0] + big(second.count) + second))
        #expect(v.frame.rgb(0, 0) == 0x00ff00)
        #expect(v.frame.rgb(1, 0) == 0xffffff)
        #expect(v.frame.rgb(0, 1) == 0x00ff00)
    }

    @Test func aScreenNoComputerHasIsRefusedBeforeItIsKept() throws {
        var v = try open(4, 2)
        #expect(throws: RfbViewer.Broken.self) { try v.push(Data([0, 0, 0, 1] + rect(0, 0, 65535, 65535, RfbViewer.resized))) }
        v = try open(4, 2)
        #expect(throws: RfbViewer.Broken.self) { try v.push(Data([0, 0, 0, 1] + rect(3, 0, 2, 1, RfbViewer.raw))) }
    }

    @Test func aResizeClearsTheScreenAndOtherMessagesArePassedOver() throws {
        var v = try open(2, 2)
        let bellAndClipboard: [UInt8] = [2, 3, 0, 0, 0, 0, 0, 0, 2, 104, 105]
        let (events, answer) = try v.push(Data(bellAndClipboard + [0, 0, 0, 1] + rect(0, 0, 8, 6, RfbViewer.resized)))
        #expect(events == [.drawn])
        #expect(v.frame.pixels.count == 48)
        #expect(answer == RfbViewer.ask(changes: true, width: 8, height: 6))
        #expect(throws: RfbViewer.Broken.self) { try v.push(Data([99])) }
    }

    @Test func aScreenThatWantsAPasswordIsRefused() throws {
        var v = RfbViewer()
        _ = try v.push(Data("RFB 003.008\n".utf8))
        #expect(throws: RfbViewer.Broken.self) { try v.push(Data([1, 2])) }
    }

    @Test func lettersNoClipboardCarriesAreTypedAsTheirOwnKeys() {
        #expect(RfbInput.pointer(.left, x: 300, y: 2) == Data([5, 1, 1, 44, 0, 2]))
        #expect(RfbInput.type("ğ") == Data([4, 1, 0, 0, 1, 0, 1, 0x1f, 4, 0, 0, 0, 1, 0, 1, 0x1f]))
        #expect(RfbInput.type("\n") == RfbInput.press(.enter))
        let copied = RfbInput.type("c", control: true)
        #expect(copied.prefix(8) == Data([4, 1, 0, 0, 0, 0, 0xff, 0xe3]))
        #expect(copied.suffix(8) == Data([4, 0, 0, 0, 0, 0, 0xff, 0xe3]), "Control is let go last")
    }

    @Test func aPointOfTheDrawnScreenLandsOnTheComputers() {
        #expect(BotScreen.point(CGPoint(x: 320, y: 200), in: CGSize(width: 640, height: 400)) == (640, 400))
        #expect(BotScreen.point(CGPoint(x: 9999, y: -5), in: CGSize(width: 640, height: 400)) == (1279, 0))
    }

    @Test func aPagesSiteIsNamedWithoutItsPath() {
        func view(_ url: String) -> BrowserView {
            BrowserView(held: true, waiting: false, tabs: [BrowserTab(id: "a", title: "", url: url)], shown: "a", back: false, forward: false)
        }
        #expect(view("https://www.example.com:8443/a?b#c").site?.address == "https://www.example.com:8443/")
        #expect(view("https://www.example.com/a").site?.name == "example.com")
        #expect(view("about:blank").site == nil)
        #expect(view("about:blank").address == "")
    }
}
