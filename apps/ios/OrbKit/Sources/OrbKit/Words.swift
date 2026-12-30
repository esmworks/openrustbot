import Foundation

/// A bot's words as the phone shows them. Bots write Markdown: its inline marks (bold, italics, code, links) are drawn,
/// and its block marks, which a line of text cannot draw, become what they stand for: a heading in bold, a list's
/// marker a bullet, a fenced code block its lines as code, line breaks kept. Words that are not Markdown come back as
/// they were written.
public func shownWords(_ text: String) -> AttributedString {
    // Runs of prose and code blocks, in order; one line break goes between each two.
    var pieces: [AttributedString] = []
    var prose: [String] = []
    var code: [String]?
    func endProse() {
        if !prose.isEmpty { pieces.append(paragraphs(prose)) }
        prose = []
    }
    func endCode() {
        guard let lines = code else { return }
        var block = AttributedString(lines.joined(separator: "\n"))
        block.inlinePresentationIntent = .code
        pieces.append(block)
        code = nil
    }
    for line in text.components(separatedBy: "\n") {
        let start = line.drop { $0 == " " }
        let fence = start.hasPrefix("```") || start.hasPrefix("~~~")
        if code != nil {
            if fence { endCode() } else { code?.append(line) }
        } else if fence {
            endProse()
            code = []
        } else {
            prose.append(block(line))
        }
    }
    // A block the bot never closed is still code.
    endCode()
    endProse()
    var shown = AttributedString()
    for (i, piece) in pieces.enumerated() {
        if i > 0 { shown += AttributedString("\n") }
        shown += piece
    }
    return shown
}

/// A part of a bot's words that the phone draws on its own: a run of words; a table, which a line of text cannot
/// draw and which reads as rows of pipes when it is left as written; or a quote, whose `>` marks read as stray
/// characters when they are left as written.
public enum WordBlock: Equatable, Sendable {
    case words(String)
    case table(WordTable)
    /// The quoted lines without their `>` marks, as Markdown for `shownWords`.
    case quote(String)
}

/// A Markdown table: the header's cells and each row's, as written, without the pipes around them.
public struct WordTable: Equatable, Sendable {
    public var header: [String]
    public var rows: [[String]]
}

/// A bot's words in the parts the phone draws apart: runs of words, each for `shownWords`, and the tables and quotes
/// between them. A table is a line of cells with the line of dashes under it that Markdown asks for, and the lines of
/// cells after; a quote is a run of lines that start with `>`. Lines inside a fenced code block are never either.
public func wordBlocks(_ text: String) -> [WordBlock] {
    let lines = text.components(separatedBy: "\n")
    var blocks: [WordBlock] = []
    var words: [String] = []
    var fenced = false
    var i = 0
    func endWords() {
        let joined = words.joined(separator: "\n").trimmingCharacters(in: .newlines)
        if !joined.isEmpty { blocks.append(.words(joined)) }
        words = []
    }
    while i < lines.count {
        let line = lines[i]
        let start = line.drop { $0 == " " }
        if start.hasPrefix("```") || start.hasPrefix("~~~") { fenced.toggle() }
        if !fenced, start.hasPrefix(">") {
            var quoted: [String] = []
            while i < lines.count, let inside = unquoted(lines[i]) {
                quoted.append(inside)
                i += 1
            }
            endWords()
            let joined = quoted.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !joined.isEmpty { blocks.append(.quote(joined)) }
            continue
        }
        if !fenced, line.contains("|"), i + 1 < lines.count, isRule(lines[i + 1]) {
            let header = cells(line)
            var rows: [[String]] = []
            i += 2
            while i < lines.count, lines[i].contains("|"), !lines[i].trimmingCharacters(in: .whitespaces).isEmpty {
                var row = cells(lines[i])
                // A row cut short or too long is laid out under the header's cells.
                row = Array(row.prefix(header.count)) + Array(repeating: "", count: max(0, header.count - row.count))
                rows.append(row)
                i += 1
            }
            endWords()
            blocks.append(.table(WordTable(header: header, rows: rows)))
            continue
        }
        words.append(line)
        i += 1
    }
    endWords()
    return blocks
}

/// A quoted line without its `>` marks and the space after each, all of them when quotes are nested, as the phone
/// draws one level of quote; nil for a line that is not quoted.
private func unquoted(_ line: String) -> String? {
    var rest = Substring(line).drop { $0 == " " }
    guard rest.hasPrefix(">") else { return nil }
    while rest.hasPrefix(">") {
        rest = rest.dropFirst()
        if rest.hasPrefix(" ") { rest = rest.dropFirst() }
    }
    return String(rest)
}

/// The line under a table's header: cells of dashes, each with a colon at either end where the column is aligned.
private func isRule(_ line: String) -> Bool {
    let parts = cells(line)
    guard line.contains("-"), !parts.isEmpty else { return false }
    return parts.allSatisfy { cell in
        let dashes = cell.trimmingCharacters(in: CharacterSet(charactersIn: ":"))
        return !dashes.isEmpty && dashes.allSatisfy { $0 == "-" }
    }
}

/// A table line's cells, without the pipes at its ends; a pipe written as `\|` stays in its cell.
private func cells(_ line: String) -> [String] {
    var trimmed = line.trimmingCharacters(in: .whitespaces)
    if trimmed.hasPrefix("|") { trimmed.removeFirst() }
    if trimmed.hasSuffix("|") && !trimmed.hasSuffix("\\|") { trimmed.removeLast() }
    var cells: [String] = []
    var cell = ""
    var escaped = false
    for c in trimmed {
        if escaped {
            cell.append(c == "|" ? "|" : "\\\(c)")
            escaped = false
        } else if c == "\\" {
            escaped = true
        } else if c == "|" {
            cells.append(cell.trimmingCharacters(in: .whitespaces))
            cell = ""
        } else {
            cell.append(c)
        }
    }
    if escaped { cell.append("\\") }
    cells.append(cell.trimmingCharacters(in: .whitespaces))
    return cells.map(broken)
}

/// A cell with each `<br>` as the line break it asks for: a table's row is one line, so a bot has no other way to
/// break one in a cell. In code it stays as written.
private func broken(_ cell: String) -> String {
    guard cell.contains("<") else { return cell }
    var out = ""
    var rest = Substring(cell)
    while let next = rest.firstIndex(where: { $0 == "`" || $0 == "<" }) {
        out += rest[..<next]
        rest = rest[next...]
        if rest.first == "`" {
            let ticks = rest.prefix { $0 == "`" }
            let inside = rest.dropFirst(ticks.count)
            let end = inside.range(of: ticks)?.upperBound ?? ticks.endIndex
            out += rest[..<end]
            rest = rest[end...]
        } else if let tag = rest.range(of: "^<br *\\/?>", options: [.regularExpression, .caseInsensitive]) {
            out += "\n"
            rest = rest[tag.upperBound...]
        } else {
            out.append("<")
            rest = rest.dropFirst()
        }
    }
    return out + rest
}

/// A line's block marks as what they stand for.
private func block(_ line: String) -> String {
    let trimmed = line.drop { $0 == " " }
    let indent = String(line.prefix(line.count - trimmed.count))
    if let hashes = trimmed.firstIndex(where: { $0 != "#" }), hashes != trimmed.startIndex,
       trimmed.distance(from: trimmed.startIndex, to: hashes) <= 6, trimmed[hashes] == " " {
        let title = trimmed[hashes...].trimmingCharacters(in: .whitespaces)
        return title.isEmpty ? "" : "**\(title)**"
    }
    if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") || trimmed.hasPrefix("+ ") {
        return indent + "• " + trimmed.dropFirst(2)
    }
    return line
}

/// `inline` of the lines joined, a paragraph at a time. A paragraph read before (the earlier paragraphs of a reply that
/// is still streaming in, a message drawn again after it was scrolled away or its chat opened again) is taken as it was
/// read, so a growing reply reads only its last paragraph again. Inline marks never reach over a blank line, so the
/// paragraphs read apart read as the whole would.
private func paragraphs(_ lines: [String]) -> AttributedString {
    // Each blank line, and each run of lines between them; joined with line breaks they are the lines joined.
    var segments: [(text: String, paragraph: Bool)] = []
    var run: [String] = []
    func endRun() {
        if !run.isEmpty { segments.append((run.joined(separator: "\n"), true)) }
        run = []
    }
    for line in lines {
        if line.allSatisfy({ $0 == " " || $0 == "\t" }) {
            endRun()
            segments.append((line, false))
        } else {
            run.append(line)
        }
    }
    endRun()
    var shown = AttributedString()
    for (i, segment) in segments.enumerated() {
        if i > 0 { shown += AttributedString("\n") }
        shown += segment.paragraph ? readParagraph(segment.text) : AttributedString(segment.text)
    }
    return shown
}

/// A paragraph's `inline`, kept for the next time the same paragraph is drawn.
private func readParagraph(_ source: String) -> AttributedString {
    let key = source as NSString
    if let kept = readParagraphs.object(forKey: key) { return kept.shown }
    let shown = inline(source)
    readParagraphs.setObject(ReadParagraph(shown), forKey: key)
    return shown
}

private final class ReadParagraph {
    let shown: AttributedString
    init(_ shown: AttributedString) { self.shown = shown }
}

/// The paragraphs read lately. `NSCache` may be used from any thread and lets go of them when memory is short.
private nonisolated(unsafe) let readParagraphs: NSCache<NSString, ReadParagraph> = {
    let cache = NSCache<NSString, ReadParagraph>()
    cache.countLimit = 2000
    return cache
}()

private func inline(_ source: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace, failurePolicy: .returnPartiallyParsedIfPossible)
    guard var shown = try? AttributedString(markdown: source, options: options) else { return AttributedString(source) }
    // A file's name written as code opens the file, as a link to it does. A line of text cannot draw a picture: its
    // words lead to it, and one of the bot's folders is drawn under the reply (`namedMedia`).
    for run in shown.runs where run.link == nil {
        if let picture = run.imageURL {
            shown[run.range].link = picture
        } else if run.inlinePresentationIntent?.contains(.code) == true {
            let code = String(shown[run.range].characters).trimmingCharacters(in: .whitespaces)
            if codeNamesFile(code) { shown[run.range].link = fileLink(code) }
        }
    }
    return shown
}

/// A file's path as a link, which `replyLink` reads back as the path.
private func fileLink(_ path: String) -> URL? {
    path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.union(CharacterSet(charactersIn: ":"))).flatMap { URL(string: $0) }
}
