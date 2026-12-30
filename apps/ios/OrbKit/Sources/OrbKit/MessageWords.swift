import Foundation

/// A message's words made ready for something other than the chat: read aloud, looked through for links, or written
/// to a file. The rules match the desktop's (`actions.rs`, `link_preview.rs` and `slash.rs` in `apps/desktop/src`).
public enum MessageWords {
    /// What is read aloud of a reply's markdown: its words without the marks that format them, and without code,
    /// which reads as noise.
    public static func spoken(_ markdown: String) -> String {
        var out: [String] = []
        var inCode = false
        for raw in markdown.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = raw.drop(while: \.isWhitespace)
            if line.hasPrefix("```") || line.hasPrefix("~~~") {
                inCode.toggle()
                continue
            }
            if inCode || (line.hasPrefix("|") && line.allSatisfy { "|-: ".contains($0) }) { continue }
            // A rule or a heading's underline says nothing.
            if line.count >= 3, ["-", "=", "*"].contains(where: { mark in line.allSatisfy { String($0) == mark || $0 == " " } }) { continue }
            var words = line.drop { "#> ".contains($0) }
            for mark in ["- ", "* ", "+ "] where words.hasPrefix(mark) { words = words.dropFirst(2); break }
            // A task's box: what it says is the task.
            for box in ["[ ] ", "[x] ", "[X] "] where words.hasPrefix(box) { words = words.dropFirst(4); break }
            out.append(String(unlink(String(words)).map { "*_`|".contains($0) ? " " : $0 }))
        }
        return out.joined(separator: "\n")
    }

    /// `[words](address)` read as its words.
    static func unlink(_ line: String) -> String {
        var out = ""
        var rest = Substring(line)
        while let open = rest.firstIndex(of: "["),
              let middle = rest[open...].range(of: "]("),
              let end = rest[middle.upperBound...].firstIndex(of: ")") {
            out += rest[..<open]
            out += rest[rest.index(after: open)..<middle.lowerBound]
            rest = rest[rest.index(after: end)...]
        }
        return out + rest
    }

    /// The most links of one message offered to preview.
    public static let linksOffered = 3

    /// The http(s) links of a text, each once, in the order they come, without the punctuation that ends a sentence.
    public static func links(_ text: String) -> [String] {
        var out: [String] = []
        var rest = Substring(text)
        while let at = rest.range(of: "http") {
            let from = rest[at.lowerBound...]
            rest = rest[at.upperBound...]
            guard from.hasPrefix("http://") || from.hasPrefix("https://") else { continue }
            var link = from.prefix { !$0.isWhitespace && !"<>\"`)]".contains($0) }
            while let last = link.last, ".,;:!?'*".contains(last) { link.removeLast() }
            guard webLink(String(link)) != nil, !out.contains(String(link)) else { continue }
            out.append(String(link))
        }
        return out
    }

    /// A link's host, as it is shown in the menu.
    public static func host(_ link: String) -> String {
        guard let host = URL(string: link)?.host() else { return link }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// A message's own words, without its files and cards.
    public static func own(_ parts: [Part]) -> String {
        parts.compactMap { if case .text(let t) = $0 { t.text.trimmingCharacters(in: .whitespacesAndNewlines) } else { nil } }
            .filter { !$0.isEmpty }.joined(separator: "\n\n")
    }

    /// How the writers no name is known for are called in the document.
    public struct Authors: Sendable {
        let me: String, bot: String, system: String
        public init(me: String, bot: String, system: String) { (self.me, self.bot, self.system) = (me, bot, system) }
    }

    /// A chat as a Markdown document: a heading with its name, then each message under its author and time. Cards, tool
    /// calls and errors are left out; a message's files are listed by name.
    public static func document(title: String, _ messages: [ChatMessage], authors: Authors, time: (Int64) -> String) -> String {
        var out = ["# \(title)", ""]
        for m in messages {
            let words = own(m.parts)
            let files = m.parts.compactMap { if case .file(let f) = $0 { f.name } else { nil } }
            if words.isEmpty && files.isEmpty { continue }
            let author = switch m.author {
            case .person(let p): p.name.isEmpty ? authors.me : p.name
            case .bot(let b): b.name
            case .system: authors.system
            default: authors.bot
            }
            out += ["## \(author) · \(time(m.createdAt))", ""]
            if !words.isEmpty { out += [words, ""] }
            if !files.isEmpty { out += files.map { "- 📎 \($0)" } + [""] }
        }
        return out.joined(separator: "\n").trimmingCharacters(in: .newlines) + "\n"
    }

    /// A file name from the chat's name: no characters file systems refuse, not too long. `unnamed` stands for a chat
    /// without one.
    public static func fileName(_ title: String, day: String, unnamed: String) -> String {
        let clean = String(title.map { $0.isNewline || $0 < " " || "\\/:*?\"<>|".contains($0) ? " " : $0 })
        let base = clean.split(whereSeparator: \.isWhitespace).joined(separator: " ").prefix(80).trimmingCharacters(in: .whitespaces)
        return "\(base.isEmpty ? unnamed : base) \(day).md"
    }
}

/// What the message field offers for what is typed in it: its own commands for `/`, the bot's skills for `/` and `$`.
public enum Typed {
    /// The command name being typed, when the text is `/` and letters only. A message that starts with a path
    /// (`/etc/hosts …`) is never taken for one, since a space or a slash ends it.
    public static func command(_ text: String) -> String? {
        guard text.hasPrefix("/"), text.dropFirst().allSatisfy(\.isLetter) else { return nil }
        return text.dropFirst().lowercased(with: .current)
    }

    /// The `$name` being typed at the end of the text: where its `$` is and the letters after it. A dollar after a word
    /// is money.
    public static func skill(_ text: String) -> (at: String.Index, word: String)? {
        guard let at = text.lastIndex(of: "$") else { return nil }
        let word = text[text.index(after: at)...]
        if let before = text[..<at].last, !before.isWhitespace, before != "(" { return nil }
        guard word.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }) else { return nil }
        return (at, word.lowercased(with: .current))
    }

    /// The skills a typed word means: those whose name starts with it first, then by name.
    public static func matching(_ skills: [Skill], _ word: String, limit: Int = 8) -> [Skill] {
        let has = { (text: String) in word.isEmpty || text.lowercased(with: .current).contains(word) }
        return Array(skills.filter { $0.off != true && (has($0.name) || has($0.description)) }
            .sorted { ($0.name.hasPrefix(word) ? 0 : 1, $0.name) < ($1.name.hasPrefix(word) ? 0 : 1, $1.name) }
            .prefix(limit))
    }
}
