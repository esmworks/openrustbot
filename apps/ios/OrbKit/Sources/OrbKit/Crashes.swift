import Foundation

/// A crash of this app as iOS tells of it at a later start. The app cannot catch its own: Swift stops the process at
/// once, so the system is the only one that saw it.
public struct PhoneCrash: Sendable {
    public var at: Date
    public var version: String
    public var build: String
    /// The system and the device, such as `iOS 27.1, iPhone17,1`.
    public var system: String
    public var exceptionType: Int?
    public var signal: Int?
    /// Why the system ended the app, or what an Objective-C exception was called.
    public var reason: String?
    /// The stacks at the crash, as MetricKit writes them in JSON.
    public var stacks: Data

    public init(at: Date, version: String, build: String, system: String, exceptionType: Int?, signal: Int?, reason: String?, stacks: Data) {
        self.at = at
        self.version = version
        self.build = build
        self.system = system
        self.exceptionType = exceptionType
        self.signal = signal
        self.reason = reason
        self.stacks = stacks
    }

    /// The crash as the server takes it. `app` is the name of the app's own program among the stack's.
    public func report(app: String) -> AppCrash {
        let frames = Self.frames(stacks)
        let own = frames.first { $0.binary == app }
        let names = [exceptionType.map(Self.exception), signal.map { "(\(Self.signalName($0)))" }].compactMap(\.self)
        var words = "The phone app stopped on \(names.isEmpty ? "an unknown fault" : names.joined(separator: " "))"
        if let reason, !reason.isEmpty { words += ": \(reason)" }
        if !frames.isEmpty { words += "\n" + frames.prefix(Self.shown).map(\.place).joined(separator: "\n") }
        // The places are told as offsets, which the build's own symbols turn into names; the id says which build's.
        if let own { words += "\n\(app) \(own.uuid)" }
        return AppCrash(at: Int64(at.timeIntervalSince1970 * 1000), place: (own ?? frames.first)?.place ?? app, words: words,
                        version: "\(version) (\(build))", system: system)
    }

    /// The most places of the stack told, from where it stopped outwards.
    static let shown = 16

    struct Frame: Equatable {
        var binary: String
        var offset: Int
        var uuid: String
        var place: String { "\(binary)+\(offset)" }
    }

    /// The stack of the thread that crashed, from where it stopped outwards. A frame holds the ones after it.
    static func frames(_ stacks: Data) -> [Frame] {
        guard let tree = try? JSONDecoder().decode(Tree.self, from: stacks) else { return [] }
        let stack = tree.callStacks.first { $0.threadAttributed == true } ?? tree.callStacks.first
        var out: [Frame] = []
        var next = stack?.callStackRootFrames.first
        while let frame = next, out.count < 512 {
            out.append(Frame(binary: frame.binaryName ?? "?", offset: frame.offsetIntoBinaryTextSegment ?? 0, uuid: frame.binaryUUID ?? "?"))
            next = frame.subFrames?.first
        }
        // A program begins in dyld: where that comes first, the stack is written from the outside in.
        return out.first?.binary == "dyld" && out.last?.binary != "dyld" ? out.reversed() : out
    }

    private struct Tree: Decodable {
        var callStacks: [Stack]
    }

    private struct Stack: Decodable {
        var threadAttributed: Bool?
        var callStackRootFrames: [Node]
    }

    private final class Node: Decodable {
        let binaryName: String?
        let binaryUUID: String?
        let offsetIntoBinaryTextSegment: Int?
        let subFrames: [Node]?
    }

    static func exception(_ type: Int) -> String {
        [1: "EXC_BAD_ACCESS", 2: "EXC_BAD_INSTRUCTION", 3: "EXC_ARITHMETIC", 5: "EXC_SOFTWARE", 6: "EXC_BREAKPOINT", 10: "EXC_CRASH", 11: "EXC_RESOURCE", 12: "EXC_GUARD"][type] ?? "exception \(type)"
    }

    static func signalName(_ signal: Int) -> String {
        [4: "SIGILL", 5: "SIGTRAP", 6: "SIGABRT", 8: "SIGFPE", 9: "SIGKILL", 10: "SIGBUS", 11: "SIGSEGV"][signal] ?? "signal \(signal)"
    }
}

/// The crashes waiting on this phone for a server to take them.
public struct CrashBox: Sendable {
    /// The most kept, the latest: an app that crashes over and over says the same each time.
    static let most = 20
    let file: URL

    public init(folder: URL? = nil) {
        file = (folder ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]).appending(path: "crashes.json")
    }

    public func waiting() -> [AppCrash] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode([AppCrash].self, from: data)) ?? []
    }

    public func add(_ crashes: [AppCrash]) {
        let known = waiting()
        write((known + crashes.filter { !known.contains($0) }).suffix(Self.most))
    }

    /// Takes away those a server has; one that came meanwhile stays.
    public func remove(_ sent: [AppCrash]) {
        write(waiting().filter { !sent.contains($0) }[...])
    }

    private func write(_ crashes: ArraySlice<AppCrash>) {
        if crashes.isEmpty {
            try? FileManager.default.removeItem(at: file)
            return
        }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(Array(crashes)).write(to: file, options: .atomic)
    }
}

extension Api {
    /// This app's crashes, for the server's owner. The server counts one that is sent twice once.
    public func sendCrashes(_ crashes: [AppCrash]) async throws {
        _ = try await raw("POST", "/api/problems/crashes", body: JSONEncoder().encode(AppCrashes(app: .phone, crashes: crashes)))
    }
}
