import Foundation

/// A picture or a video of a chat or a library, shown as itself rather than as a file's name: one sent with a message,
/// or one a bot names in its reply by the path it wrote.
public struct MediaItem: Hashable, Sendable, Identifiable {
    public enum Source: Hashable, Sendable {
        /// A file sent with a message, by its id.
        case sent(String)
        /// A file of the folders of a chat's bot.
        case named(chat: String, path: String)
        /// A file of a bot's own folder, from its library.
        case folder(bot: String, path: String)
    }

    public enum Kind: Hashable, Sendable { case picture, video }

    public let source: Source
    public let name: String
    public let kind: Kind
    public var id: Source { source }

    /// None when the name is not a picture's or a video's: any other file stays a file.
    public init?(_ source: Source, name: String) {
        guard let kind = Self.kind(name) else { return nil }
        (self.source, self.name, self.kind) = (source, name, kind)
    }

    /// The file of a message; none too while it has no id, as it is still on its way to the server.
    public init?(_ file: PartFile) {
        guard !file.id.isEmpty else { return nil }
        self.init(.sent(file.id), name: file.name)
    }

    static func kind(_ name: String) -> Kind? {
        guard let dot = name.lastIndex(of: ".") else { return nil }
        switch name[name.index(after: dot)...].lowercased() {
        case "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif": return .picture
        case "mp4", "mov", "m4v": return .video
        default: return nil
        }
    }
}

/// The pictures and videos the texts of one message name, by the place of the text in its parts: drawn under it, each
/// once.
public func namedMedia(_ parts: [Part], in chat: String) -> [Int: [MediaItem]] {
    var seen: Set<String> = []
    var out: [Int: [MediaItem]] = [:]
    for (i, part) in parts.enumerated() {
        guard case .text(let t) = part else { continue }
        let found = namedPaths(t.text).compactMap { path -> MediaItem? in
            guard let item = MediaItem(.named(chat: chat, path: path), name: path.split(separator: "/").last.map(String.init) ?? path), seen.insert(path).inserted else { return nil }
            return item
        }
        if !found.isEmpty { out[i] = found }
    }
    return out
}

/// Every picture and video of the messages, in the order they came, to be looked through one after another.
public func allMedia(_ messages: [ChatMessage]) -> [MediaItem] {
    var seen: Set<MediaItem.Source> = []
    return messages.flatMap { message -> [MediaItem] in
        var named: [Int: [MediaItem]] = [:]
        if case .bot = message.author { named = namedMedia(message.parts, in: message.chat) }
        return message.parts.enumerated().flatMap { i, part -> [MediaItem] in
            if case .file(let f) = part { return MediaItem(f).map { [$0] } ?? [] }
            return named[i] ?? []
        }
    }.filter { seen.insert($0.source).inserted }
}

/// The paths of files a text names, as the server takes them: in inline code (`` `out/kapak.png` ``) and as a link's
/// target, each once, in the order they come. A code block's lines are code, not names. The desktop's rules
/// (`chat_media.rs`), so a file shows on both or on neither.
func namedPaths(_ text: String) -> [String] {
    var out: [String] = []
    func add(_ path: String) { if !out.contains(path) { out.append(path) } }
    var fenced = false
    for line in text.split(whereSeparator: \.isNewline) {
        let start = line.drop { $0 == " " || $0 == "\t" }
        if start.hasPrefix("```") || start.hasPrefix("~~~") { fenced.toggle(); continue }
        if fenced { continue }
        var rest = line
        while let open = rest.firstIndex(of: "`") {
            let after = rest[rest.index(after: open)...]
            guard let close = after.firstIndex(of: "`") else { break }
            let code = after[..<close].trimmingCharacters(in: .whitespaces)
            if codeNamesFile(code) { add(plainPath(code)) }
            rest = after[after.index(after: close)...]
        }
        rest = line
        while let at = rest.range(of: "](") {
            guard let (target, after) = linkTarget(rest[at.upperBound...]) else { break }
            let path = target.removingPercentEncoding ?? target
            if looksLikeFile(path) { add(plainPath(path)) }
            rest = after
        }
    }
    return out
}

/// A Markdown link's target, from just after its `](`, and what follows it. One between `<` and `>` may hold spaces and
/// brackets, but no other `<`; one written without them ends at the bracket, and with a space in it is no target.
private func linkTarget(_ after: Substring) -> (String, Substring)? {
    let start = after.drop { $0 == " " }
    if start.first == "<", let end = start.firstIndex(of: ">") {
        let target = start[start.index(after: start.startIndex)..<end]
        if !target.contains("<") { return (String(target), start[start.index(after: end)...]) }
    }
    guard let end = after.firstIndex(of: ")") else { return nil }
    let target = after[..<end].trimmingCharacters(in: .whitespaces)
    return (target.contains(" ") ? "" : target, after[after.index(after: end)...])
}

extension Api {
    public func media(_ item: MediaItem) async throws -> Data {
        let (path, query) = Self.place(item.source)
        return try await raw("GET", path, body: nil, query: query)
    }

    /// How large the file is, asked before it is brought down only to be shown; none when the server does not say.
    public func mediaSize(_ item: MediaItem) async throws -> Int64? {
        let (path, query) = Self.place(item.source)
        let long = try await answer("HEAD", path, body: nil, query: query).1.expectedContentLength
        return long >= 0 ? long : nil
    }

    private static func place(_ source: MediaItem.Source) -> (String, [URLQueryItem]) {
        switch source {
        case .sent(let id): ("/api/files/\(id)", [])
        case .named(let chat, let path): ("/api/chats/\(chat)/file", [URLQueryItem(name: "path", value: path)])
        case .folder(let bot, let path): ("/api/bots/\(bot)/library/file", [URLQueryItem(name: "path", value: path)])
        }
    }
}
