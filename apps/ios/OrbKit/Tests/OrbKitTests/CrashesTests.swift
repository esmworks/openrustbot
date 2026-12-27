import Foundation
import Testing
@testable import OrbKit

struct CrashesTests {
    /// The stacks of a crash, in the shape MetricKit writes them: each frame holds the ones after it.
    static func stacks(_ frames: [(String, Int)]) -> Data {
        var node = ""
        for (binary, offset) in frames.reversed() {
            node = #"{"binaryUUID":"ID-\#(binary)","offsetIntoBinaryTextSegment":\#(offset),"sampleCount":1,"binaryName":"\#(binary)","address":7,"subFrames":[\#(node)]}"#
        }
        return Data(#"{"callStackPerThread":true,"callStacks":[{"threadAttributed":false,"callStackRootFrames":[]},{"threadAttributed":true,"callStackRootFrames":[\#(node)]}]}"#.utf8)
    }

    func crash(_ stacks: Data, reason: String? = nil) -> PhoneCrash {
        PhoneCrash(at: Date(timeIntervalSince1970: 5), version: "0.71.0", build: "42", system: "iOS 27.1, iPhone17,1", exceptionType: 6, signal: 5, reason: reason, stacks: stacks)
    }

    @Test func aCrashSaysWhereInTheAppItStopped() {
        let frames = [("libswiftCore.dylib", 11), ("OrbPhone", 812), ("SwiftUI", 9), ("OrbPhone", 3), ("dyld", 1)]
        for stacks in [Self.stacks(frames), Self.stacks(frames.reversed())] {
            let sent = crash(stacks, reason: "Namespace SIGNAL, Code 5").report(app: "OrbPhone")
            #expect(sent.place == "OrbPhone+812")
            #expect(sent.words == "The phone app stopped on EXC_BREAKPOINT (SIGTRAP): Namespace SIGNAL, Code 5\nlibswiftCore.dylib+11\nOrbPhone+812\nSwiftUI+9\nOrbPhone+3\ndyld+1\nOrbPhone ID-OrbPhone")
            #expect(sent.at == 5000 && sent.version == "0.71.0 (42)" && sent.system == "iOS 27.1, iPhone17,1")
        }
    }

    @Test func aStackThatDoesNotReadLeavesTheRest() {
        let sent = crash(Data("{}".utf8)).report(app: "OrbPhone")
        #expect(sent.place == "OrbPhone" && sent.words == "The phone app stopped on EXC_BREAKPOINT (SIGTRAP)")
    }

    @Test func crashesWaitUntilAServerHasThem() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let box = CrashBox(folder: folder)
        #expect(box.waiting().isEmpty)
        let all = (0..<30).map { AppCrash(at: $0, place: "OrbPhone+1", words: "x", version: "1", system: "") }
        box.add(Array(all[..<2]))
        box.add(all)
        #expect(box.waiting() == Array(all[10...]))
        box.remove(Array(all[..<29]))
        #expect(box.waiting() == [all[29]])
        box.remove(all)
        #expect(box.waiting().isEmpty)
    }
}
